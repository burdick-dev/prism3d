use prism3d_contracts::snapshots_v1::*;
use prism3d_contracts::storage::objects_v1::StorageError;
use uuid::Uuid;

use super::{Coordinator, Deployment, Entry, Failure, Phase};

impl<D: Deployment> Coordinator<D> {
    pub(super) async fn capture(&self, mut entry: Entry) -> Result<Status, SnapshotError> {
        let header = entry.record.header();
        // No owner is invoked before the last writer has drained. The guard
        // spans selection and pin acquisition, not the external copy.
        let result = self.collect(&mut entry, header).await;
        let status = match result {
            Ok(manifest) => {
                Status::Capturing.check_publish(header.key, &manifest)?;
                entry.record.phase = Phase::Ready((&manifest).into());
                Status::Ready(Box::new(manifest))
            }
            Err(reason) => {
                let status = reason.status();
                entry.record.phase = Phase::Failed(reason);
                status
            }
        };
        entry.save(&self.pool).await?;
        Ok(status)
    }

    async fn collect(&self, entry: &mut Entry, header: Header) -> Result<Manifest, Failure> {
        let cut = self
            .deployment
            .freeze(header.key, &self.roster)
            .await
            .map_err(|_unavailable| Failure::Interrupted)?;
        let mut reports = Vec::with_capacity(self.roster.len());
        for participant in &self.participants {
            let grant = participant.grant(header.key, OwnerAction::Capture);
            let id = Uuid::from(participant.owner.namespace);
            let report = participant
                .port
                .capture(&grant, header.key)
                .await
                .map_err(|error| owner_failure(id, error))?;
            if report.image.owner != participant.owner {
                return Err(Failure::Incomplete(ManifestError::UnexpectedOwner));
            }
            reports.push(report);
        }
        let set =
            CaptureSet::collect(header, &self.roster, reports).map_err(Failure::Incomplete)?;
        // A lost pin reply is different from never calling Storage at all.
        entry.record.pin_started = true;
        entry
            .save(&self.pool)
            .await
            .map_err(|_unknown| Failure::Interrupted)?;
        let pins = self
            .pin(set.pin_request())
            .await
            .map_err(|error| match error {
                SnapshotError::Storage(error) => Failure::Storage(error),
                SnapshotError::Unverified => Failure::Storage(StorageError::Unverified),
                _ => Failure::Interrupted,
            })?;
        let manifest = set.complete(pins).map_err(Failure::Incomplete)?;
        drop(cut);
        self.verify_images(&manifest)
            .await
            .map_err(|(id, error)| owner_failure(id, error))?;
        Ok(manifest)
    }

    pub(super) async fn pin(&self, request: &PinRequest) -> Result<StoragePins, SnapshotError> {
        let grant = self.pins.issuer.issue(StorageScope::Pin(request.clone()));
        self.pins.port.pin(&grant, request).await
    }

    pub(super) async fn open_image(
        &self,
        key: SnapshotKey,
        image: OwnerImage,
    ) -> Result<Box<dyn SnapshotBytes>, SnapshotError> {
        let participant = self
            .participants
            .iter()
            .find(|p| p.owner == image.owner)
            .ok_or(SnapshotError::Missing)?;
        let grant = participant.grant(key, OwnerAction::Open(image));
        participant.port.open_image(&grant, key, image).await
    }

    pub(super) async fn verify_images(
        &self,
        manifest: &Manifest,
    ) -> Result<(), (Uuid, SnapshotError)> {
        for &image in manifest.images() {
            // open_image verifies immutable image custody. Drop each lease
            // before opening the next, never buffer the installation.
            self.open_image(manifest.header().key, image)
                .await
                .map_err(|error| (image.owner.namespace.into(), error))?;
        }
        Ok(())
    }
}

fn owner_failure(id: Uuid, error: SnapshotError) -> Failure {
    if error == SnapshotError::Unavailable {
        Failure::OwnerUnavailable(id)
    } else {
        Failure::OwnerExportFailed(id)
    }
}
