//! `[chat] component_look`: how the cards agents draw in messages look.
//! Each card may ask for one of the looks; pinning one here overrides it.

use serde::Deserialize;
use sheprd_mods::Look;

/// Declares each mode once: its variant, the config value that selects it,
/// and how Settings titles it, in the order Settings lists them.
macro_rules! component_looks {
    ($($(#[$doc:meta])* $variant:ident => $name:literal, $label:literal;)+) => {
        /// Which look agents' cards take.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum ComponentLook {
            $($(#[$doc])* $variant,)+
        }

        impl ComponentLook {
            /// Every mode, in the order Settings lists them.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// `ALL`'s names, for errors that list what a config may say.
            const NAMES: &'static [&'static str] = &[$($name,)+];

            /// The config value that selects it.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// How Settings titles it.
            pub fn label(self) -> String {
                crate::i18n::message(self.message(), &[])
            }

            /// The message naming it.
            pub const fn message(self) -> &'static str {
                match self {
                    $(Self::$variant => $label,)+
                }
            }
        }
    };
}

component_looks! {
    /// The agent picks the one that suits what it shows.
    #[default]
    Auto => "auto", "chat-component-look-auto";
    Quiet => "quiet", "chat-component-look-quiet";
    Card => "card", "chat-component-look-card";
    Tiles => "tiles", "chat-component-look-tiles";
    Instrument => "instrument", "chat-component-look-instrument";
}

impl ComponentLook {
    /// The look every card takes, whatever it asks for.
    pub fn pinned(self) -> Option<Look> {
        match self {
            Self::Auto => None,
            Self::Quiet => Some(Look::Quiet),
            Self::Card => Some(Look::Card),
            Self::Tiles => Some(Look::Tiles),
            Self::Instrument => Some(Look::Instrument),
        }
    }
}

impl<'de> Deserialize<'de> for ComponentLook {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::ALL
            .iter()
            .copied()
            .find(|mode| mode.name() == name)
            .ok_or_else(|| serde::de::Error::unknown_variant(&name, Self::NAMES))
    }
}
