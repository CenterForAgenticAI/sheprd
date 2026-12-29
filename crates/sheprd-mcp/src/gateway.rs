//! One MCP gateway per user, shared across chat providers.
mod app;
mod auth;
mod config;
mod credentials;
mod discovery;
mod error;
mod host;
mod keys;
mod policy;
pub use policy::{Policy, digest, folder_id};
mod process;
pub mod review;
mod upstream;
pub use auth::{secret_param, valid_header};
pub use config::{App, Auth, Config, Record, Server, Settings, valid_name};
pub use credentials::{PendingSignIn, SignedIn};
pub use error::{Error, Result};
pub use host::Host;
pub use keys::Keys;
mod endpoint;
pub use endpoint::{
    Connections, Inventory, Probe, connections, forward, forward_to, listen, probe, reconnect,
    tools,
};
mod listing;
pub use listing::{ToolDetail, by_access};
mod import;
pub use import::{candidates, sourced_candidates};
mod presets;
pub use presets::{
    BROWSER_MCP, BROWSER_PRESETS, PLAYWRIGHT, PRESETS, Preset, PresetCategory, PresetKind,
    command_available,
};
/// HTTP OAuth presets kept for mobile `GET /api/v2/mcp/manage` schema 1.
pub const RECOMMENDED: &[(&str, &str)] = &[
    ("Linear", "https://mcp.linear.app/mcp"),
    ("Notion", "https://mcp.notion.com/mcp"),
];
mod sharing;
pub use sharing::{Broker, Grant, TokenId};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
