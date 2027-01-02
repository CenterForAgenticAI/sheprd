//! Confirmation sheets for machine, image and agent actions.

use super::Sheet;
use crate::app::shell::AppView;
use gpui::{Context, Window};
use sheprd_vm_menubar::model::{MenuAction, format_bytes};

impl AppView {
    fn confirm(
        &mut self,
        title: String,
        body: String,
        button: &'static str,
        action: MenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sheet = Sheet::Confirm {
            title,
            body,
            button,
            action,
        };
        self.show_sheet(sheet, window, cx);
    }

    pub(crate) fn ask_force_off(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm(
            format!("Force {name} off?"),
            "It stops at once, as if its power were cut. Anything not saved in it is lost, so use this only when it does not shut down."
                .to_owned(),
            "Force power off",
            MenuAction::StopVm { name, force: true },
            window,
            cx,
        );
    }

    pub(crate) fn ask_delete_machine(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let size = self.machine(&name).map_or(0, |machine| machine.disk_bytes);
        self.confirm(
            format!("Delete {name}?"),
            format!(
                "Its disk and everything on it is deleted ({}). This cannot be undone.",
                format_bytes(size)
            ),
            "Delete machine",
            MenuAction::DeleteVm(name),
            window,
            cx,
        );
    }

    pub(crate) fn ask_delete_image(
        &mut self,
        image: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm(
            format!("Delete the image {image}?"),
            "Machines made from it stay as they are. You cannot make new ones from it, and this cannot be undone."
                .to_owned(),
            "Delete image",
            MenuAction::DeleteImage(image),
            window,
            cx,
        );
    }

    pub(crate) fn ask_revoke(
        &mut self,
        id: String,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm(
            format!("Take {name}’s access away?"),
            "It stops at once and loses the machine it is using. To let it back in, connect it again."
                .to_owned(),
            "Revoke access",
            MenuAction::RevokeKey(id),
            window,
            cx,
        );
    }

    pub(crate) fn ask_disconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(
            "Disconnect all agents?".to_owned(),
            "Every agent stops at once and loses its access. Temporary machines they were using are deleted; your other machines keep running. You’ll connect each agent again when you’re ready."
                .to_owned(),
            "Disconnect all agents",
            MenuAction::EmergencyDisconnect,
            window,
            cx,
        );
    }

    pub(crate) fn ask_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(
            "Restart what runs your machines?".to_owned(),
            "Your machines keep running. Every agent using one loses its turn and has to ask for it again."
                .to_owned(),
            "Restart",
            MenuAction::RestartBroker,
            window,
            cx,
        );
    }
}
