//! Only the private, authenticated proxy sets these headers (ADR 0015).
//! Client credentials and Spoolman addresses never enter this route group.
use axum::extract::Request;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use uuid::Uuid;

fn one<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

fn role(headers: &HeaderMap) -> Option<&str> {
    Uuid::parse_str(one(headers, "x-prism3d-profile")?).ok()?;
    one(headers, "x-prism3d-role")
}

pub fn admin(headers: &HeaderMap) -> bool {
    role(headers) == Some("admin")
}

/// Stock and catalog routes only. Administration and integration reads are
/// separate routers: a GET is not in itself proof that something is public.
pub async fn inventory(request: Request, next: Next) -> Result<Response, StatusCode> {
    if !matches!(*request.method(), Method::GET | Method::HEAD)
        && !matches!(role(request.headers()), Some("member" | "admin"))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(request).await)
}

pub async fn administration(request: Request, next: Next) -> Result<Response, StatusCode> {
    if !admin(request.headers()) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(request).await)
}
