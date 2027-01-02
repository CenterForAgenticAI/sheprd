//! One window's review for the exact human lease that interrupted an agent.
mod vision;

use super::{
    sheets::Sheet,
    shell::{AppView, Page},
    theme::Palette,
    widgets::{Weight, button, tip},
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, IntoElement, Subscription, Task, Window, div,
    prelude::*, px,
};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use sheprd_machine_broker_client::protocol::{HandoffNote, LeaseId, Owner};
use sheprd_vm_menubar::{
    model::MenuAction,
    overview::MachineView,
    prefs::{NoteMode, Pref, VisionModel},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use vision::{Failure, Frame, Frames};

#[derive(PartialEq)]
struct Target {
    machine: String,
    lease: LeaseId,
    recipient: Owner,
}

struct Field {
    text: Entity<TextareaState>,
    _changes: Subscription,
}

impl Field {
    fn new(value: String, rows: usize, window: &mut Window, cx: &mut Context<AppView>) -> Self {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(rows)
                .default_value(value)
        });
        let changes = cx.subscribe(&text, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            text,
            _changes: changes,
        }
    }

    fn value(&self, cx: &App) -> String {
        self.text.read(cx).value().trim().to_owned()
    }
}

pub(super) struct Session {
    target: Target,
    mode: NoteMode,
    default_mode: NoteMode,
    model: VisionModel,
    frames: Frames,
    sampled: Option<Instant>,
    task: Option<Task<()>>,
    cancelled: Arc<AtomicBool>,
    summary: Option<Field>,
    personal: Field,
    status: &'static str,
    reviewed: bool,
    allowed: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Session {
    fn note(&self, cx: &App) -> HandoffNote {
        HandoffNote {
            screen_summary: self
                .summary
                .as_ref()
                .map(|s| s.value(cx))
                .unwrap_or_default(),
            user_note: self.personal.value(cx),
        }
    }

    fn reset(&mut self, mode: NoteMode) {
        self.cancelled.store(true, Ordering::Release);
        self.cancelled = Arc::default();
        self.task = None;
        self.mode = mode;
        self.frames = Frames::default();
        self.summary = None;
        self.sampled = None;
        self.reviewed = false;
        self.status = "";
    }
}

impl AppView {
    fn handoff_target(&self, name: &str) -> Option<Target> {
        let snapshot = &self.data.snapshot;
        if !snapshot.connected || !snapshot.human_leases.contains(name) {
            return None;
        }
        let vm = snapshot.machines.iter().find(|vm| vm.name == name)?;
        let agent = vm.parked.as_ref().filter(|agent| agent.handoff_notes)?;
        Some(Target {
            machine: name.to_owned(),
            lease: self.controller.as_ref()?.human_leases().get(name)?,
            recipient: agent.owner.clone(),
        })
    }

    pub(super) fn clear_handoff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.handoff = None;
        if matches!(self.sheet, Some(Sheet::HandBack)) {
            self.close_sheet(window, cx);
        }
    }

    fn prepare_handoff(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if self.handoff.as_ref().is_some_and(|s| s.target == target) {
            return;
        }
        let prefs = self.data.snapshot.prefs;
        self.handoff = Some(Session {
            target,
            mode: prefs.note_mode,
            default_mode: prefs.note_mode,
            model: prefs.vision_model,
            frames: Frames::default(),
            sampled: None,
            task: None,
            cancelled: Arc::default(),
            summary: None,
            personal: Field::new(String::new(), 2, window, cx),
            status: "",
            reviewed: false,
            allowed: prefs.allow_ollama,
        });
        cx.notify();
    }

