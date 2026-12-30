//! Roles: what the person has the agent act as, such as a reviewer or a
//! security auditor (revision 22).
//!
//! A client sends the whole role ([`RoleBrief`]) when the person picks one,
//! so a role kept on the desktop works on every host. The chat program tells
//! the agent its instructions with the next prompt, and shows every client
//! which role held which stretch of the conversation ([`Roles`]), without
//! the instructions.

use serde::{Deserialize, Serialize};

use crate::EntryId;

/// The longest role id, in bytes.
pub const MAX_ROLE_ID: usize = 64;
/// The longest role name, in characters.
pub const MAX_ROLE_NAME: usize = 40;
/// The longest instructions a role may carry, in bytes.
pub const MAX_ROLE_INSTRUCTIONS: usize = 32 * 1024;
/// The most permission modes a role may ask for.
pub const MAX_ROLE_MODES: usize = 8;
/// The stretches a chat keeps; past it the oldest are forgotten.
pub const MAX_ROLE_STRETCHES: usize = 64;

/// Declares a closed set of names once: the enum, its wire names, and `ALL`.
macro_rules! named {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
        #[serde(from = "String", into = "&'static str")]
        pub enum $name {
            $($variant,)+
            /// One a newer client named, or none at all.
            #[default]
            Other,
        }

        impl $name {
            /// Every one a person can pick, in the order shown.
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                    Self::Other => "other",
                }
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                match text {
                    $($text => Self::$variant,)+
                    _ => Self::Other,
                }
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                Self::from(text.as_str())
            }
        }

        impl From<$name> for &'static str {
            fn from(value: $name) -> Self {
                value.name()
            }
        }
    };
}

named! {
    /// The mark on a role's badge.
    RoleIcon {
        Hammer => "hammer",
        Eye => "eye",
        Shield => "shield",
        Map => "map",
        Bug => "bug",
        Pencil => "pencil",
        Search => "search",
        Lightbulb => "lightbulb",
        Chart => "chart",
        Star => "star",
    }
}

named! {
    /// A role's color, which each client draws in its own shade.
    RoleColor {
        Orange => "orange",
        Blue => "blue",
        Teal => "teal",
        Purple => "purple",
        Pink => "pink",
        Slate => "slate",
    }
}

/// A role as every client shows it.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct Role {
    /// Stable across edits: lowercase letters, digits, and hyphens.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: RoleIcon,
    #[serde(default)]
    pub color: RoleColor,
}

impl Role {
    /// Whether its id and name are ones a note may quote as they are.
    pub fn is_valid(&self) -> bool {
        is_role_id(&self.id) && is_role_name(&self.name)
    }
}

/// Whether `id` can name a role, and the file that keeps it.
pub fn is_role_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ROLE_ID
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Whether `name` is one plain line without quotes or markup.
pub fn is_role_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_ROLE_NAME
        && name.chars().all(crate::shows)
        && !name.contains(['"', '<', '>', '\n'])
}

/// A role with what it tells the agent, as the person's client sends it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RoleBrief {
    #[serde(flatten)]
    pub role: Role,
    pub instructions: String,
    /// The model to switch to, by id or name, when the agent offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Permission modes to switch to, by id: the first the agent offers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<String>,
}

impl RoleBrief {
    pub fn is_valid(&self) -> bool {
        self.role.is_valid()
            && !self.instructions.trim().is_empty()
            && self.instructions.len() <= MAX_ROLE_INSTRUCTIONS
            && self.modes.len() <= MAX_ROLE_MODES
            && self
                .modes
                .iter()
                .chain(&self.model)
                .all(|name| !name.is_empty() && name.len() <= crate::thread::MAX_MODEL)
    }
}

/// Part of a conversation held under one role, or none.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RoleStretch {
    /// The last entry before it began; `None` from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<EntryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

/// Which role held the conversation when, oldest first.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Roles {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stretches: Vec<RoleStretch>,
}

impl Roles {
    /// The role the agent acts in now.
    pub fn current(&self) -> Option<&Role> {
        self.stretches.last()?.role.as_ref()
    }

    /// The role `entry` was written under.
    pub fn at(&self, entry: EntryId) -> Option<&Role> {
        let begun = self
            .stretches
            .partition_point(|stretch| stretch.after.is_none_or(|after| after < entry));
        self.stretches.get(begun.checked_sub(1)?)?.role.as_ref()
    }

    /// `role` takes over after entry `after`. One picked and dropped with
    /// nothing said between leaves no trace.
    pub fn switch(&mut self, role: Option<Role>, after: Option<EntryId>) {
        self.stretches.retain(|stretch| stretch.after < after);
        if self.current() != role.as_ref() {
            self.stretches.push(RoleStretch { after, role });
        }
        let excess = self.stretches.len().saturating_sub(MAX_ROLE_STRETCHES);
        self.stretches.drain(..excess);
    }

    /// Checks what a program sent: bounded, in order, and plain names.
    pub fn is_valid(&self) -> bool {
        self.stretches.len() <= MAX_ROLE_STRETCHES
            && self.stretches.is_sorted_by_key(|stretch| stretch.after)
            && self
                .stretches
                .iter()
                .filter_map(|stretch| stretch.role.as_ref())
                .all(Role::is_valid)
    }
}
