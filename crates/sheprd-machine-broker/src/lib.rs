//! Shared virtual machine broker for Sheprd, Moltis, ms-hub, menu bar tools,
//! and MCP clients.
//!
//! The broker enforces one exclusive driver lease per machine, priority-ordered
//! waiting (`Human` > `Agent` > `Automation`), immediate human preemption
//! (`take_over`), human emergency disconnect, read-only watchers, disposable
//! copy-on-write image clones, host VM capacity limits, a bounded secret-free
//! audit log, standalone stdio & authenticated Streamable HTTP MCP servers,
//! and per-user background service installation.

pub mod agent_log;
pub mod audit;
pub mod auth;
pub mod backend;
pub mod engine;
mod error;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod guest_io;
mod history;
pub mod install;
pub mod inventory;
pub mod mcp;
pub mod recordings;
pub mod server;
pub mod service;
pub mod setup_prompt;

pub use auth::{KeyScope, TokenStore, TokenSummary};
#[cfg(target_os = "macos")]
pub use backend::vm_service;
pub use backend::{Backend, BackendMachine, HostBackend};
pub use engine::BrokerEngine;
pub use error::{Error, Result};
pub use mcp::http::{HttpMcpConfig, HttpMcpHandle};
pub use server::ServerHandle;

#[cfg(sheprd_linked_release)]
#[path = "../../release_version.rs"]
mod release_version;

/// Release version stamped by CI (`HERDR_RELEASE_VERSION`), falling back to
/// the crate version in local builds.
pub fn version() -> &'static str {
    #[cfg(sheprd_linked_release)]
    {
        release_version::VERSION
    }
    #[cfg(not(sheprd_linked_release))]
    {
        option_env!("HERDR_RELEASE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
    }
}

#[cfg(test)]
#[path = "../../test-support/test_dir.rs"]
mod test_dir;
