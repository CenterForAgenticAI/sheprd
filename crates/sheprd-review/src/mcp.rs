//! Streamable HTTP MCP (JSON-RPC 2.0) transport for `POST <api_url>/mcp`.
//!
//! Handles both direct `application/json` replies and `text/event-stream` SSE
//! frames, tracks `Mcp-Session-Id` across tool calls, enforces response size
//! bounds, and redacts bearer tokens in logs and errors.

use crate::{Error, Result};
use chrono::Utc;
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};
use sheprd_updater::rate_limit_reset;
use std::{
    io::Read,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use zeroize::Zeroizing;

/// Maximum response payload read from Greptile (4 MiB).
pub(crate) const RESPONSE_LIMIT: u64 = 4 * 1024 * 1024;
/// Default per-request HTTP timeout.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
/// MCP protocol revision advertised during `initialize`.
const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// Most `tools/list` pages followed.
const MAX_TOOL_PAGES: usize = 8;
/// Most tool names kept from `tools/list`.
const MAX_TOOLS: usize = 256;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Builds a bounded `ureq::Agent`. Custom servers use platform root certificates
/// so self-hosted corporate CAs work.
pub(crate) fn build_agent(custom_server: bool, timeout: Duration) -> ureq::Agent {
    let roots = if custom_server {
        ureq::tls::RootCerts::PlatformVerifier
    } else {
        ureq::tls::RootCerts::WebPki
    };
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(0)
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(roots).build())
        .build()
        .into()
}

/// Stateful Streamable HTTP MCP session against `<api_url>/mcp`.
pub(crate) struct McpTransport {
    agent: ureq::Agent,
    endpoint: String,
    token: SecretString,
    tenant: Option<String>,
    session_id: Option<String>,
    initialized: bool,
}

impl McpTransport {
    pub(crate) fn new(
        api_url: &str,
        custom_server: bool,
        token: SecretString,
        tenant: Option<String>,
        timeout: Duration,
    ) -> Self {
        let base = api_url.trim_end_matches('/');
        let endpoint = if base.ends_with("/mcp") {
            base.to_owned()
        } else {
            format!("{base}/mcp")
        };
        Self {
            agent: build_agent(custom_server, timeout),
            endpoint,
            token,
            tenant: tenant.filter(|s| !s.trim().is_empty()),
            session_id: None,
            initialized: false,
        }
    }

    /// Calls an MCP tool by name and decodes its structured or JSON-text result.
    pub(crate) fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value> {
        self.ensure_initialized()?;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments,
            }
        });
        let result = self.rpc(payload)?;
        decode_tool_result(&result)
    }

    /// Names of the tools the server lists (`tools/list`), following up to
    /// [`MAX_TOOL_PAGES`] pages of `nextCursor`.
    pub(crate) fn list_tools(&mut self) -> Result<Vec<String>> {
        self.ensure_initialized()?;
        let mut names = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_TOOL_PAGES {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let params = match &cursor {
                Some(cursor) => json!({ "cursor": cursor }),
                None => json!({}),
            };
            let result = self.rpc(json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/list",
                "params": params,
            }))?;
            let Some(tools) = result.get("tools").and_then(Value::as_array) else {
                // Not a tools/list answer: the caller assumes every tool.
                return Err(Error::Mcp {
                    code: -32601,
                    message: "tools/list returned no tools array".to_owned(),
                });
            };
            for tool in tools {
                if let Some(name) = tool.get("name").and_then(Value::as_str)
                    && names.len() < MAX_TOOLS
                {
                    names.push(crate::model::clean_line(name, 80));
                }
            }
            cursor = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
                .map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(names)
    }

    fn ensure_initialized(&mut self) -> Result<()> {
        if self.initialized {
            return Ok(());
        }
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let init = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {
                    "name": "sheprd",
                    "version": sheprd_updater::APP_VERSION,
                }
            }
        });
        let _ = self.rpc(init)?;
        self.initialized = true;
        // Best-effort `notifications/initialized` per MCP Streamable HTTP spec.
        let _ = self.notify(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        }));
        Ok(())
    }

    fn notify(&mut self, payload: Value) -> Result<()> {
        let mut req = self
            .agent
            .post(&self.endpoint)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header(
                "User-Agent",
                &format!("sheprd/{}", sheprd_updater::APP_VERSION),
            )
            .header(
                "Authorization",
                &format!("Bearer {}", self.token.expose_secret()),
            );
        if let Some(tenant) = &self.tenant {
            req = req.header("X-Greptile-Tenant", tenant);
        }
        if let Some(session_id) = &self.session_id {
            req = req.header("Mcp-Session-Id", session_id);
        }
        let body = serde_json::to_vec(&payload)?;
        let _ = req.send(&body[..])?;
        Ok(())
    }

    fn rpc(&mut self, payload: Value) -> Result<Value> {
        let mut req = self
            .agent
            .post(&self.endpoint)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header(
                "User-Agent",
                &format!("sheprd/{}", sheprd_updater::APP_VERSION),
            )
            .header(
                "Authorization",
                &format!("Bearer {}", self.token.expose_secret()),
            );
        if let Some(tenant) = &self.tenant {
            req = req.header("X-Greptile-Tenant", tenant);
        }
        if let Some(session_id) = &self.session_id {
            req = req.header("Mcp-Session-Id", session_id);
        }
        let body = serde_json::to_vec(&payload)?;
        let response = req.send(&body[..])?;
        let status = response.status().as_u16();
        if let Some(session) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.session_id = Some(session.to_owned());
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !(200..=299).contains(&status) {
            let reset = rate_limit_reset(response.headers(), Utc::now());
            return Err(match status {
                401 => Error::Authentication,
                403 => Error::Forbidden,
                429 => Error::RateLimit { reset },
                other => Error::Status(other),
            });
        }
        let bytes = read_bounded(response)?;
        let envelope = if content_type.contains("text/event-stream") {
            parse_sse_json(&bytes)?
        } else {
            serde_json::from_slice::<Value>(&bytes)?
        };
        if let Some(error) = envelope.get("error") {
            let code = error.get("code").and_then(Value::as_i64).unwrap_or(-1);
            let raw = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown MCP error");
            if is_tenant_required(raw, error) {
                return Err(Error::TenantRequired);
            }
            if is_insufficient_scope(raw) {
                return Err(Error::InsufficientScope);
            }
            // Shown in flashes and banners: cleaned and capped like a tool error.
            return Err(Error::Mcp {
                code,
                message: crate::model::clean_line(raw, 240),
            });
        }
        Ok(envelope.get("result").cloned().unwrap_or(envelope))
    }
}

