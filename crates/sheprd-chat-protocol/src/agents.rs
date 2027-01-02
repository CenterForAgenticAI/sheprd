//! The agents `herdr-acp` starts by name, which clients such as Sheprd
//! offer and pass on its command line. One table, so the program and its
//! clients cannot disagree about which names exist.

use std::{fmt, str::FromStr};

use moonkit_agents::{Agent as Identity, Catalog, Entry};

type Candidate = (&'static str, &'static [&'static str]);

// Keep the closed, exhaustively matchable wire enum and the static slices
// consumed by Moonframe. Moonkit also knows agents outside this protocol.
macro_rules! agents {
    // The private worker has no external program in Moonkit's catalog.
    (@identity Moltis) => { None };
    (@identity $variant:ident) => { Some(Identity::$variant) };
    ($($variant:ident => $login:literal;)+) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum Agent {
            $($variant,)+
        }

        impl Agent {
            pub const ALL: &[Self] = &[$(Self::$variant,)+];
            pub const NAMES: &[&str] = &[$(Self::$variant.name(),)+];

            pub const fn identity(self) -> Option<Identity> {
                match self {
                    $(Self::$variant => agents!(@identity $variant),)+
                }
            }

            fn from_identity(identity: Identity) -> Option<Self> {
                Self::ALL.iter().copied().find(|agent| agent.identity() == Some(identity))
            }

            pub fn login_hint(self) -> &'static str {
                match self {
                    $(Self::$variant => $login,)+
                }
            }

            /// Moonkit returns an iterator. Materialize each immutable slice once
            /// to preserve the original borrowed API.
            pub fn candidates(self) -> &'static [Candidate] {
                match self {
                    $(Self::$variant => {
                        static COMMANDS: std::sync::LazyLock<Vec<Candidate>> =
                            std::sync::LazyLock::new(|| Agent::$variant.entry()
                                .into_iter().flat_map(Entry::candidates)
                                .map(|command| (command.program, command.args)).collect());
                        &COMMANDS
                    },)+
                }
            }
        }
    };
}

agents! {
    // keep-sorted start
    Antigravity => "run `agy acp --login` to sign in with Google";
    Claude => "open a terminal, run `claude`, and use /login";
    Codex => "run `codex login`";
    Copilot => "run `copilot` and use /login, or for GitHub Enterprise `copilot login --host HOST` with GH_HOST set";
    Gemini => "run `gemini` once to sign in";
    Kimi => "run `kimi login`";
    Moltis => "configure a provider on the chat host with `sheprd-acp providers --json`";
    Muse => "run `muse login`";
    Omp => "run `omp login` or set your provider's API key";
    Opencode => "run `opencode auth login`";
    Pi => "run `pi` and use /login, or set your provider's API key";
    // keep-sorted end
}

impl Agent {
    pub fn entry(self) -> Option<Entry> {
        Catalog::Sheprd.entry(self.identity()?)
    }

    pub const fn name(self) -> &'static str {
        match self.identity() {
            Some(identity) => identity.name(),
            None => "lumen",
        }
    }

    /// Stable identifier for transcripts and settings exchanged with older clients.
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Moltis => "moltis",
            _ => self.name(),
        }
    }

    pub fn display_name(self) -> &'static str {
        self.entry().map_or("Lumen", Entry::display_name)
    }

    pub fn updater_identity(value: &str) -> Option<Self> {
        Identity::sheprd_identity(value).and_then(Self::from_identity)
    }
}

/// A name that is not a built-in agent.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("unknown agent")]
pub struct UnknownAgent;

impl FromStr for Agent {
    type Err = UnknownAgent;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        if name == Self::Moltis.name() || name == "moltis" {
            return Ok(Self::Moltis);
        }
        Catalog::Sheprd
            .lookup(name)
            .and_then(|entry| Self::from_identity(entry.agent()))
            .ok_or(UnknownAgent)
    }
}

impl fmt::Display for Agent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// Keep the original ID in saved threads and ACP frames. Older clients
/// reject an entire transcript when they encounter an unknown agent.
impl serde::Serialize for Agent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.wire_name())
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
