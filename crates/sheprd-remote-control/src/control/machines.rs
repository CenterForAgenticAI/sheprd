//! Active virtual machine sessions and live frame requests between Sheprd
//! and the remote control daemon.
//!
//! Sheprd owns live Virtualization.framework VMs and borrowed remote machine
//! links; the daemon cannot reach a VM directly. Sheprd publishes the active
//! machines snapshot ([`MachineSessions`]) so paired phones know which chat
//! panes are using a VM, and answers on-demand scaled JPEG frame requests
//! ([`FrameAsk`] / [`FrameAnswer`]) only while a phone actively views a VM.

use super::changes::AskId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Most active VMs published in one snapshot.
pub const MAX_MACHINES: usize = 32;
/// Longest machine name, OS, state, or host label kept.
pub const MAX_NAME_CHARS: usize = 64;
/// Longest human-readable last-action summary kept.
pub const MAX_ACTION_CHARS: usize = 96;
/// Most chat panes or workspace IDs linked to one VM.
pub const MAX_LINKS_PER_MACHINE: usize = 32;
/// Longest pane or workspace ID kept.
pub const MAX_ID_BYTES: usize = 256;
/// Longest frame hash kept.
pub const MAX_HASH_BYTES: usize = 128;
/// Frame width bounds (pixels) that a phone may request.
pub const MIN_FRAME_WIDTH: u32 = 160;
pub const MAX_FRAME_WIDTH: u32 = 1920;
pub const DEFAULT_FRAME_WIDTH: u32 = 640;
/// JPEG quality bounds (1..=100) that a phone may request.
pub const MIN_FRAME_QUALITY: u8 = 25;
pub const MAX_FRAME_QUALITY: u8 = 90;
pub const DEFAULT_FRAME_QUALITY: u8 = 55;
/// Largest single JPEG frame payload carried over the control socket (bytes).
pub const MAX_FRAME_JPEG_BYTES: usize = 2 * 1024 * 1024;
/// Largest base64 string for [`MAX_FRAME_JPEG_BYTES`].
pub const MAX_FRAME_JPEG_BASE64: usize = MAX_FRAME_JPEG_BYTES.div_ceil(3) * 4;

/// Active virtual machine sessions on or borrowed by this computer, fenced by
/// the daemon's current layout boot ID.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MachineSessions {
    pub boot_id: String,
    #[serde(default)]
    pub machines: Vec<MachineSession>,
}

/// One active virtual machine and the chats/workspaces currently using it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MachineSession {
    pub name: String,
    /// Guest OS name (`macos` or `linux`).
    pub os: String,
    /// Lifecycle state (`running`, `starting`, `saving`, `stopped`, etc.).
    pub state: String,
    /// Remote host display label when borrowed from another Mac; absent when local.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Stable remote host endpoint ID when borrowed; absent when local.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// Chat pane IDs currently bound to or actively using this VM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panes: Vec<String>,
    /// Workspace IDs that currently hold a tab for this VM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<String>,
    /// Monotonic count of agent actions on this VM; phones in "On action" mode
    /// fetch a single fresh frame whenever this advances.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub action_seq: u64,
    /// Brief description of the most recent agent action on this VM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_action: Option<String>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl MachineSessions {
    pub fn valid(&self) -> bool {
        !self.boot_id.is_empty()
            && self.boot_id.len() <= 128
            && self.machines.len() <= MAX_MACHINES
            && self.machines.iter().all(MachineSession::valid)
            && self
                .machines
                .iter()
                .map(|m| (&m.name, &m.host_id))
                .collect::<HashSet<_>>()
                .len()
                == self.machines.len()
    }

    pub fn find(&self, name: &str, host_id: Option<&str>) -> Option<&MachineSession> {
        if let Some(host_id) = host_id {
            return self
                .machines
                .iter()
                .find(|m| m.name == name && m.host_id.as_deref() == Some(host_id));
        }
        // When host is omitted (legacy clients), prefer a local VM first, then a
        // uniquely named borrowed VM.
        if let Some(local) = self
            .machines
            .iter()
            .find(|m| m.name == name && m.host_id.is_none())
        {
            return Some(local);
        }
        let mut matches = self.machines.iter().filter(|m| m.name == name);
        let first = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        Some(first)
    }
}

impl MachineSession {
    pub fn valid(&self) -> bool {
        valid_label(&self.name)
            && valid_label(&self.os)
            && valid_label(&self.state)
            && self.host.as_deref().is_none_or(valid_label)
            && self.host_id.as_deref().is_none_or(valid_id)
            && self.panes.len() <= MAX_LINKS_PER_MACHINE
            && self.workspaces.len() <= MAX_LINKS_PER_MACHINE
            && self.panes.iter().all(|id| valid_id(id))
            && self.workspaces.iter().all(|id| valid_id(id))
            && self.last_action.as_deref().is_none_or(valid_action)
    }
}

fn valid_label(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= MAX_NAME_CHARS
        && !text.chars().any(char::is_control)
}

fn valid_action(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= MAX_ACTION_CHARS
        && !text.chars().any(char::is_control)
}

fn valid_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_ID_BYTES && !text.chars().any(char::is_control)
}

/// One phone's on-demand request for a scaled VM frame, queued for Sheprd.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FrameAsk {
    pub id: AskId,
    pub name: String,
    /// Stable remote host endpoint ID when requesting a borrowed VM; `None` for local.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub width: u32,
    pub quality: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

