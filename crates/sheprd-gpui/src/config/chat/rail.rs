//! `[chat] rail`: what draws the right pane beside a native ACP chat.
//! `"luau"` (the default) runs the bundled Luau layout (progress bar, tinted
//! status badges, and dividers), `"classic"` runs the built-in Rust rail, and
//! any mod identifier names a folder in `<config>/sheprd/gpui-mods/<name>/`
//! declaring `places = ["chat_rail"]`.

use serde::Deserialize;

/// Which implementation draws the ACP chat right pane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChatRailMode {
    /// Bundled Luau session rail (progress bar, tinted badges, dividers).
    #[default]
    Luau,
    /// Original built-in Rust chat rail.
    Classic,
    /// Custom Luau mod from `<config>/sheprd/gpui-mods/<name>/`.
    Mod(String),
}

impl ChatRailMode {
    /// The config value that selects this rail.
    pub fn name(&self) -> &str {
        match self {
            Self::Luau => "luau",
            Self::Classic => "classic",
            Self::Mod(name) => name.as_str(),
        }
    }

    /// How Settings titles this rail.
    pub fn label(&self) -> String {
        match self {
            Self::Luau => crate::i18n::fl!("chat-rail-mode-luau"),
            Self::Classic => crate::i18n::fl!("chat-rail-mode-classic"),
            Self::Mod(name) => name.clone(),
        }
    }

    /// Parses a config value: `"luau"`, `"classic"`, or a valid mod identifier.
    pub fn parse(value: &str) -> Result<Self, sheprd_mods::Problem> {
        match value {
            "luau" => Ok(Self::Luau),
            "classic" => Ok(Self::Classic),
            other => {
                sheprd_mods::identifier(other)?;
                Ok(Self::Mod(other.to_owned()))
            }
        }
    }
}

impl<'de> Deserialize<'de> for ChatRailMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(|_| {
            serde::de::Error::unknown_variant(&value, &["luau", "classic", "<mod-name>"])
        })
    }
}
