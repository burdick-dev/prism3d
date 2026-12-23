//! Moonraker's id for the current job, from its job history. `print_stats` names the file but
//! not the job, so a reprint of the same file would look like the same job without it.

use serde::Deserialize;

use super::request;
use crate::printers::{job_records::DispatchEvidence, status::PrinterStatus};

/// The id of the job running now, read from the history at every poll while a print runs: a
/// reprint of the same file can start between two polls with nothing else to tell it apart. Until
/// the history lists the running job, which Moonraker adds a moment after the start, there is none.
/// Once the print has ended, the id last read for its file is kept.
#[derive(Default)]
pub(super) struct JobIds {
    file: Option<String>,
    id: Option<String>,
    evidence: Option<DispatchEvidence>,
    /// The history component is not loaded, so there is nothing to ask until the next connection.
    unsupported: bool,
}

impl JobIds {
    pub(super) async fn id(
        &mut self,
        http: &reqwest::Client,
        address: &str,
        token: Option<&str>,
        status: &PrinterStatus,
    ) -> Option<String> {
        self.evidence = None;
        let active = matches!(status.job_state.as_deref(), Some("printing" | "paused"));
        if status.job_name != self.file {
            self.file.clone_from(&status.job_name);
            self.id = None;
        }
        if (active || self.id.is_none())
            && !self.unsupported
            && let Some(file) = self.file.clone().filter(|file| !file.is_empty())
        {
            self.id = self.latest(http, address, token, &file, active).await;
        }
        self.id.clone()
    }

    /// Forgets what was read, as after Klipper or Moonraker restarts.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// The newest job in the history, when it is this file's and, while printing, still running:
    /// until the new job is listed, the newest may be an earlier print of the same file.
    async fn latest(
        &mut self,
        http: &reqwest::Client,
        address: &str,
        token: Option<&str>,
        file: &str,
        active: bool,
    ) -> Option<String> {
        let url = format!("{address}/server/history/list?limit=1&order=desc");
        let response = request(http, &url, token)
            .header("Cache-Control", "no-cache")
            .send()
            .await
            .ok()?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            self.unsupported = true;
            return None;
        }
        let body: History = response.error_for_status().ok()?.json().await.ok()?;
        let [job] = body.result.jobs.as_slice() else {
            return None;
        };
        let running = job.status == "in_progress";
        if job.filename != file || running != active {
            return None;
        }
        if running && body.result.count == 1 {
            self.evidence = job.evidence();
        }
        Some(job.job_id.clone())
    }
}

impl super::Live {
    pub(in crate::printers) fn dispatch_evidence(&self) -> Option<&DispatchEvidence> {
        self.jobs.evidence.as_ref()
    }
}

#[derive(Deserialize)]
struct History {
    result: Jobs,
}

#[derive(Deserialize)]
struct Jobs {
    #[serde(default)]
    count: serde_json::Value,
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
struct Job {
    job_id: String,
    filename: String,
    status: String,
    // Malformed optional evidence must not hide the native ID from ordinary
    // monitoring, especially for reprints of the same file.
    #[serde(default)]
    start_time: serde_json::Value,
    #[serde(default)]
    exists: serde_json::Value,
    #[serde(default)]
    metadata: serde_json::Value,
}

impl Job {
    fn evidence(&self) -> Option<DispatchEvidence> {
        let id = self
            .filename
            .strip_prefix("prism3d-")?
            .strip_suffix(".gcode")?;
        let transfer = uuid::Uuid::parse_str(id).ok()?;
        let started = self.start_time.as_f64()?;
        if self.exists != true || transfer.to_string() != id || started <= 0.0 {
            return None;
        }
        Some(DispatchEvidence {
            file: self.filename.clone(),
            transfer,
            started,
            size: self.metadata["size"].as_i64()?,
            native_id: self.job_id.clone(),
        })
    }
}
