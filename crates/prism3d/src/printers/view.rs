//! A printer as the card shows it: its saved state, its slots and nozzles described from the
//! filament catalog, and what the card may set.

use printer_service::Catalog;
use serde::Serialize;
use uuid::Uuid;

use super::Model;
use super::Sessions;
use super::camera;
use super::errors;
use super::models;
use super::protocol::{BambuControls, DeveloperMode};
use super::status::Details;
use super::status::Slot;
use super::status::Toolhead;
use super::store;
use super::temperatures;

#[derive(Serialize)]
pub(super) struct PrinterView {
    id: Uuid,
    name: String,
    location: Option<String>,
    address: String,
    status: Option<String>,
    job_state: Option<String>,
    pub(super) job_name: Option<String>,
    job_progress: Option<f64>,
    nozzle_temp: Option<f64>,
    bed_temp: Option<f64>,
    model: &'static Model,
    toolheads: Vec<Toolhead>,
    chamber_temp: Option<f64>,
    print_duration: Option<f64>,
    remaining_seconds: Option<f64>,
    slots: Option<Vec<Slot>>,
    light_on: Option<bool>,
    has_token: bool,
    /// A Bambu printer's serial number. It is printed on the printer, so it is not a secret.
    serial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    developer_mode: Option<DeveloperMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bambu_controls: Option<BambuControls>,
    /// Identifies the current local connection, never a cloud binding or credential.
    #[serde(skip_serializing_if = "Option::is_none")]
    connection_revision: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overlay_revision: Option<Vec<Uuid>>,
    details: Details,
    /// The errors the printer reports, in Prism3D's words with their levels, most serious first.
    errors: Vec<errors::Shown>,
    /// The heaters a person can set: toolhead labels, `bed`, and `chamber`.
    settable: Vec<String>,
    camera: Option<camera::View>,
    /// A workshop override, independent of the selected feed and its reported orientation.
    #[serde(skip_serializing_if = "Option::is_none")]
    camera_rotation: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera_config: Option<camera::Config>,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera_choices: Option<camera::Choices>,
    /// When Prism3D saw the last job end, in Unix seconds, or `None` when it did not see it end.
    job_ended_at: Option<f64>,
    /// Whether a person has said the plate is clear since the last job ended.
    plate_cleared: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    preparation_result: Option<String>,
    /// When Prism3D last heard from the printer, in Unix seconds, while it is not answering.
    offline_since: Option<f64>,
    /// How long the printer was gone, in seconds, for a minute after it answers again.
    offline_for: Option<f64>,
    /// When the job resumed, in Unix seconds, for a minute after it does.
    resumed_at: Option<f64>,
    /// How long the job was paused, in seconds, for a minute after it resumes.
    paused_for: Option<f64>,
    /// When the job paused, in Unix seconds, while it is paused and Prism3D saw it pause.
    paused_at: Option<f64>,
    /// When Prism3D first saw the current job, in Unix seconds, while there is one.
    job_started_at: Option<f64>,
    /// When the door opened during the job, in Unix seconds, while it stays open.
    door_opened_at: Option<f64>,
    /// The key of the listed job's plate image, which `/plate-image` serves, when there is one.
    pub(super) plate_image: Option<String>,
    /// The key of the listed job's finish photo, which `/finish-photo` serves, when there is one.
    pub(super) finish_photo: Option<String>,
}

/// What the card shows of a printer's details. The door bit means something only on models
/// with a door sensor.
fn shown(model: &Model, details: Details) -> Details {
    Details {
        door_open: details.door_open.filter(|_| model.door_sensor),
        ..details
    }
}

impl PrinterView {
    /// Members need the opaque local revision to pair a verified PrusaLink
    /// with their own cloud snapshot. Guests never receive a connection ID.
    pub(super) fn monitoring(mut self, member: bool) -> Self {
        self.address.clear();
        self.serial = None;
        self.has_token = false;
        self.camera_choices = None;
        self.camera_config = None;
        self.preparation_result = None;
        self.overlay_revision = None;
        if !member || !self.has_link_revision() {
            self.connection_revision = None;
        }
        if let Some(camera) = &mut self.camera {
            camera.shown.clear();
        }
        self
    }

