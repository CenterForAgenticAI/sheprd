//! The new worktree dialog's last choices, kept for the next dialog in
//! every window and across runs: where the checkout landed, and the backend
//! it was created on.

use super::Landing;
use crate::{
    config::TerminalBackend, menu::worktree_backend::Backend, state_file, teleport::AgentKind,
};
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The file only ever holds one short agent name, two flags, and two backend names.
const MAX_FILE_BYTES: u64 = 256;
const FILE: &str = "worktree-landing.json";

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Saved {
    /// The agent kind's name; see [`AgentKind::parse`]. Absent for the terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    /// Whether the agent opens as a chat. Absent, as older files have it,
    /// for an agent in the terminal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    chat: bool,
    /// The backend's name; see [`Backend::parse`]. Absent until a worktree
    /// was created from the dialog, as in older files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backend: Option<String>,
    /// The terminal backend (`herdr`, `herdr-core`, or `tmux`) last used for
    /// a space, terminal, or worktree. Absent in older files, which fall back
    /// to `backend` when it names a terminal backend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space_backend: Option<String>,
    /// Whether the file is from after Herdr 2 became the default. Before,
    /// `herdr` was mostly recorded for users who never chose it, so an older
    /// file's is forgotten once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    herdr_2_default: bool,
}

impl From<Landing> for Saved {
    fn from(landing: Landing) -> Self {
        let (agent, chat) = match landing {
            Landing::Terminal => (None, false),
            Landing::Agent(kind) => (Some(kind.name()), false),
            Landing::Chat(agent) => (Some(agent.wire_name()), true),
        };
        Self {
            agent: agent.map(str::to_owned),
            chat,
            backend: None,
            space_backend: None,
            herdr_2_default: true,
        }
    }
}

/// An unknown agent, from a newer or edited file, lands in the terminal.
#[cfg(test)]
pub(super) fn parse(bytes: &[u8]) -> crate::Result<Landing> {
    parse_saved(bytes).map(|(landing, _, _)| landing)
}

/// The landing and backends a file holds. An unknown backend is forgotten,
/// so the dialog offers its own default.
fn parse_saved(bytes: &[u8]) -> crate::Result<(Landing, Option<Backend>, Option<TerminalBackend>)> {
    let saved: Saved = serde_json::from_slice(bytes)?;
    let kept = |terminal| saved.herdr_2_default || terminal != TerminalBackend::Herdr;
    let backend = saved
        .backend
        .as_deref()
        .and_then(Backend::parse)
        .filter(|backend| !matches!(backend, Backend::Terminal(terminal) if !kept(*terminal)));
    let space_backend = saved
        .space_backend
        .as_deref()
        .and_then(TerminalBackend::parse)
        .filter(|terminal| kept(*terminal))
        .or(match backend {
            Some(Backend::Terminal(terminal)) => Some(terminal),
            _ => None,
        });
    let Some(name) = saved.agent.as_deref() else {
        return Ok((Landing::Terminal, backend, space_backend));
    };
    let landing = if saved.chat {
        name.parse().map_or(Landing::Terminal, Landing::Chat)
    } else {
        AgentKind::parse(name).map_or(Landing::Terminal, Landing::Agent)
    };
    Ok((landing, backend, space_backend))
}

/// The landing and backend chosen last, kept for the next dialog.
#[derive(Default)]
pub(crate) struct Remembered {
    landing: Landing,
    backend: Option<Backend>,
    space_backend: Option<TerminalBackend>,
    writer: Option<state_file::Writer<Saved>>,
    quitting: bool,
}

impl Global for Remembered {}

impl Remembered {
    fn path() -> Option<PathBuf> {
        crate::preferences::state_dir().map(|dir| dir.join(FILE))
    }

    /// Called before starting GPUI. A missing or damaged file lands in the
    /// terminal and remembers no backend.
    pub(crate) fn load() -> Self {
        Self::at(Self::path())
    }

    fn at(path: Option<PathBuf>) -> Self {
        let (landing, backend, space_backend) = path
            .as_deref()
            .map(|path| {
                state_file::read(path, MAX_FILE_BYTES).and_then(|bytes| {
                    bytes
                        .as_deref()
                        .map_or(Ok((Landing::Terminal, None, None)), parse_saved)
                })
            })
            .transpose()
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Cannot restore the new worktree landing");
                None
            })
            .unwrap_or_default();
        let writer = path.and_then(|path| {
            state_file::Writer::start("worktree-landing", path)
                .inspect_err(|error| {
                    tracing::warn!(%error, "Cannot start the worktree landing worker");
                })
                .ok()
        });
        Self {
            landing,
            backend,
            space_backend,
            writer,
            quitting: false,
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let remembered = cx.global_mut::<Self>();
            remembered.quitting = true;
            let writer = remembered.writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// The landing the next dialog offers first.
    pub(crate) fn landing(cx: &App) -> Landing {
        cx.try_global::<Self>()
            .map_or(Landing::Terminal, |remembered| remembered.landing)
    }

    /// The backend the last worktree was created on from the dialog, which
    /// the next dialog offers first where its host can run it.
    pub(crate) fn backend(cx: &App) -> Option<Backend> {
        cx.try_global::<Self>()?.backend
    }

    /// The terminal backend (`herdr`, `herdr-core`, or `tmux`) last used for
    /// a space, terminal, or worktree.
    pub(crate) fn space_backend(cx: &App) -> Option<TerminalBackend> {
        cx.try_global::<Self>()?.space_backend
    }

    /// Remember `landing`, creating an unsaved store for fixtures that never
    /// installed one.
    pub(crate) fn record(landing: Landing, cx: &mut App) {
        let remembered = Self::store(cx);
        if remembered.landing != landing {
            remembered.landing = landing;
            remembered.save();
        }
    }

    /// Remember `backend`, as [`Self::record`] remembers a landing.
    pub(crate) fn record_backend(backend: Backend, cx: &mut App) {
        let remembered = Self::store(cx);
        let space = match backend {
            Backend::Terminal(terminal) => Some(terminal),
            Backend::T3 => remembered.space_backend,
        };
        if remembered.backend != Some(backend) || remembered.space_backend != space {
            remembered.backend = Some(backend);
            remembered.space_backend = space;
            remembered.save();
        }
    }

    /// Remember `backend` as the terminal backend last used to create a space
    /// or terminal, without replacing the worktree dialog's own choice.
    pub(crate) fn record_space_backend(backend: TerminalBackend, cx: &mut App) {
        let remembered = Self::store(cx);
        if remembered.space_backend != Some(backend) {
            remembered.space_backend = Some(backend);
            remembered.save();
        }
    }

    fn store(cx: &mut App) -> &mut Self {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        cx.global_mut::<Self>()
    }

    fn saved(&self) -> Saved {
        Saved {
            backend: self.backend.map(|backend| backend.name().to_owned()),
            space_backend: self.space_backend.map(|backend| backend.name().to_owned()),
            ..self.landing.into()
        }
    }

    fn save(&self) {
        if self.quitting {
            return;
        }
        if let Some(writer) = &self.writer {
            writer.save(self.saved());
        }
    }
}

#[cfg(test)]
mod tests;
