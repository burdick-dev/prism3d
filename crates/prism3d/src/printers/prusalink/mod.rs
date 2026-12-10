//! PrusaLink, the local API on Prusa's own printers: the CORE One, MK4, MINI, and XL.
//! It follows Prusa's published OpenAPI specification and signs in with HTTP Digest.

mod digest;
mod readings;

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::Value;

use super::nozzle_cache::NozzleCache;
use super::plate_image::Image;
use super::plate_image::MAX_BYTES;
use super::protocol::Control;
use super::protocol::ControlError;
use super::protocol::ProbeError;
use super::protocol::Target;
use super::status::PrinterStatus;

/// Accepts a host or an origin. PrusaLink serves plain HTTP on port 80 unless told otherwise.
pub fn normalize_address(input: &str) -> Result<String, &'static str> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("address is required");
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let (scheme, rest) = with_scheme
        .split_once("://")
        .ok_or("address must be http or https")?;
    if scheme != "http" && scheme != "https" {
        return Err("address must be http or https");
    }
    if rest.is_empty() || rest.contains([' ', '@', '#', '?', '\\', '/']) {
        return Err("address must be the PrusaLink host");
    }
    Ok(with_scheme)
}

/// `/api/version` needs the Digest sign-in, so it tests the address and the password at once.
pub async fn probe(http: &reqwest::Client, target: Target<'_>) -> Result<(), ProbeError> {
    let response = digest::send(http, Method::GET, target, "/api/version")
        .await
        .map_err(|_| ProbeError::Unreachable)?;
    match response.status() {
        status if status.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED if target.secret.is_none() => Err(ProbeError::NeedsToken),
        StatusCode::UNAUTHORIZED => Err(ProbeError::BadToken),
        _ => Err(ProbeError::Unreachable),
    }
}

/// A session's view of one PrusaLink printer: its nozzle, read once per connection.
#[derive(Default)]
pub struct Live {
    nozzles: NozzleCache,
}

impl Live {
    pub async fn status(
        &mut self,
        http: &reqwest::Client,
        target: Target<'_>,
    ) -> Result<PrinterStatus, ()> {
        let Ok(mut status) = status(http, target).await else {
            self.nozzles.forget();
            return Err(());
        };
        let lookup = async {
            let info = get_json(http, target, "/api/v1/info")
                .await
                .ok()
                .flatten()?;
            Some(vec![("T1".to_string(), readings::nozzle(&info))])
        };
        self.nozzles.fit(&mut status, lookup).await;
        Ok(status)
    }
}

pub async fn status(http: &reqwest::Client, target: Target<'_>) -> Result<PrinterStatus, ()> {
    let status = get_json(http, target, "/api/v1/status").await?.ok_or(())?;
    // The name is a nicety. A failed lookup must not hide the status that did arrive.
    let job_name = match status.get("job") {
        Some(_) => get_json(http, target, "/api/v1/job")
            .await
            .ok()
            .flatten()
            .and_then(|job| readings::job_name(&job)),
        None => None,
    };
    Ok(readings::parse_status(&status, job_name))
}

/// The current job's thumbnail, which PrusaLink links from the job's file.
pub async fn thumbnail(http: &reqwest::Client, target: Target<'_>) -> Option<Image> {
    let job = get_json(http, target, "/api/v1/job").await.ok()??;
    let path = job.pointer("/file/refs/thumbnail")?.as_str()?;
    if !path.starts_with('/') || path.contains("..") {
        return None;
    }
    let response = digest::send(http, Method::GET, target, path).await.ok()?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BYTES as u64)
    {
        return None;
    }
    Image::new(response.error_for_status().ok()?.bytes().await.ok()?)
}

/// `None` when the printer answered 204 No Content, which it does for `/api/v1/job` when idle.
async fn get_json(
    http: &reqwest::Client,
    target: Target<'_>,
    path: &str,
) -> Result<Option<Value>, ()> {
    let response = digest::send(http, Method::GET, target, path)
        .await
        .map_err(|_| ())?;
    match response.status() {
        StatusCode::NO_CONTENT => Ok(None),
        status if status.is_success() => response.json().await.map(Some).map_err(|_| ()),
        _ => Err(()),
    }
}

/// Pause, resume, and stop act on the current job by its id. PrusaLink has no light to switch,
/// and sets no temperatures or fans, and does not jog.
pub async fn control(
    http: &reqwest::Client,
    target: Target<'_>,
    control: Control,
) -> Result<(), ControlError> {
    let (method, action) = match control {
        Control::Pause => (Method::PUT, "/pause"),
        Control::Resume => (Method::PUT, "/resume"),
        Control::Stop => (Method::DELETE, ""),
        Control::LightOn
        | Control::LightOff
        | Control::SetTemperature { .. }
        | Control::SetFan { .. }
        | Control::SetAirDuct { .. }
        | Control::Jog { .. }
        | Control::Home => {
            return Err(ControlError::Unsupported);
        }
    };
    let status = get_json(http, target, "/api/v1/status")
        .await
        .map_err(|()| ControlError::Unreachable)?
        .ok_or(ControlError::Unreachable)?;
    let id = status
        .pointer("/job/id")
        .and_then(Value::as_u64)
        .ok_or(ControlError::Refused)?;
    let response = digest::send(http, method, target, &format!("/api/v1/job/{id}{action}"))
        .await
        .map_err(|_| ControlError::Unreachable)?;
    match response.status().as_u16() {
        200..=299 => Ok(()),
        400..=499 => Err(ControlError::Refused),
        _ => Err(ControlError::Unreachable),
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_address;

    #[test]
    fn a_bare_host_is_plain_http_on_the_default_port() {
        assert_eq!(
            normalize_address("core-one.local").unwrap(),
            "http://core-one.local"
        );
        assert_eq!(
            normalize_address("http://192.168.1.20:8080/").unwrap(),
            "http://192.168.1.20:8080"
        );
        assert!(normalize_address("http://core-one.local/api").is_err());
        assert!(normalize_address("ftp://core-one.local").is_err());
        assert!(normalize_address(" ").is_err());
    }
}
