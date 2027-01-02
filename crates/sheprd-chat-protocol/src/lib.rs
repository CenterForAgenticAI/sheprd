//! The attach wire between the `herdr-acp` chat program and its clients.
#![doc = include_str!("../README.md")]

pub mod action_button;
pub mod agent_manage;
mod agents;
pub mod assist;
pub mod auth;
mod automatic;
pub mod automation;
pub mod brief;
mod change;
mod commit_ask;
pub mod component;
pub mod continuation;
mod delta;
pub mod directive;
pub mod disk_watch;
pub mod display;
mod draft;
mod endpoint;
mod error;
pub mod excerpt;
mod file_marker;
pub mod find;
mod frame;
pub mod github_calls;
mod guest;
pub mod handoff;
mod harnesses;
pub mod inbox;
pub mod inventory;
pub mod load_watch;
mod media;
mod model;
mod move_news;
pub mod mux;
pub mod naming;
pub mod next_step;
pub mod nudge;
mod once;
mod origin;
pub mod outline;
pub mod picks;
mod private;
pub mod proof;
pub use moonkit_lumen::protocol as providers;
pub mod prs_ready;
mod pull_author;
pub mod pull_looks;
pub mod rail;
pub mod rail_tab;
pub mod reaction;
mod relayed;
pub mod restore;
pub mod role;
pub mod run_step;
pub mod screen;
mod settings;
pub mod sharing;
pub mod shortcut_hint;
pub mod space;
pub mod state_layout;
pub mod thread;
pub mod time_limit;
pub mod watch;
mod wire;
mod worker;
pub mod worktree_rail;
pub mod worktree_reviews;

pub use agent_manage::{
    AgentInstallStage, AgentInstallStatus, MAX_AGENT_DETAIL_BYTES, MAX_AUTH_CODE_BYTES,
    ManagedAgent, ManagedAgentsStatus, StartAgentAuthRequest, SubmitAgentAuthRequest,
};
pub use agents::{Agent, PI_PROGRAM_ENV, PiProgram, UnknownAgent};
pub use auth::{AuthMethodKind, AuthOption, AuthPrompt, AuthState};
pub use automatic::{Automatic, Digest, Mark, News, Passing};
pub use brief::{Brief, MAX_BRIEFS};
pub use change::Change;
pub use commit_ask::{COMMIT_DENY, COMMIT_SIGN, CommitAsk, MAX_COMMIT_LINE, MAX_COMMITS_WAITING};
pub use delta::{DeltaSnapshot, TranscriptMeta};
pub use draft::{Draft, DraftSync, EditorId};
pub use endpoint::{
    AGENT_CHAT_ENV, ENDPOINT_ENV, EndpointId, TOKEN, endpoint_address, endpoint_dir,
    endpoint_dir_with, endpoint_path,
};
pub use error::{Error, Result};
pub use file_marker::file_markers;
pub use frame::{
    MAX_FRAME_SIZE, encode_frame, encode_frame_into, read_frame, write_frame, write_frame_buffered,
};
pub use guest::{
    GUEST_ALLOW, GUEST_DENY, Guest, GuestPrompt, MAX_GUEST_NAME, MAX_GUEST_PROMPT_SIZE,
    MAX_GUEST_TOOL, MAX_GUESTS_WAITING, shows, shows_as_written,
};
pub use harnesses::Harnesses;
pub use inventory::{AgentInfo, HostAgents, MAX_INVENTORY_BYTES};
pub use media::{
    Author, Image, ImageType, MAX_CAPTION, MAX_IMAGE_DATA, MEDIA_ID_LEN, sha256_hex, valid_media_id,
};
pub use model::*;
pub use move_news::MoveNews;
pub use once::{MAX_ONCE_MODEL, Once, OnceContext, OnceMark};
pub use origin::{Device, Origin, SPOKEN_TAG, Via, note_is_spoken};
pub use outline::{OutlineGap, OutlineTurn};
pub use pull_author::PullAuthor;
pub use rail::{
    MAX_RAIL_PANELS, MAX_WORKTREE_RAIL_PANELS, RailAction, RailBadge, RailButton, RailCell,
    RailCheckItem, RailComponent, RailError, RailKvRow, RailListItem, RailLogLine, RailMetric,
    RailPanel, RailProgress, RailScope, RailSegment, RailSource, RailStat, RailTone, RailWhen,
    WorktreeRailPanel,
};
pub use rail_tab::{RailTab, RailTabs};
pub use relayed::Relayed;
pub use role::{
    MAX_ROLE_ID, MAX_ROLE_INSTRUCTIONS, MAX_ROLE_NAME, Role, RoleBrief, RoleColor, RoleIcon,
    RoleStretch, Roles, is_role_id, is_role_name,
};
pub use settings::{MAX_SETTINGS, SETTINGS_ENV, Setting, Settings};
pub use shortcut_hint::ShortcutHint;
pub use space::{Space, SpaceTitle};
pub use wire::*;
pub use worker::{
    AgentClosed, MAX_WORKER_TEXT, StartedChat, StartedWorktree, WorkerMessage, WorkerReport,
    WorkerState,
};
pub use worktree_reviews::{
    MAX_REVIEW_FINDINGS, MAX_WORKTREE_REVIEW_REPORTS, ReviewError, ReviewKind, ReviewReportInput,
    ReviewSeverity, ReviewStatus, WorktreeReviewFinding, WorktreeReviewReport,
};

#[cfg(test)]
mod tests;
