//! `[locks]`: path-scoped tab file locks and automatic agent hook coordination.
use serde::Deserialize;

/// Default maximum wait for automatic agent PreToolUse lock hooks, in seconds.
pub const DEFAULT_HOOK_WAIT_SECONDS: u64 = 60;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct LocksConfig {
    /// Whether managed agent tool hooks (`sheprd lock hook pre-tool-use`) claim
    /// path locks automatically before file edits and mutating Git commands.
    pub auto_hooks: bool,
    /// Seconds a managed PreToolUse hook waits for a conflicting lock before
    /// blocking the tool call (clamped to 1..=600).
    pub hook_wait_seconds: u64,
}

impl Default for LocksConfig {
    fn default() -> Self {
        Self {
            auto_hooks: false,
            hook_wait_seconds: DEFAULT_HOOK_WAIT_SECONDS,
        }
    }
}

impl LocksConfig {
    pub(crate) fn resolved(mut self) -> Self {
        self.hook_wait_seconds = self
            .hook_wait_seconds
            .clamp(1, crate::control::protocol::MAX_WAIT_SECONDS);
        self
    }
}
