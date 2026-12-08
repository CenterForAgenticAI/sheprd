//! `[greptile]` configuration table: API base URL, optional organization tenant,
//! security findings toggle, and credential storage policy. Tokens never live
//! in the config file.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use url::Url;

/// Default Greptile API origin.
pub const DEFAULT_API_URL: &str = "https://api.greptile.com";

/// Default web dashboard URL for creating API keys.
pub const API_KEYS_URL: &str = "https://app.greptile.com/api";

/// User-facing `[greptile]` settings stored in `config-gpui.local.toml`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Allow saving credentials in a private `0600` file on platforms where a
    /// keyring is otherwise required.
    pub allow_plaintext_credentials: bool,
    /// Optional custom Greptile API base URL (for self-hosted deployments).
    pub api_url: Option<String>,
    /// Optional pre-registered OAuth client ID; when unset, dynamic client
    /// registration is used against Greptile's authorization server.
    pub oauth_client_id: Option<String>,
    /// Fetch and display Greptile Security findings alongside code review issues.
    pub security_findings: bool,
    /// Organization handle or ID sent via `X-Greptile-Tenant` for multi-org OAuth.
    pub tenant: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            allow_plaintext_credentials: false,
            api_url: None,
            oauth_client_id: None,
            security_findings: true,
            tenant: None,
        }
    }
}

impl Config {
    /// Normalized API base URL without a trailing slash, validated as HTTP(S).
    /// Non-loopback endpoints must use HTTPS.
    pub fn resolved_api_url(&self) -> Result<String> {
        let raw = self
            .api_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_API_URL);
        validate_api_url(raw)
    }

    /// Trimmed non-empty tenant handle or ID, when configured.
    pub fn resolved_tenant(&self) -> Option<&str> {
        self.tenant
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Whether a custom (non-default) API server is configured.
    pub fn is_custom_server(&self) -> bool {
        self.api_url
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty() && s.trim_end_matches('/') != DEFAULT_API_URL)
    }
}

/// Validates and normalizes a Greptile API base URL. Allows `https://` for any
/// host and `http://` only for loopback addresses (local proxies and tests).
pub fn validate_api_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let url = Url::parse(trimmed).map_err(|_| Error::InvalidApiUrl)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::InvalidApiUrl);
    }
    let host = url.host_str().ok_or(Error::InvalidApiUrl)?;
    let loopback = matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]");
    match url.scheme() {
        "https" => {}
        "http" if loopback => {}
        _ => return Err(Error::InvalidApiUrl),
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}
