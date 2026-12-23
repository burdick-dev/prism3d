//! Private production handoff. Projects owns inspection, the two storage
//! references and the original. No browser DTO, object key or storage client.
use std::path::Path;
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{HeaderMap, StatusCode};
use serde::Serialize;
use uuid::Uuid;

use super::transfer::{Selection, Transfer};
use super::{Action, AppState, Claim, Error, Format, Plate, Requirements, Source, Staged, begin};
use crate::printers::transfer::MAX_GCODE;

#[derive(Clone)]
pub struct ArtifactStaging(reqwest::Client);

/// One reviewed target and one copy. The trusted workflow keeps the same
/// decision key across retries, including after a lost preparation receipt.
#[derive(Clone)]
pub struct DesktopPlate {
    pub key: Uuid,
    pub prepared_for: Uuid,
    pub artifact: Uuid,
    pub printer: Uuid,
    pub requirements: Requirements,
}

#[derive(Serialize)]
pub(super) struct Binding {
    #[serde(skip)]
    pub profile: Uuid,
    pub artifact: Uuid,
    pub request: Uuid,
    pub job: Uuid,
}

impl ArtifactStaging {
    /// Only use the deployment's private Projects mount, never a user path.
    pub fn connect(directory: &Path) -> Result<Self, Error> {
        reqwest::Client::builder()
            .unix_socket(directory.join("staging.sock"))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(310))
            .build()
            .map(Self)
            .map_err(|_build_error| Error::OriginalUnavailable)
    }

    /// Acquire both pending references before committing local demand. A
    /// partial failure retains protection; retry, never cancel on timeout.
    pub async fn prepare(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        plate: DesktopPlate,
    ) -> Result<Claim, Error> {
        let (tx, caller) = begin(
            state,
            headers,
            Action::Assign {
                printer: plate.printer,
            },
        )
        .await?;
        drop(tx);
        if caller.profile_id != plate.prepared_for {
            return Err(Error::Forbidden);
        }
        if plate.requirements.format != Format::Gcode || plate.requirements.model.is_none() {
            return Err(Error::Unsupported);
        }
        let decision = Uuid::new_v5(&caller.profile_id, plate.key.as_bytes());
        let binding = Binding {
            profile: caller.profile_id,
            artifact: plate.artifact,
            request: Uuid::new_v5(&decision, b"desktop-request"),
            job: Uuid::new_v5(&decision, b"desktop-job"),
        };
        let selection = Plate {
            id: binding.request,
            source: Source::Artifact(binding.artifact),
            original_sha256: self.digest(&binding, "prepare").await?,
            number: None,
            copies: 1,
            requirements: plate.requirements,
        };
        let claim = Claim {
            id: binding.job,
            request_id: binding.request,
            printer_id: plate.printer,
            replaces: None,
        };
        // Reauthorize after Projects I/O. One local commit, so a failed
        // reservation cannot turn a direct transfer into unassigned work.
        let (mut tx, actor) = begin(state, headers, Action::Submit).await?;
        if actor.profile_id != binding.profile {
            return Err(Error::Forbidden);
        }
        let model = selection.requirements.model.clone();
        super::submit::record(&mut tx, &actor, plate.key, vec![selection]).await?;
        super::jobs::reserve(&mut tx, &actor, claim, model.as_deref()).await?;
        tx.commit().await?;
        Ok(claim)
    }

    /// A separate decision, by job ID alone. Keep the authorized snapshot
    /// across storage I/O so even a same-digest substitution fails closed.
    pub async fn stage(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        job: Uuid,
    ) -> Result<Staged, Error> {
        let selection = Selection::load(state, headers, job).await?;
        self.original(selection)
            .await?
            .send(state.printer.sessions(), &state.pool)
            .await
    }

    pub(super) async fn original(&self, mut selection: Selection) -> Result<Transfer, Error> {
        selection.staging = Some(self.clone());
        let bytes = self
            .fetch(&selection.artifact()?, "original", MAX_GCODE)
            .await?;
        selection.transfer(bytes).await
    }

    pub(super) async fn digest(
        &self,
        binding: &Binding,
        operation: &str,
    ) -> Result<[u8; 32], Error> {
        let digest = self.fetch(binding, operation, 256).await?;
        serde_json::from_slice(&digest).map_err(|_malformed| Error::OriginalUnavailable)
    }

    async fn fetch(
        &self,
        binding: &Binding,
        operation: &str,
        limit: usize,
    ) -> Result<Bytes, Error> {
        // This client can only connect to the Unix socket. Never forward a
        // workshop cookie, a browser-supplied profile or a printer credential.
        let response = self
            .0
            .post(format!("http://localhost/gcode/{operation}"))
            .header("X-Prism3D-Profile", binding.profile.to_string())
            .json(binding)
            .send()
            .await
            .map_err(|_transport| Error::OriginalUnavailable)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::NOT_FOUND => return Err(Error::Missing),
            StatusCode::CONFLICT => return Err(Error::Conflict),
            StatusCode::UNPROCESSABLE_ENTITY => return Err(Error::Unsupported),
            _ => return Err(Error::OriginalUnavailable),
        }
        to_bytes(Body::from_stream(response.bytes_stream()), limit)
            .await
            .map_err(|_transport| Error::OriginalUnavailable)
    }
}
