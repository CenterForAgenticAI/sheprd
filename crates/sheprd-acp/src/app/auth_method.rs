//! How Antigravity and Gemini sign in: the method asked for, or the one the
//! credentials at hand allow.

fn has_saved_env(agent: crate::agents::Agent, key: &str) -> bool {
    crate::agent_auth::saved_env(agent)
        .iter()
        .any(|(k, _)| k == key)
}

/// Authenticates Antigravity through the ACP method the person selected, or
/// a credential explicitly present in the chat's environment or saved env file.
pub(super) fn antigravity_auth_method() -> String {
    let requested = std::env::var("SHEPRD_ANTIGRAVITY_AUTH_METHOD").ok();
    antigravity_auth_method_for(
        requested.as_deref(),
        std::env::var_os("GEMINI_API_KEY").is_some()
            || has_saved_env(crate::agents::Agent::Antigravity, "GEMINI_API_KEY"),
        std::env::var_os("GOOGLE_CLOUD_PROJECT").is_some()
            && std::env::var_os("GOOGLE_CLOUD_LOCATION").is_some(),
    )
}

pub(super) fn antigravity_auth_method_for(
    requested: Option<&str>,
    has_api_key: bool,
    has_cloud_project: bool,
) -> String {
    if let Some(method) = requested.filter(|method| !method.is_empty()) {
        return method.to_owned();
    }
    if has_api_key {
        return "gemini-api-key".to_owned();
    }
    if has_cloud_project {
        return "agent-platform".to_owned();
    }
    "oauth-personal".to_owned()
}

/// The ACP authentication method Gemini should try when a session asks for
/// sign-in, from an explicit override or configured credentials.
pub(super) fn gemini_auth_method() -> String {
    let requested = std::env::var("SHEPRD_GEMINI_AUTH_METHOD").ok();
    let use_vertex = std::env::var("GOOGLE_GENAI_USE_VERTEXAI")
        .ok()
        .is_some_and(|value| {
            !matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "" | "0" | "false"
            )
        });
    gemini_auth_method_for(
        requested.as_deref(),
        std::env::var_os("GEMINI_API_KEY").is_some()
            || has_saved_env(crate::agents::Agent::Gemini, "GEMINI_API_KEY"),
        use_vertex
            || (std::env::var_os("GOOGLE_CLOUD_PROJECT").is_some()
                && std::env::var_os("GOOGLE_CLOUD_LOCATION").is_some())
            || std::env::var_os("GOOGLE_API_KEY").is_some(),
        std::env::var_os("GOOGLE_GEMINI_BASE_URL").is_some(),
    )
}

pub(super) fn gemini_auth_method_for(
    requested: Option<&str>,
    has_api_key: bool,
    has_vertex: bool,
    has_gateway: bool,
) -> String {
    if let Some(method) = requested.filter(|method| !method.is_empty()) {
        return method.to_owned();
    }
    if has_api_key {
        return "gemini-api-key".to_owned();
    }
    if has_vertex {
        return "vertex-ai".to_owned();
    }
    if has_gateway {
        return "gateway".to_owned();
    }
    "oauth-personal".to_owned()
}
