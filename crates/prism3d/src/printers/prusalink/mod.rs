//! PrusaLink, the local API on Prusa's own printers: the CORE One, MK4, MINI, and XL.
//! It follows Prusa's published OpenAPI specification and signs in with HTTP Digest.

mod digest;
mod readings;

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::Value;

use super::nozzle_cache::NozzleCache;
use super::pictures;
use super::pictures::Image;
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

/// The nozzle and hardware digest come from the same once-per-connection lookup.
#[derive(Default)]
pub struct Live {
    nozzles: NozzleCache,
    hardware: Option<[u8; 32]>,
}

impl Live {
    pub async fn status(
        &mut self,
        http: &reqwest::Client,
        target: Target<'_>,
    ) -> Result<PrinterStatus, ()> {
        let Ok(mut status) = status(http, target).await else {
            *self = Self::default();
            return Err(());
        };
        let lookup = async {
            let (info, authenticated) = printer_info(http, target).await?;
            if authenticated {
                self.hardware = crate::printers::reported_hardware(&info);
            }
            Some(vec![("T1".to_string(), readings::nozzle(&info))])
        };
        self.nozzles.fit(&mut status, lookup).await;
        if let Some(readings) = &mut status.readings {
            readings.hardware = self.hardware;
        }
        Ok(status)
    }
}

/// Only a direct rejection followed by a successful signed read proves that info requires
/// credentials. Checking the final URL would miss redirects back to the original endpoint.
async fn printer_info(http: &reqwest::Client, target: Target<'_>) -> Option<(Value, bool)> {
    const INFO: &str = "/api/v1/info";
    let direct = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let url = format!("{}{INFO}", target.address);
    let anonymous = direct.get(&url).send().await.ok()?;
    match anonymous.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN if target.secret.is_some() => {
            Some((get_json(&direct, target, INFO).await.ok()??, true))
        }
        status if status.is_redirection() => {
            // Let the normal client follow redirects for nozzle data only, without the key.
            let response = http.get(url).send().await.ok()?;
            Some((read_json(response).await.ok()??, false))
        }
        _ => Some((read_json(anonymous).await.ok()??, false)),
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

/// The thumbnail PrusaLink links from the current job's file, while that job is still `expected`.
pub async fn thumbnail(
    http: &reqwest::Client,
    target: Target<'_>,
    expected: &str,
) -> Option<Image> {
    let job = get_json(http, target, "/api/v1/job").await.ok()??;
    if readings::job_name(&job)?.trim() != expected {
        return None;
    }
    let path = job.pointer("/file/refs/thumbnail")?.as_str()?;
    if !path.starts_with('/') || path.contains("..") {
        return None;
    }
    pictures::read(digest::send(http, Method::GET, target, path).await.ok()?).await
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
    read_json(response).await
}

async fn read_json(response: reqwest::Response) -> Result<Option<Value>, ()> {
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
