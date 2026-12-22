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
            .map_err(|_transport| Error::Unavailable)?;
        let body = json(response, StatusCode::OK, SMALL_RESPONSE).await?;
        next_id(&body["result"])
    }

    pub(in crate::printers) async fn start(&self, transfer: Uuid) -> Result<(), Error> {
        let url = format!("{}/printer/print/start", self.target.address);
        let response = with_key(self.http.post(url), self.target.secret)
            .json(&serde_json::json!({"filename":filename(transfer)}))
            .send()
            .await
            .map_err(|_transport| Error::StartUncertain)?;
        // The U1 can return a structured refusal even with HTTP 200.
        let body = json(response, StatusCode::OK, SMALL_RESPONSE).await?;
        if body != serde_json::json!({"result":"ok"}) {
            return Err(Error::StartUncertain);
        }
        Ok(())
    }
}

fn next_id(result: &serde_json::Value) -> Result<String, Error> {
    let jobs = result["jobs"].as_array().ok_or(Error::Unverified)?;
    if result["count"].as_u64() != Some(jobs.len() as u64) {
        return Err(Error::Unverified);
    }
    let job = match jobs.as_slice() {
        [] => return Ok("000001".into()),
        [job] => job,
        _ => return Err(Error::Unverified),
    };
    if !matches!(
        job["status"].as_str(),
        Some(
            "completed"
                | "cancelled"
                | "error"
                | "interrupted"
                | "klippy_shutdown"
                | "klippy_disconnect"
        )
    ) {
        return Err(Error::Conflict);
    }
    let id = job["job_id"].as_str().ok_or(Error::Unverified)?;
    let n = i64::from_str_radix(id, 16).map_err(|_invalid| Error::Unverified)?;
    if n <= 0 || id != format!("{n:06X}") {
        return Err(Error::Unverified);
    }
    let next = n.checked_add(1).ok_or(Error::Unverified)?;
    Ok(format!("{next:06X}"))
}

#[cfg(test)]
mod tests {
    use super::next_id;
    use serde_json::json;

    #[test]
    fn require_one_canonical_terminal_history_entry_or_an_empty_history() {
        let entry = |id: &str| json!({"job_id":id,"status":"completed"});
        for result in [
            json!({"count":1,"jobs":[]}),
            json!({"count":2,"jobs":[entry("000002"),entry("000001")]}),
            json!({"count":1,"jobs":[{"status":"unknown","job_id":"000001"}]}),
        ] {
            assert!(next_id(&result).is_err());
        }
        for id in ["000000", "1", "00000a", "not-an-id", "7FFFFFFFFFFFFFFF"] {
            assert!(next_id(&json!({"count":1,"jobs":[entry(id)]})).is_err());
        }
        assert_eq!(
            next_id(&json!({"count":1,"jobs":[entry("FFFFFF")]})).unwrap(),
            "1000000"
        );
    }
}
