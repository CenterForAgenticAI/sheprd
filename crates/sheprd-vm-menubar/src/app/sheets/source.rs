//! Which machine a selection creates, even when an image changes under the sheet.

use sheprd_machine_broker_client::protocol::{
    DEFAULT_LINUX_IMAGE, ImageInfo, MACOS_INSTALL, SANDBOX_IMAGE,
};
use sheprd_vm_menubar::model::{BrokerSnapshot, CloneMode, MenuAction};

/// What a new machine starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Image { name: String, sandbox: bool },
    Sandbox,
    Ubuntu,
    Macos,
}

impl From<&ImageInfo> for Source {
    fn from(image: &ImageInfo) -> Self {
        Self::Image {
            name: image.name.clone(),
            sandbox: image.sandbox,
        }
    }
}

impl Source {
    pub(super) fn desktop(snapshot: &BrokerSnapshot) -> Self {
        snapshot
            .images
            .iter()
            .find(|image| !image.sandbox)
            .map_or(Self::Ubuntu, Self::from)
    }

    pub(super) fn sandbox(&self) -> bool {
        matches!(self, Self::Sandbox | Self::Image { sandbox: true, .. })
    }

    pub(super) fn available(&self, snapshot: &BrokerSnapshot) -> bool {
        match self {
            Self::Image { name, sandbox } => snapshot
                .images
                .iter()
                .any(|image| image.name == *name && image.sandbox == *sandbox),
            _ => true,
        }
    }

    pub(super) fn action(
        &self,
        snapshot: &BrokerSnapshot,
        name: String,
        keep: bool,
        installing: bool,
    ) -> Option<MenuAction> {
        if !snapshot.connected || !self.available(snapshot) {
            return None;
        }
        let image = match self {
            Self::Image {
                name: image,
                sandbox,
            } => {
                let mode = if *sandbox {
                    CloneMode::Sandbox
                } else if keep {
                    CloneMode::Keep
                } else {
                    CloneMode::Temporary
                };
                return Some(MenuAction::CreateVm {
                    image: image.clone(),
                    name,
                    mode,
                });
            }
            _ if installing => return None,
            Self::Ubuntu => DEFAULT_LINUX_IMAGE,
            Self::Macos => MACOS_INSTALL,
            Self::Sandbox => SANDBOX_IMAGE,
        };
        Some(MenuAction::InstallMachine {
            image: image.into(),
            name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_machine_broker_client::protocol::GuestOs;

    #[test]
    fn sandbox_install_and_template_are_distinct_even_with_the_same_name() {
        let snapshot = BrokerSnapshot {
            connected: true,
            images: vec![ImageInfo {
                name: SANDBOX_IMAGE.into(),
                guest_os: GuestOs::Linux,
                sandbox: true,
                disk_bytes: 1,
            }],
            ..BrokerSnapshot::default()
        };
        assert_eq!(
            Source::Sandbox.action(&snapshot, "new".into(), true, false),
            Some(MenuAction::InstallMachine {
                image: SANDBOX_IMAGE.into(),
                name: "new".into()
            })
        );
        assert_eq!(Source::desktop(&snapshot), Source::Ubuntu);
        let template = Source::from(&snapshot.images[0]);
        assert_eq!(
            template.action(&snapshot, "copy".into(), false, true),
            Some(MenuAction::CreateVm {
                image: SANDBOX_IMAGE.into(),
                name: "copy".into(),
                mode: CloneMode::Sandbox
            })
        );
    }
}