    pub(super) fn follow_handoff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = self.data.snapshot.prefs;
        if let Some(s) = self.handoff.as_ref()
            && (self.handoff_target(&s.target.machine).as_ref() != Some(&s.target)
                || s.allowed != prefs.allow_ollama
                || s.model != prefs.vision_model
                || prefs.note_mode != s.default_mode)
        {
            self.clear_handoff(window, cx);
            cx.notify();
        }
        if self.sheet.is_some() {
            return;
        }
        let Page::Machine(name) = &self.page else {
            return;
        };
        let Some(target) = self.handoff_target(name) else {
            return;
        };
        if self.pending(name).is_some() {
            return;
        }
        self.prepare_handoff(target, window, cx);
        let Some(s) = &mut self.handoff else {
            return;
        };
        if s.task.is_some()
            || s.reviewed
            || !s.frames.wants_sample(s.mode)
            || s.sampled
                .is_some_and(|last| last.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        let Some(read) = self
            .live
            .as_ref()
            .filter(|live| live.machine() == s.target.machine)
            .and_then(|live| live.snapshot(cx))
        else {
            return;
        };
        s.sampled = Some(Instant::now());
        let frame = cx
            .background_executor()
            .spawn(async move { Frame::read(read()?) });
        s.task = Some(cx.spawn(async move |this, cx| {
            let sample = frame.await;
            let _ = this.update(cx, |view, _| {
                if let Some(session) = &mut view.handoff {
                    if let Some(sample) = sample {
                        session.frames.push(sample);
                    }
                    session.task = None;
                }
            });
        }));
    }