impl FrameAsk {
    pub fn valid(&self) -> bool {
        valid_label(&self.name)
            && self.host.as_deref().is_none_or(valid_id)
            && (MIN_FRAME_WIDTH..=MAX_FRAME_WIDTH).contains(&self.width)
            && (MIN_FRAME_QUALITY..=MAX_FRAME_QUALITY).contains(&self.quality)
            && self.since.as_deref().is_none_or(|h| {
                !h.is_empty() && h.len() <= MAX_HASH_BYTES && !h.chars().any(char::is_control)
            })
    }
}

/// Sheprd's answer to a [`FrameAsk`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "answer")]
pub enum FrameAnswer {
    /// A scaled JPEG frame, or `jpeg: None` when the screen still matches `since`.
    Frame {
        hash: String,
        width: u32,
        height: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        jpeg: Option<String>,
    },
    Failed {
        failure: FrameFailure,
    },
}

impl FrameAnswer {
    pub fn valid(&self) -> bool {
        match self {
            Self::Frame {
                hash,
                width,
                height,
                jpeg,
            } => {
                !hash.is_empty()
                    && hash.len() <= MAX_HASH_BYTES
                    && !hash.chars().any(char::is_control)
                    && *width > 0
                    && *height > 0
                    && jpeg
                        .as_deref()
                        .is_none_or(|b64| !b64.is_empty() && b64.len() <= MAX_FRAME_JPEG_BASE64)
            }
            Self::Failed { .. } => true,
        }
    }
}

/// Why Sheprd could not capture a VM frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum FrameFailure {
    // keep-sorted start
    #[error("that virtual machine is not running")]
    NotFound,
    #[error("the virtual machine's desktop is not ready yet")]
    NotReady,
    #[error("that virtual machine is not running")]
    NotRunning,
    #[error("virtual machine screen capture is unavailable on this host")]
    Unsupported,
    // keep-sorted end
    #[error("could not capture the virtual machine screen")]
    #[serde(other)]
    Unavailable,
}

/// Clamps and buckets a requested frame width so concurrent viewers share cache
/// entries and requests stay within bounds.
pub fn normalize_width(width: Option<u32>) -> u32 {
    let clamped = width
        .unwrap_or(DEFAULT_FRAME_WIDTH)
        .clamp(MIN_FRAME_WIDTH, MAX_FRAME_WIDTH);
    // Bucket to multiples of 64px (except at exact bounds) for cache hits.
    ((clamped + 31) / 64 * 64).clamp(MIN_FRAME_WIDTH, MAX_FRAME_WIDTH)
}

/// Clamps and buckets a requested JPEG quality to multiples of 5.
pub fn normalize_quality(quality: Option<u8>) -> u8 {
    let clamped = quality
        .unwrap_or(DEFAULT_FRAME_QUALITY)
        .clamp(MIN_FRAME_QUALITY, MAX_FRAME_QUALITY);
    ((clamped + 2) / 5 * 5).clamp(MIN_FRAME_QUALITY, MAX_FRAME_QUALITY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_width_and_quality_into_bounded_buckets() {
        assert_eq!(normalize_width(None), 640);
        assert_eq!(normalize_width(Some(50)), MIN_FRAME_WIDTH);
        assert_eq!(normalize_width(Some(650)), 640);
        assert_eq!(normalize_width(Some(9999)), MAX_FRAME_WIDTH);
        assert_eq!(normalize_quality(None), 55);
        assert_eq!(normalize_quality(Some(1)), MIN_FRAME_QUALITY);
        assert_eq!(normalize_quality(Some(57)), 55);
        assert_eq!(normalize_quality(Some(99)), MAX_FRAME_QUALITY);
    }

    #[test]
    fn validates_machine_sessions_bounds_and_uniqueness() {
        let valid = MachineSessions {
            boot_id: "boot-1".into(),
            machines: vec![MachineSession {
                name: "linux-dev".into(),
                os: "linux".into(),
                state: "running".into(),
                host: None,
                host_id: None,
                panes: vec!["w1:p1".into()],
                workspaces: vec!["w1".into()],
                action_seq: 3,
                last_action: Some("Clicking (640, 400)".into()),
            }],
        };
        assert!(valid.valid());

        let dup = MachineSessions {
            boot_id: "boot-1".into(),
            machines: vec![valid.machines[0].clone(), valid.machines[0].clone()],
        };
        assert!(!dup.valid());

        // Same VM name on local + borrowed host is valid and disambiguated by host_id.
        let mut borrowed = valid.machines[0].clone();
        borrowed.host = Some("Mac Studio".into());
        borrowed.host_id = Some("ep-studio".into());
        let both = MachineSessions {
            boot_id: "boot-1".into(),
            machines: vec![valid.machines[0].clone(), borrowed],
        };
        assert!(both.valid());
        assert_eq!(
            both.find("linux-dev", None).map(|m| m.host_id.as_deref()),
            Some(None)
        );
        assert_eq!(
            both.find("linux-dev", Some("ep-studio"))
                .and_then(|m| m.host_id.as_deref()),
            Some("ep-studio")
        );
        assert!(both.find("linux-dev", Some("ep-unknown")).is_none());
    }
}
