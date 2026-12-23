//! MediaMTX supplies a per-session resource. Never follow arbitrary Location
//! values: append only a canonical session UUID to our own verified WHEP path.

use super::Target;
use reqwest::{Client, Response, StatusCode, header};
use url::Url;
use uuid::Uuid;

pub(super) struct Resource {
    url: Url,
    client: Client,
}

impl Resource {
    pub(super) fn from_response(target: &Target, reply: &Response) -> Option<Self> {
        if reply.status() != StatusCode::CREATED || !target.url.path().ends_with("/whep") {
            return None;
        }
        let mut locations = reply.headers().get_all(header::LOCATION).iter();
        let location = locations.next()?.to_str().ok()?;
        let suffix = location
            .strip_prefix(target.url.path())?
            .strip_prefix('/')?;
        let id = Uuid::parse_str(suffix).ok()?;
        if locations.next().is_some() || id.to_string() != suffix {
            return None;
        }
        let mut url = target.url.clone();
        url.path_segments_mut().ok()?.push(suffix);
        Some(Self {
            url,
            client: target.client.clone(),
        })
    }
}

impl Drop for Resource {
    fn drop(&mut self) {
        // The last viewer aborts the feed task. Cleanup must also run on
        // cancellation and is bounded by the same pinned client's timeout.
        let request = self.client.delete(self.url.clone());
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = request.send().await;
            });
        }
    }
}
