//! Moonraker's id for the current job, from its job history. `print_stats` names the file but
//! not the job, so a reprint of the same file would look like the same job without it.

use serde::Deserialize;

use super::request;
use crate::printers::status::PrinterStatus;

/// The id of the job running now, read from the history at every poll while a print runs: a
/// reprint of the same file can start between two polls with nothing else to tell it apart. Until
/// the history lists the running job, which Moonraker adds a moment after the start, there is none.
/// Once the print has ended, the id last read for its file is kept.
#[derive(Default)]
pub(super) struct JobIds {
    file: Option<String>,
    id: Option<String>,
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
        Some(job.job_id.clone())
    }
}

#[derive(Deserialize)]
struct History {
    result: Jobs,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
struct Job {
    job_id: String,
    filename: String,
    status: String,
}
