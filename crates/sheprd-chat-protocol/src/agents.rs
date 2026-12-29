//! The agents `herdr-acp` starts by name, which clients such as Sheprd
//! offer and pass on its command line. One table, so the program and its
//! clients cannot disagree about which names exist.

use std::{fmt, str::FromStr};

macro_rules! agents {
    ($($variant:ident => $name:literal, $display:literal, $login:literal, [$(($program:literal $(, $arg:literal)*)),+ $(,)?];)+) => {
        /// An agent `herdr-acp` starts by name.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum Agent {
            $($variant,)+
        }

        impl Agent {
            pub const ALL: &[Self] = &[$(Self::$variant,)+];

            /// Each agent's [`Self::name`], in [`Self::ALL`] order, for errors
            /// that list the names a setting may hold.
            pub const NAMES: &[&str] = &[$($name,)+];

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            pub fn display_name(self) -> &'static str {
                match self {
                    $(Self::$variant => $display,)+
                }
            }

            /// How to sign in when the agent says it needs authentication.
            pub fn login_hint(self) -> &'static str {
                match self {
                    $(Self::$variant => $login,)+
                }
            }

            /// Commands that start the agent's ACP server, most direct first.
            pub fn candidates(self) -> &'static [(&'static str, &'static [&'static str])] {
                match self {
                    $(Self::$variant => &[$(($program, &[$($arg),*])),+],)+
                }
            }
        }
    };
}

agents! {
    // keep-sorted start
    Antigravity => "antigravity", "Antigravity", "run `agy acp --login` to sign in with Google", [("agy", "acp")];
    Claude => "claude", "Claude", "open a terminal, run `claude`, and use /login", [("claude-agent-acp"), ("npx", "-y", "@agentclientprotocol/claude-agent-acp")];
    Codex => "codex", "Codex", "run `codex login`", [("codex-acp"), ("npx", "-y", "@agentclientprotocol/codex-acp")];
    Copilot => "copilot", "Copilot", "run `copilot` and use /login, or for GitHub Enterprise `copilot login --host HOST` with GH_HOST set", [("copilot", "--acp")];
    Gemini => "gemini", "Gemini", "run `gemini` once to sign in", [("gemini", "--acp")];
    Kimi => "kimi", "Kimi Code", "run `kimi login`", [("kimi", "acp")];
    Muse => "muse", "Muse Code", "run `muse login`", [("muse", "acp")];
    Opencode => "opencode", "OpenCode", "run `opencode auth login`", [("opencode", "acp")];
    Pi => "pi", "Pi", "run `pi` and use /login, or set your provider's API key", [("pi-acp"), ("npx", "-y", "pi-acp")];
    // keep-sorted end
}

/// A name that is not a built-in agent.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("unknown agent")]
pub struct UnknownAgent;

impl FromStr for Agent {
    type Err = UnknownAgent;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|agent| agent.name() == name)
            .ok_or(UnknownAgent)
    }
}

impl fmt::Display for Agent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// On the wire an agent is its name, as on `herdr-acp`'s command line.
impl serde::Serialize for Agent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> serde::Deserialize<'de> for Agent {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        name.parse()
            .map_err(|_| serde::de::Error::unknown_variant(&name, &[]))
    }
}

impl Agent {
    /// Every name, comma-separated, for messages.
    pub fn names() -> String {
        Self::ALL
            .iter()
            .map(|agent| agent.name())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The environment variable a chat carries its pi program choice in; unset
/// or unknown, a Pi chat starts [`PiProgram::default`]. Every chat and
/// landing carries it whatever agent it starts with: a chat can switch
/// agents mid-conversation, and the worker reads this when it starts the
/// agent a switch names. It is inert for an agent that is not Pi.
pub const PI_PROGRAM_ENV: &str = "SHEPRD_PI_PROGRAM";

/// Declares each pi-family program once: its variant, the program name and
/// command that starts it, and how Settings titles it, in the order the
/// picker lists them.
macro_rules! pi_programs {
    ($($(#[$attr:meta])* $variant:ident => $name:literal, $label:literal;)+) => {
        /// Which pi-family program a Pi chat starts: pi itself, or a build
        /// of pi under another name speaking its protocol.
        #[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
        pub enum PiProgram {
            $($(#[$attr])* $variant,)+
        }

        impl PiProgram {
            /// Every program, in the order pickers list them; the first is
            /// the default a chat starts with.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// `ALL`'s names, for errors that list what a choice may say.
            const NAMES: &'static [&'static str] = &[$($name,)+];

            /// The program's name, which is also the command that starts it.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// How Settings titles it.
            pub fn label(self) -> &'static str {
                match self {
                    $(Self::$variant => $label,)+
                }
            }

            /// The program `name` names.
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl serde::Serialize for PiProgram {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.name())
            }
        }

        impl<'de> serde::Deserialize<'de> for PiProgram {
            fn deserialize<D: serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                let name = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
                Self::from_name(&name)
                    .ok_or_else(|| serde::de::Error::unknown_variant(&name, &Self::NAMES))
            }
        }
    };
}

pi_programs! {
    /// pi itself, the default.
    #[default]
    Pi => "pi", "Pi";
    /// Pi-Bolt, a build of pi under its own name.
    PiBolt => "pi-bolt", "Pi-Bolt";
    /// pig, a build of pi under its own name.
    Pig => "pig", "pig";
}
