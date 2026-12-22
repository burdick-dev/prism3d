//! Verify the account before any read. Never call a tool outside the
//! read-only allowlist, even if the provider advertises more.

use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderValue};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::SystemTime;
use uuid::Uuid;

use super::{Failure, Grant, bounded, credential};

mod photo;
pub(super) mod printers;
pub(super) mod snapshot;

const VERSION: &str = "2025-11-25";
const SESSION: &str = "mcp-session-id";
const IDENTITY_TOOL: &str = "auth_me";
const PRINTERS_TOOL: &str = "printer_list";
const MAX_BYTES: usize = 512 * 1024;
const MAX_PAGES: usize = 4;

#[derive(Deserialize)]
struct Catalogue {
    tools: Vec<Tool>,
    #[serde(rename = "nextCursor")]
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Tool {
    name: String,
    #[serde(rename = "inputSchema", default)]
    input: Value,
}

#[derive(Default)]
struct Advertised {
    identities: usize,
    lists: usize,
    details: Vec<Value>,
    cameras: Vec<Value>,
}

impl Advertised {
    fn record(&mut self, tool: Tool) -> Result<(), Failure> {
        if !credential(&tool.name) {
            return Err(unavailable("invalid tool name"));
        }
        match tool.name.as_str() {
            IDENTITY_TOOL => self.identities += 1,
            PRINTERS_TOOL => self.lists += 1,
            "printer_get" => self.details.push(tool.input),
            "camera_snapshot" => self.cameras.push(tool.input),
            _ => {}
        }
        Ok(())
    }
}

pub(super) struct Verified {
    session: RequestBuilder,
    subject: [u8; 32],
    list_id: Option<usize>,
    detail: Option<Value>,
    camera: Option<Value>,
}

impl Grant {
    /// Check the current token. The caller renews and saves any rotated
    /// credentials before this probe; only an account digest leaves it.
    pub(super) async fn verify_identity(&mut self) -> Result<[u8; 32], Failure> {
        Ok(self.verified_session().await?.subject)
    }

    /// A saved connection cannot switch accounts during token renewal.
    pub(super) async fn verified_for(&mut self, subject: &[u8]) -> Result<Verified, Failure> {
        let verified = self.verified_session().await?;
        if verified.subject != subject {
            return Err(Failure::Reconnect);
        }
        Ok(verified)
    }

    async fn verified_session(&mut self) -> Result<Verified, Failure> {
        let probe = self
            .registration
            .transport
            .mcp()
            .bearer_auth(&self.tokens.access_token)
            .header(ACCEPT, "application/json, text/event-stream");
        let result = verify(probe, self.profile).await;
        if matches!(result, Err(Failure::Reconnect)) {
            // On the next explicit check, renew instead of replaying a rejected token.
            self.tokens.expires = SystemTime::now();
            if self.tokens.refresh_token.is_some() {
                return Err(Failure::Rejected);
            }
        }
        result
    }
}

async fn verify(request: RequestBuilder, profile: Uuid) -> Result<Verified, Failure> {
    let session = initialize(request).await?;
    let (id, tools) = require_identity_tool(&session).await?;
    let call = json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": {"name": IDENTITY_TOOL, "arguments": {}}
    });
    let reply = result(post(&session, call).await?, id).await?;
    let subject = tool_data(&reply, |v| account_digest(v, profile))
        .ok_or_else(|| unavailable("invalid account identity"))?;
    Ok(Verified {
        session,
        subject,
        list_id: (tools.lists == 1).then_some(id + 1),
        detail: unique(tools.details),
        camera: unique(tools.cameras),
    })
}