    pub(super) fn note_button(
        &self,
        machine: &MachineView,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = self
            .handoff
            .as_ref()
            .filter(|s| s.target.machine == machine.name)?;
        let label = match s.mode {
            NoteMode::Detailed => "Step notes",
            NoteMode::Summary => "Summary",
            NoteMode::Manual => "Manual",
        };
        Some(
            button(
                "handoff-mode",
                Some("icons/pencil.svg"),
                label,
                Weight::Plain,
                true,
                colors,
            )
            .tooltip(tip(
                "Toggle manual notes. Manual discards automatic notes and snapshots.",
            ))
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                if let Some(s) = &mut view.handoff {
                    let default = view.data.snapshot.prefs.note_mode;
                    let mode = match (s.mode, default) {
                        (NoteMode::Manual, NoteMode::Manual) => NoteMode::Detailed,
                        (NoteMode::Manual, _) => default,
                        _ => NoteMode::Manual,
                    };
                    s.reset(mode);
                    cx.notify();
                }
            }))
            .into_any_element(),
        )
    }

    pub(super) fn review_handoff(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(target) = self.handoff_target(name) else {
            return false;
        };
        self.prepare_handoff(target, window, cx);
        self.show_sheet(Sheet::HandBack, window, cx);
        if let Some(s) = &mut self.handoff {
            if s.reviewed {
                if s.summary.is_some() {
                    s.status = "Check this draft against any changes since your last review.";
                }
            } else if s.mode != NoteMode::Manual && s.allowed {
                self.make_draft(window, cx);
            }
        }
        true
    }

    fn make_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &mut self.handoff else {
            return;
        };
        if s.reviewed || !s.allowed || s.mode == NoteMode::Manual {
            return;
        }
        s.reviewed = true;
        s.task = None;
        let mut frames = std::mem::take(&mut s.frames);
        let Some(read) = self
            .live
            .as_ref()
            .filter(|live| live.machine() == s.target.machine)
            .and_then(|live| live.snapshot(cx))
        else {
            s.status = "No current VM screen. Add a note below.";
            return;
        };
        s.status = "Comparing VM screens with local Ollama…";
        let cancelled = Arc::clone(&s.cancelled);
        let (model, mode) = (s.model, s.mode);
        let result = cx.background_executor().spawn(async move {
            let last = read().and_then(Frame::read).ok_or(Failure::Unclear)?;
            frames.push(last);
            vision::draft(frames, model, mode, &cancelled)
        });
        s.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = result.await;
            let _ = this.update_in(cx, |view, window, cx| {
                let Some(s) = &mut view.handoff else {
                    return;
                };
                s.task = None;
                match result {
                    Ok(value) => {
                        s.summary = Some(Field::new(value, 5, window, cx));
                        s.status = "Check the draft for mistakes or private information.";
                    }
                    Err(Failure::Unverified) => {
                        s.status = "Couldn’t verify Ollama under your account. No screens sent. Run ollama serve as yourself and check that lsof is installed.";
                    }
                    Err(Failure::Unavailable) => {
                        s.status =
                            "Check Ollama and the model in General settings, or write a note.";
                    }
                    Err(_) => {
                        s.status = "No clear change to summarize. Add anything the screen missed.";
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn handoff_title(&self) -> String {
        self.handoff.as_ref().map_or_else(
            || "Hand back".into(),
            |s| format!("Hand back to {}", s.target.recipient.label),
        )
    }

    pub(super) fn reviewed_action(&self, send: bool, cx: &App) -> Option<MenuAction> {
        let s = self.handoff.as_ref()?;
        if self.pending(&s.target.machine).is_some()
            || self.handoff_target(&s.target.machine).as_ref() != Some(&s.target)
        {
            return None;
        }
        let note = if send {
            // A draft arriving under a click must not be sent unread.
            if s.reviewed && s.task.is_some() {
                return None;
            }
            let note = s.note(cx);
            note.validate().ok()?;
            Some(note)
        } else {
            None
        };
        Some(MenuAction::ReturnReviewed {
            name: s.target.machine.clone(),
            lease_id: s.target.lease.clone(),
            note,
        })
    }

    pub(super) fn skip_note(
        &self,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        button(
            "without-note",
            None,
            "Without note",
            Weight::Plain,
            true,
            colors,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
            if let Some(action) = view.reviewed_action(false, cx) {
                if let Some(s) = &mut view.handoff {
                    s.reset(NoteMode::Manual);
                }
                view.close_sheet(window, cx);
                view.act(action, cx);
            }
        }))
    }

    pub(super) fn handoff_fields(
        &self,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(s) = &self.handoff else {
            return vec![];
        };
        let mut items = vec![
            div()
                .text_color(colors.sub)
                .child(format!(
                    "{} · {} is paused",
                    s.target.machine,
                    s.target.recipient.display_name()
                ))
                .into_any_element(),
        ];
        if !s.allowed && s.mode != NoteMode::Manual && self.live.is_some() {
            let permission = "Allow local Ollama to analyze VM screens for this and future drafts? \
                Screens may include private data. Change this in General settings.";
            items.push(
                div()
                    .text_color(colors.sub)
                    .child(permission)
                    .into_any_element(),
            );
            items.push(
                button(
                    "allow-ollama",
                    None,
                    "Allow local Ollama & draft",
                    Weight::Plain,
                    true,
                    colors,
                )
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                    view.act(MenuAction::SetPref(Pref::AllowOllama(true)), cx);
                    if let Some(s) = &mut view.handoff {
                        s.allowed = true;
                    }
                    view.make_draft(window, cx);
                }))
                .into_any_element(),
            );
        }
        if !s.status.is_empty() {
            items.push(
                div()
                    .text_color(colors.sub)
                    .child(s.status)
                    .into_any_element(),
            );
        }
        if s.reviewed && s.task.is_some() {
            items.push(
                button(
                    "cancel-draft",
                    None,
                    "Stop drafting",
                    Weight::Plain,
                    true,
                    colors,
                )
                .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                    if let Some(s) = &mut view.handoff {
                        s.reset(NoteMode::Manual);
                    }
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        if let Some(summary) = &s.summary {
            items.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child("Automatic note")
                    .child(
                        button(
                            "remove-note",
                            Some("icons/trash.svg"),
                            "Remove",
                            Weight::Plain,
                            true,
                            colors,
                        )
                        .on_click(cx.listener(
                            |view, _: &ClickEvent, _, cx| {
                                if let Some(s) = &mut view.handoff {
                                    s.summary = None;
                                    s.status = "";
                                }
                                cx.notify();
                            },
                        )),
                    )
                    .into_any_element(),
            );
            items.push(
                Textarea::new(&summary.text)
                    .aria_label("Automatic note")
                    .h(px(116.))
                    .into_any_element(),
            );
        }
        items.push(div().child("From you").into_any_element());
        items.push(
            Textarea::new(&s.personal.text)
                .aria_label("From you")
                .h(px(68.))
                .into_any_element(),
        );
        let note = s.note(cx);
        let invalid = (!note.screen_summary.is_empty() || !note.user_note.is_empty())
            && note.validate().is_err();
        let hint = if invalid {
            "Use at most 2,048 bytes of plain text without control characters."
        } else {
            "Only approved text goes to the agent and may reach its provider. No snapshots are attached."
        };
        items.push(
            div()
                .text_size(px(12.))
                .text_color(if invalid { colors.danger } else { colors.sub })
                .child(hint)
                .into_any_element(),
        );
        items
    }
}

#[cfg(test)]
mod tests;
