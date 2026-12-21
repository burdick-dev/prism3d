//! Snapmaker's klippy_apis.py returns the G-code acknowledgement, not a
//! printer job ID. Its history.py assigns sequential hexadecimal IDs.
use reqwest::StatusCode;
use uuid::Uuid;

use super::{Error, FileTransfer, SMALL_RESPONSE, filename, json, request, with_key};

impl FileTransfer<'_> {
    /// Only an immediately following, independently observed history entry
    /// can be a candidate. Never associate by filename or "latest" alone.
    pub(in crate::printers) async fn next_job(&self) -> Result<String, Error> {
        let url = format!(
            "{}/server/history/list?limit=1&order=desc",
            self.target.address
        );
        let response = request(&self.http, &url, self.target.secret)
            .header("Cache-Control", "no-cache")
            .send()
            .await
            .map_err(|_| Error::Unavailable)?;
        let body = json(response, StatusCode::OK, SMALL_RESPONSE).await?;
        let result = &body["result"];
        let jobs = result["jobs"].as_array().ok_or(Error::Unverified)?;
        if result["count"].as_u64() != Some(jobs.len() as u64) {
            return Err(Error::Unverified);
        }
        match jobs.as_slice() {
            [] => Ok("000001".into()),
            [job] => {
                if job["status"].as_str().is_none_or(|s| s == "in_progress") {
                    return Err(Error::Conflict);
                }
                let id = job["job_id"].as_str().ok_or(Error::Unverified)?;
                let n = i64::from_str_radix(id, 16).map_err(|_| Error::Unverified)?;
                if n <= 0 || id != format!("{n:06X}") {
                    return Err(Error::Unverified);
                }
                let next = n.checked_add(1).ok_or(Error::Unverified)?;
                Ok(format!("{next:06X}"))
            }
            _ => Err(Error::Unverified),
        }
    }

    pub(in crate::printers) async fn start(&self, transfer: Uuid) -> Result<(), Error> {
        let url = format!("{}/printer/print/start", self.target.address);
        let response = with_key(self.http.post(url), self.target.secret)
            .json(&serde_json::json!({"filename":filename(transfer)}))
            .send()
            .await
            .map_err(|_| Error::StartUncertain)?;
        // The U1 can return a structured refusal even with HTTP 200.
        let body = json(response, StatusCode::OK, SMALL_RESPONSE).await?;
        if body != serde_json::json!({"result":"ok"}) {
            return Err(Error::StartUncertain);
        }
        Ok(())
    }
}
