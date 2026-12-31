//! Sending a started chat back to work when no passing check covers its code,
//! with what is missing written out, so nobody has to open it and type that.
// i18n: migrated

use super::{Weight, button};
use crate::{
    SheprdWindow,
    chat::{
        Target,
        team::{Member, Standing},
    },
    i18n::{Localize, fl},
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{
    Command,
    proof::{Check, Outcome, Proof, Verdict},
};

impl SheprdWindow {
    /// The button on a chat that is not ready, or what became of its press.
    pub(super) fn chat_send_back_button(
        &self,
        member: &Member<'_>,
        place: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !member.live || member.standing != Standing::NotReady {
            return None;
        }
        let pane = &member.chat.target.pane_id;
        let id = format!("chat-team-send-back-{place}-{pane}");
        let sending = member.chat.session.sending_prompt();
        let label = if sending {
            fl!("chat-board-sending-back")
        } else {
            fl!("chat-board-send-back")
        };
        let target = member.chat.target.clone();
        Some(
            button(
                &self.theme,
                self.chat_small_text(),
                id,
                label,
                Weight::Plain,
            )
            .when(sending, |button| button.opacity(0.6).cursor_default())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.send_chat_back(&target, cx);
            })),
        )
    }

    /// Asks the chat at `target` for what its checks lack, unless it moved on
    /// or was already asked since its button was drawn.
    fn send_chat_back(&mut self, target: &Target, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.at(target) else {
            return;
        };
        if chat.session.sending_prompt() {
            return;
        }
        let member = self.chat_member(chat, cx);
        let asked = (member.live && member.standing == Standing::NotReady)
            .then(|| missing(&member.proof))
            .flatten();
        let Some(text) = asked else {
            cx.notify();
            return;
        };
        let origin = Some(target.origin(cx));
        let Some(chat) = self.chats.pane_mut(&target.pane_id) else {
            return;
        };
        let sent = crate::day_journal::send_chat(
            chat,
            Command::Prompt {
                attachments: Vec::new(),
                origin,
                text: text.clone(),
            },
        );
        match sent {
            Ok(_) => {
                chat.history.push(&text, chat.session.transcript());
                chat.autopilot.person_sent();
                crate::chat::autopilot::forget(&chat.chat_target);
            }
            Err(error) => self.show_flash(Flash::warning(error.localize()), cx),
        }
        cx.notify();
    }
}

/// What to tell an agent whose checks leave its code unproven, or `None` when
/// they prove it.
fn missing(proof: &Proof) -> Option<String> {
    let named = |wanted: &[Outcome]| {
        let names: Vec<&str> = proof
            .checks
            .iter()
            .rev()
            .filter(|(_, outcome)| wanted.contains(outcome))
            .map(|(check, _)| name(*check))
            .collect();
        names.join(", ")
    };
    let problem = match proof.verdict() {
        Verdict::NoEdits | Verdict::Proven => return None,
        Verdict::Failed => {
            let failed = named(&[Outcome::Failed]);
            // i18n: data
            format!("Your last run of these failed: {failed}.")
        }
        Verdict::Stale => {
            // i18n: data
            "Your checks ran before your last code change, so nothing shows that the code as it stands works.".to_owned()
        }
        Verdict::Unproven if proof.checks.is_empty() => {
            // i18n: data
            "You changed code and ran no check since.".to_owned()
        }
        Verdict::Unproven => {
            let unclear = named(&[Outcome::Unknown, Outcome::Running]);
            // i18n: data
            format!("These ran without showing how they ended: {unclear}.")
        }
    };
    // i18n: data
    let ask = "Run the checks that cover your change now, even if your task said to skip them, each as a command of its own whose exit status shows. Fix what fails and run them again until they pass. If one cannot run here, say which and why.";
    Some(format!("{problem} {ask}"))
}

fn name(check: Check) -> &'static str {
    match check {
        Check::Build => "build",              // i18n: data
        Check::Checks => "repository checks", // i18n: data
        Check::Lint => "lint",                // i18n: data
        Check::Tests => "tests",              // i18n: data
    }
}
