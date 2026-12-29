/// What runs a terminal. A settings file names one as a [`SavedBackend`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TerminalBackend {
    #[serde(rename = "herdr")]
    Herdr,
    #[serde(rename = "herdr-core")]
    Core,
    #[serde(rename = "tmux")]
    Tmux,
    #[serde(rename = "sheprd")]
    Sheprd,
}

impl TerminalBackend {
    pub fn available(self, tmux: bool) -> bool {
        self != Self::Tmux || tmux
    }

    /// The backend for new terminals: `choice`, else Herdr 2, as for one this
    /// build cannot run. The older `herdr_2_terminals` is not asked: true is
    /// the default now, and false is what every settings file was written with.
    pub fn selected(choice: Option<Self>, tmux: bool) -> Self {
        choice
            .filter(|backend| backend.available(tmux))
            .unwrap_or(Self::Core)
    }

    pub fn owner(id: &crate::TerminalId) -> Self {
        if id.is_sheprd() {
            Self::Sheprd
        } else if id.is_tmux() {
            Self::Tmux
        } else {
            Self::Core
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [Self::Herdr, Self::Core, Self::Tmux, Self::Sheprd]
            .into_iter()
            .find(|choice| choice.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Herdr => "herdr",
            Self::Core => "herdr-core",
            Self::Tmux => "tmux",
            Self::Sheprd => "sheprd",
        }
    }
}

/// `terminal_backend` as a settings file holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SavedBackend {
    /// Herdr 1, saved before Herdr 2 became the default. It asks for nothing
    /// now, so its users move to Herdr 2 where a host has it.
    #[serde(rename = "herdr")]
    OldHerdr1,
    /// Herdr 1, chosen since.
    #[serde(rename = "herdr-1")]
    Herdr1,
    #[serde(rename = "herdr-core")]
    Core,
    #[serde(rename = "tmux")]
    Tmux,
    #[serde(rename = "sheprd")]
    Sheprd,
}

impl SavedBackend {
    /// The backend the user chose, if this still says one.
    pub fn choice(self) -> Option<TerminalBackend> {
        match self {
            Self::OldHerdr1 => None,
            Self::Herdr1 => Some(TerminalBackend::Herdr),
            Self::Core => Some(TerminalBackend::Core),
            Self::Tmux => Some(TerminalBackend::Tmux),
            Self::Sheprd => Some(TerminalBackend::Sheprd),
        }
    }

    /// The value that saves a choice of `backend`.
    pub fn name(backend: TerminalBackend) -> &'static str {
        match backend {
            TerminalBackend::Herdr => "herdr-1",
            other => other.name(),
        }
    }
}

/// The provider for the first pane of a new checkout. T3 starts a thread
/// served by sheprd-acp on the host's terminal transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WorktreeBackend {
    #[serde(rename = "t3code")]
    T3,
    #[serde(untagged)]
    Terminal(TerminalBackend),
}

impl WorktreeBackend {
    pub const HERDR: Self = Self::Terminal(TerminalBackend::Herdr);
    pub const CORE: Self = Self::Terminal(TerminalBackend::Core);
    pub const TMUX: Self = Self::Terminal(TerminalBackend::Tmux);
    pub const SHEPRD: Self = Self::Terminal(TerminalBackend::Sheprd);

    pub fn parse(name: &str) -> Option<Self> {
        [Self::HERDR, Self::CORE, Self::TMUX, Self::SHEPRD, Self::T3]
            .into_iter()
            .find(|choice| choice.name() == name)
    }

    /// The name [`Self::parse`] reads back.
    pub fn name(self) -> &'static str {
        match self {
            Self::Terminal(terminal) => terminal.name(),
            Self::T3 => "t3code",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HERDR => "Herdr 1",
            Self::CORE => "Herdr 2",
            Self::TMUX => "tmux",
            Self::SHEPRD => "Sheprd",
            Self::T3 => "T3 Code",
        }
    }
}
