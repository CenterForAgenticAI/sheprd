//! Edit next-boot CPU and memory without changing the display or disturbing an agent.

use super::{AppView, Field, Palette, Sheet, words};
use gpui::{AnyElement, Context, IntoElement, Task, Window, div, prelude::*, px};
use sheprd_machine_host::{Limits, Patch, metadata::GuestOs};

pub(crate) struct Editor {
    pub(super) machine: String,
    fields: Option<Fields>,
    error: Option<String>,
    task: Option<Task<()>>,
}

struct Fields {
    cpus: Field,
    memory: Field,
    original: (u16, u16),
    limits: Limits,
}

impl Fields {
    fn patch(&self, cx: &Context<AppView>) -> Option<Patch> {
        let number = |field: &Field| field.input.read(cx).value().trim().parse::<u16>().ok();
        let cpus = number(&self.cpus).filter(|value| self.limits.cpus.contains(value))?;
        let memory = number(&self.memory).filter(|value| self.limits.memory_gib.contains(value))?;
        Some(Patch {
            cpus: (cpus != self.original.0).then_some(cpus),
            memory_gib: (memory != self.original.1).then_some(memory),
            display: None,
        })
    }
}

impl Editor {
    pub(super) fn ready(&self, cx: &Context<AppView>) -> bool {
        self.task.is_none()
            && self.fields.as_ref().is_none_or(|fields| {
                fields
                    .patch(cx)
                    .is_some_and(|patch| patch != Patch::default())
            })
    }

    pub(super) fn label(&self) -> &'static str {
        match (self.fields.is_some(), self.task.is_some()) {
            (false, true) => "Reading…",
            (false, false) => "Try again",
            (true, true) => "Saving…",
            (true, false) => "Save",
        }
    }
}

impl AppView {
    pub(crate) fn ask_resources(
        &mut self,
        machine: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_sheet(
            Sheet::Resources(Editor {
                machine,
                fields: None,
                error: None,
                task: None,
            }),
            window,
            cx,
        );
        self.submit_resources(window, cx);
    }

    pub(super) fn submit_resources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Sheet::Resources(editor)) = &mut self.sheet else {
            return;
        };
        if !editor.ready(cx) {
            return;
        }
        let Some(controller) = &self.controller else {
            editor.error = Some("The broker is offline.".into());
            cx.notify();
            return;
        };
        let patch = editor
            .fields
            .as_ref()
            .and_then(|fields| fields.patch(cx))
            .unwrap_or_default();
        let work = controller.sandbox_resources(editor.machine.clone(), patch);
        editor.error = None;
        let result = cx.background_executor().spawn(async move {
            let values = work()?;
            let mut limits = Limits::host_for_guest(GuestOs::Linux);
            // Firecracker clamps larger values to 32 vCPUs at boot.
            if cfg!(target_os = "linux") {
                limits.cpus = *limits.cpus.start()..=(*limits.cpus.end()).min(32);
            }
            Ok::<_, sheprd_machine_broker_client::Error>((values, limits))
        });
        // Closing or replacing the sheet drops this task, so a delayed
        // result can never fill the next machine's fields.
        editor.task = Some(cx.spawn_in(window, async move |view, cx| {
            let result = result.await;
            let _ = view.update_in(cx, |view, window, cx| {
                let Some(Sheet::Resources(editor)) = &mut view.sheet else {
                    return;
                };
                editor.task = None;
                match result {
                    Ok(((cpus, memory), _)) if patch != Patch::default() => {
                        view.close_sheet(window, cx);
                        view.say(
                            format!("Saved {cpus} CPUs and {memory} GiB for the next boot"),
                            false,
                            cx,
                        );
                    }
                    Ok((original, limits)) => {
                        let cpus = Self::field_with(original.0.to_string(), window, cx);
                        cpus.input.update(cx, |input, cx| {
                            input.focus(window, cx);
                            input.select_all(window, cx);
                        });
                        editor.fields = Some(Fields {
                            cpus,
                            memory: Self::field_with(original.1.to_string(), window, cx),
                            original,
                            limits,
                        });
                    }
                    Err(error) => editor.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn resource_form(
        &self,
        editor: &Editor,
        colors: &Palette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut form = Vec::new();
        if let Some(fields) = &editor.fields {
            let limits = &fields.limits;
            form.push(words(format!(
                "Choose {}–{} CPUs and {}–{} GiB of memory. Changes apply the next time the sandbox boots.",
                limits.cpus.start(), limits.cpus.end(), limits.memory_gib.start(), limits.memory_gib.end()
            ), colors).into_any_element());
            if editor.task.is_none() {
                form.push(self.name_field("CPUs", &fields.cpus, None, colors, cx));
                form.push(self.name_field("GiB RAM", &fields.memory, None, colors, cx));
                if fields.patch(cx).is_none() {
                    form.push(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.danger)
                            .child("Enter whole numbers within the ranges above.")
                            .into_any_element(),
                    );
                }
            }
        }
        if let Some(error) = &editor.error {
            form.push(
                div()
                    .text_color(colors.danger)
                    .child(error.clone())
                    .into_any_element(),
            );
        }
        form
    }
}