async fn initialize(request: RequestBuilder) -> Result<RequestBuilder, Failure> {
    let init = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": VERSION, "capabilities": {},
            "clientInfo": {"name": "Prism3D", "version": env!("CARGO_PKG_VERSION")}
        }
    });
    let response = post(&request, init).await?;
    let mut session = request;
    if let Some(value) = response.headers().get(SESSION) {
        session = session.header(SESSION, session_id(value)?);
    }
    let hello = result(response, 1).await?;
    // These versions share the Streamable HTTP handshake and tools/list
    // contract. Never reflect arbitrary server values into headers.
    let version = match hello["protocolVersion"].as_str() {
        Some(VERSION) => VERSION,
        Some("2025-06-18") => "2025-06-18",
        _ => return Err(unavailable("unsupported protocol version")),
    };
    if !hello["capabilities"]["tools"].is_object() {
        return Err(unavailable("server did not advertise tools"));
    }
    tracing::debug!(version, "Prusa MCP initialized");
    let session = session.header("mcp-protocol-version", version);
    let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    if post(&session, ready).await?.status() != StatusCode::ACCEPTED {
        return Err(unavailable("initialized notification not acknowledged"));
    }
    Ok(session)
}

// Provider bodies, headers and error messages may contain personal data.
fn unavailable(reason: &'static str) -> Failure {
    tracing::warn!(reason, "Prusa MCP discovery failed");
    Failure::Unavailable
}

fn unique(schemas: Vec<Value>) -> Option<Value> {
    <[Value; 1]>::try_from(schemas).ok().map(|[input]| input)
}

// Validate the whole catalogue, even if auth_me appears on the first page.
// Printer access is optional; a missing or ambiguous tool must not undo sign-in.
async fn require_identity_tool(session: &RequestBuilder) -> Result<(usize, Advertised), Failure> {
    let mut params = json!({});
    let mut advertised = Advertised::default();
    for id in 2..2 + MAX_PAGES {
        let list = json!({"jsonrpc": "2.0", "id": id, "method": "tools/list", "params": params});
        let page = result(post(session, list).await?, id).await?;
        let page: Catalogue = serde_json::from_value(page)
            .map_err(|_malformed| unavailable("invalid tool catalogue"))?;
        for tool in page.tools {
            advertised.record(tool)?;
        }
        let Some(cursor) = page.next_cursor else {
            return (advertised.identities == 1)
                .then_some((id + 1, advertised))
                .ok_or_else(|| unavailable("missing or duplicate identity tool"));
        };
        if !credential(&cursor) || params["cursor"] == cursor {
            return Err(unavailable("invalid tool cursor"));
        }
        params = json!({"cursor": cursor});
    }
    Err(unavailable("too many catalogue pages"))
}

// MCP may return structured data, its JSON text equivalent, or both. Never
// select one representation over another if they disagree or fail to parse.
fn tool_data<T: PartialEq>(reply: &Value, parse: impl Fn(&Value) -> Option<T>) -> Option<T> {
    if failed(reply) {
        return None;
    }
    let mut data = match reply.get("structuredContent") {
        Some(value) => Some(parse(value)?),
        None => None,
    };
    if let Some(content) = reply.get("content") {
        for block in content.as_array()? {
            if block["type"] != "text" {
                return None;
            }
            let value = serde_json::from_str(block["text"].as_str()?).ok()?;
            let candidate = parse(&value)?;
            if data.as_ref().is_some_and(|current| current != &candidate) {
                return None;
            }
            data = Some(candidate);
        }
    }
    data
}

fn failed(value: &Value) -> bool {
    value.get("error").is_some()
        || value
            .get("isError")
            .is_some_and(|flag| flag.as_bool() != Some(false))
}

fn unwrapped(value: &Value) -> Option<&Value> {
    let data = match value.get("result") {
        Some(inner) if value.as_object()?.len() == 1 => inner,
        Some(_) => return None,
        None => value,
    };
    (!failed(data) && data.get("result").is_none()).then_some(data)
}

fn account_digest(value: &Value, profile: Uuid) -> Option<[u8; 32]> {
    let account = unwrapped(value)?;
    // Decimal integer IDs and their string equivalents identify the same
    // account. Never round a floating-point number or fall back to an email.
    let mut hash = Sha256::new();
    hash.update(b"prism3d:prusa:auth_me:id:v1\0");
    // Duplicate detection is local to a profile, not a server-wide account index.
    hash.update(profile.as_bytes());
    match &account["id"] {
        Value::String(id) if credential(id) => hash.update(id.as_bytes()),
        Value::Number(id) if id.is_i64() || id.is_u64() => hash.update(id.to_string()),
        _ => return None,
    }
    Some(hash.finalize().into())
}