    pub(super) fn has_link_revision(&self) -> bool {
        self.connection_revision.is_some() && self.model.protocol == super::Protocol::PrusaLink
    }

    /// The printer as the card shows it, with the plate image and finish photo its session keeps.
    pub(super) fn shown(printer: store::Printer, filaments: &Catalog, sessions: &Sessions) -> Self {
        let id = printer.id;
        let mut view = Self::new(printer, filaments);
        let job = view.job_name.as_deref();
        view.plate_image = sessions.plate_images().shown(id, job);
        view.finish_photo = sessions.finish_photos().shown(id, job);
        view
    }

    /// The printer as the card shows it, with its slots described from the filament catalog.
    pub(super) fn new(printer: store::Printer, filaments: &Catalog) -> Self {
        let model = models::resolve(printer.model.as_deref());
        let developer_mode = printer.developer_mode.as_deref().map(DeveloperMode::parse);
        let offline = printer.status.as_deref() == Some("unavailable");
        let printing = !offline && printer.job_state.as_deref() == Some("printing");
        let mut toolheads = printer.toolheads.map(|json| json.0).unwrap_or_default();
        toolheads
            .iter_mut()
            .filter_map(|toolhead| toolhead.nozzle.as_mut())
            .for_each(|nozzle| filaments.name_nozzle(nozzle));
        let mut details = shown(
            model,
            printer.details.map(|json| json.0).unwrap_or_default(),
        );
        details
            .nozzles
            .iter_mut()
            .for_each(|nozzle| filaments.name_nozzle(&mut nozzle.info));
        let raised = printer.errors.map(|json| json.0).unwrap_or_default();
        let errors = errors::shown(&raised, printer.job_state.as_deref());
        let settable = temperatures::settable(model, &toolheads, printer.bed_temp.is_some());
        let slots = printer.slots.map(|json| {
            let mut slots = json.0;
            slots.iter_mut().for_each(|slot| filaments.describe(slot));
            slots
        });
        let camera = printer.external.shown_for(
            &printer.discovery,
            printer.model.as_deref(),
            &printer.address,
            printer.has_token,
        );
        let camera_config = printer.external.config(printer.discovery.usb_id());
        let custom = printer.external.camera_url.is_some();
        let camera_choices = (model.protocol == super::Protocol::Moonraker)
            .then(|| printer.discovery.choices(custom));
        Self {
            id: printer.id,
            name: printer.name,
            location: printer.location,
            address: printer.address,
            status: printer.status,
            job_state: printer.job_state,
            job_name: printer.job_name,
            job_progress: printer.job_progress,
            nozzle_temp: printer.nozzle_temp,
            bed_temp: printer.bed_temp,
            model,
            toolheads,
            chamber_temp: printer.chamber_temp,
            print_duration: printer.print_duration,
            remaining_seconds: printer.remaining_seconds,
            slots,
            light_on: printer.light_on,
            has_token: printer.has_token,
            serial: printer.serial,
            developer_mode,
            bambu_controls: developer_mode
                .map(|mode| BambuControls::effective(mode, printer.bambu_manual)),
            connection_revision: printer.connection_revision,
            overlay_revision: Some(printer.overlay_revision),
            details,
            errors,
            settable,
            camera,
            camera_rotation: printer.camera_rotation,
            camera_config,
            camera_choices,
            job_ended_at: printer.job_ended_at,
            plate_cleared: printer.plate_cleared,
            preparation_result: printer.preparation_result,
            offline_since: printer.offline_since.filter(|_| offline),
            offline_for: printer.offline_for.filter(|_| !offline),
            resumed_at: printer.resumed_at.filter(|_| printing),
            paused_for: printer.paused_for.filter(|_| printing),
            paused_at: printer.paused_at.filter(|_| !offline),
            job_started_at: printer.job_started_at.filter(|_| !offline),
            door_opened_at: printer.door_opened_at.filter(|_| !offline),
            plate_image: None,
            finish_photo: None,
        }
    }
}