/// Reads an HTTP response body up to [`RESPONSE_LIMIT`] bytes into a zeroizing buffer.
pub(crate) fn read_bounded(
    mut response: ureq::http::Response<ureq::Body>,
) -> Result<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    response
        .body_mut()
        .as_reader()
        .take(RESPONSE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::Read)?;
    if bytes.len() as u64 > RESPONSE_LIMIT {
        return Err(Error::Size);
    }
    Ok(bytes)
}

/// Extracts the JSON-RPC response object from a `text/event-stream` response.
pub(crate) fn parse_sse_json(bytes: &[u8]) -> Result<Value> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        Error::Read(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid UTF-8 SSE",
        ))
    })?;
    let mut last_json: Option<Value> = None;
    let mut event_data = String::new();
    for line in text.lines().chain(std::iter::once("")) {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            if !event_data.is_empty() {
                if let Ok(parsed) = serde_json::from_str::<Value>(&event_data) {
                    if parsed.get("result").is_some() || parsed.get("error").is_some() {
                        return Ok(parsed);
                    }
                    last_json = Some(parsed);
                }
                event_data.clear();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("data:") {
            if !event_data.is_empty() {
                event_data.push('\n');
            }
            event_data.push_str(rest.trim_start());
        }
    }
    last_json.ok_or_else(|| Error::Mcp {
        code: -32700,
        message: "empty SSE stream from the review service".to_owned(),
    })
}

/// Decodes an MCP `tools/call` `result` object: handles `isError`,
/// `structuredContent`, and JSON embedded in `content[..].text`.
pub(crate) fn decode_tool_result(result: &Value) -> Result<Value> {
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if is_error {
        let text = first_content_text(result).unwrap_or("tool call failed");
        if text.contains("tenant_required") {
            return Err(Error::TenantRequired);
        }
        if is_insufficient_scope(text) {
            return Err(Error::InsufficientScope);
        }
        return Err(Error::Mcp {
            code: -32000,
            message: crate::model::clean_line(text, 240),
        });
    }
    if let Some(structured) = result.get("structuredContent").filter(|v| !v.is_null()) {
        return Ok(structured.clone());
    }
    if let Some(text) = first_content_text(result) {
        if text.contains("tenant_required")
            && serde_json::from_str::<Value>(text)
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
                .as_deref()
                == Some("tenant_required")
        {
            return Err(Error::TenantRequired);
        }
        if let Ok(parsed) = serde_json::from_str::<Value>(text) {
            return Ok(parsed);
        }
        return Ok(Value::String(text.to_owned()));
    }
    Ok(result.clone())
}

fn first_content_text(result: &Value) -> Option<&str> {
    result
        .get("content")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|entry| {
            let kind = entry.get("type").and_then(Value::as_str);
            if kind == Some("text") || kind.is_none() {
                entry.get("text").and_then(Value::as_str)
            } else {
                None
            }
        })
}

/// Whether an error is Greptile's "Insufficient scope. Required: read", sent
/// when the OAuth token was granted without the scope a tool needs.
fn is_insufficient_scope(message: &str) -> bool {
    let message = message.trim_start().to_ascii_lowercase();
    message.starts_with("insufficient scope") || message.starts_with("insufficient_scope")
}

fn is_tenant_required(message: &str, error: &Value) -> bool {
    message.to_ascii_lowercase().contains("tenant_required")
        || error
            .get("data")
            .and_then(|d| d.get("code"))
            .and_then(Value::as_str)
            == Some("tenant_required")
}