fn session_id(value: &HeaderValue) -> Result<HeaderValue, Failure> {
    if !value.to_str().is_ok_and(credential) {
        return Err(unavailable("invalid session header"));
    }
    let mut id = value.clone();
    id.set_sensitive(true);
    Ok(id)
}

async fn post(request: &RequestBuilder, body: Value) -> Result<Response, Failure> {
    // Only client-defined method names are logged. Never log the request.
    let method = body["method"].as_str().unwrap_or_default();
    let response = request
        .try_clone()
        .ok_or(Failure::Unavailable)?
        .json(&body)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(
                method,
                timeout = error.is_timeout(),
                "Prusa MCP request failed"
            );
            Failure::Unavailable
        })?;
    let status = response.status();
    tracing::debug!(method, status = status.as_u16(), "Prusa MCP response");
    if !status.is_success() {
        tracing::warn!(
            method,
            status = status.as_u16(),
            "Prusa MCP request rejected"
        );
    }
    match status {
        StatusCode::OK | StatusCode::ACCEPTED => Ok(response),
        StatusCode::UNAUTHORIZED => Err(Failure::Reconnect),
        StatusCode::FORBIDDEN => Err(Failure::Rejected),
        StatusCode::TOO_MANY_REQUESTS => Err(super::retry::limited(&response)),
        _ => Err(Failure::Unavailable),
    }
}

async fn result(response: Response, id: usize) -> Result<Value, Failure> {
    bounded_result(response, id, MAX_BYTES).await
}

async fn bounded_result(response: Response, id: usize, limit: usize) -> Result<Value, Failure> {
    if response.status() != StatusCode::OK {
        return Err(unavailable("missing JSON-RPC response"));
    }
    let mime = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .ok_or_else(|| unavailable("missing content type"))?;
    let mut message = match mime.trim() {
        "application/json" => serde_json::from_slice(
            &bounded(response, limit)
                .await
                .map_err(|_failure| unavailable("JSON response too large or interrupted"))?,
        )
        .map_err(|_malformed| unavailable("malformed JSON response"))?,
        "text/event-stream" => event(response, id, limit).await?,
        _ => return Err(unavailable("unexpected response content type")),
    };
    if message["id"] != id || message["jsonrpc"] != "2.0" || message.get("error").is_some() {
        tracing::warn!(id, "Invalid Prusa MCP reply");
        return Err(Failure::Unavailable);
    }
    message
        .get_mut("result")
        .map(Value::take)
        .ok_or_else(|| unavailable("missing JSON-RPC result"))
}

// A stream can stay open after the matching response. Stop at its event
// boundary, counting comments and unrelated messages against the same budget.
async fn event(mut response: Response, id: usize, limit: usize) -> Result<Value, Failure> {
    let mut total = 0;
    let mut line = Vec::new();
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_transport| unavailable("stream interrupted"))?
    {
        total += chunk.len();
        if total > limit {
            return Err(unavailable("stream exceeded response limit"));
        }
        for byte in chunk {
            if byte != b'\n' {
                line.push(byte);
                continue;
            }
            if let Some(msg) = event_line(&line, &mut data)?.filter(|msg| msg["id"] == id) {
                return Ok(msg);
            }
            line.clear();
        }
    }
    Err(unavailable("stream ended before matching reply"))
}

fn event_line(line: &[u8], data: &mut Vec<u8>) -> Result<Option<Value>, Failure> {
    let text = line.strip_suffix(b"\r").unwrap_or(line);
    if let Some(field) = text.strip_prefix(b"data:") {
        data.extend_from_slice(field.strip_prefix(b" ").unwrap_or(field));
        data.push(b'\n');
    } else if text.is_empty() && !data.is_empty() {
        // MCP 2025-11-25 servers can prime a stream with an ID and empty data.
        if data == b"\n" {
            data.clear();
            tracing::debug!("Received Prusa MCP stream primer");
            return Ok(None);
        }
        let message = serde_json::from_slice(data)
            .map_err(|_malformed| unavailable("invalid stream JSON"))?;
        data.clear();
        return Ok(Some(message));
    }
    Ok(None)
}
