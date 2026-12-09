//! Headless authentication helpers for ACP agents, shared via
//! [`sheprd_client::agent_manage::auth`].

#[allow(unused_imports)]
pub(crate) use sheprd_client::agent_manage::auth::{
    AuthEvent, AuthRunner, api_key_env_var, extract_device_code, extract_url_for_agent,
    is_allowed_auth_url, load_env_file, methods_for, prompt_for, save_api_key, saved_env,
    strip_ansi,
};
