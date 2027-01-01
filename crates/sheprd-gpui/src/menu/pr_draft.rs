//! A command can request a review state change. Only the person can send it.
// i18n: migrated
use crate::{SheprdWindow, control::protocol::Caller, i18n::fl, pr_actions::Target, window::Flash};
use gpui::{prelude::*, *};

pub(crate) struct DraftRequest {
    pub(crate) target: Target,
    pub(crate) account: String,
    pub(crate) draft: bool,
    pub(crate) caller: Caller,
    pub(crate) by_url: bool,
    /// Detect sign-out and token replacement without retaining a credential.
    pub(crate) token: std::sync::Weak<secrecy::SecretString>,
}

impl SheprdWindow {
    fn confirm_pr_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.menu.pr_draft.take() else {
            return;
        };
        let current = self.menu_target_current() && request.current(self);
        self.dismiss_menu(window, cx);
        if !current {
            self.show_flash(Flash::warning(fl!("pr-actions-draft-changed")), cx);
            return;
        }
        self.set_rail_draft(&request.target.url, request.draft, cx);
    }

    pub(super) fn render_pr_draft(&self, cx: &mut Context<Self>) -> Div {
        let Some(request) = &self.menu.pr_draft else {
            return div();
        };
        let action = if request.draft {
            fl!("chat-rail-to-draft")
        } else {
            fl!("chat-rail-to-review")
        };
        let confirm = self.pr_button("pr-draft-confirm", action, true);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(request.target.url.clone()),
            )
            .child(fl!(
                "pr-actions-draft-account",
                account = request.account.as_str()
            ))
            .child(
                self.pr_footer()
                    .flex_wrap()
                    .child(
                        self.pr_button("pr-draft-cancel", fl!("chat-push-cancel"), false)
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_menu(window, cx);
                            })),
                    )
                    .child(self.explicit_confirmation(confirm).on_click(cx.listener(
                        |this, _, window, cx| {
                            cx.stop_propagation();
                            this.confirm_pr_draft(window, cx);
                        },
                    ))),
            )
    }
}
