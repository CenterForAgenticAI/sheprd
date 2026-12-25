//! The page of one installed server: its settings, actions and tools.
use super::{Place, Task, same_tools, server_target_summary};
use crate::{
    i18n::fl,
    settings_window::{SettingsWindow, providers::action_row, ui},
};
use gpui::{prelude::*, *};
use sheprd_mcp::gateway::{Auth, Record, ToolDetail, by_access};

impl SettingsWindow {
    /// The server whose page shows instead of the list.
    pub(in crate::settings_window) fn gateway_open_server(&self) -> Option<&Record> {
        let id = self.gateway.open?;
        self.gateway.settings.active().find(|r| r.id == id)
    }

    /// Opens a server's page, and asks the server for its tools if they are
    /// not known yet.
    pub(super) fn open_gateway_server(&mut self, record: Record, cx: &mut Context<Self>) {
        let state = &mut self.gateway;
        state.open = Some(record.id);
        state.confirm = None;
        self.body_scroll.set_offset(Point::default());
        let state = &self.gateway;
        let server = &record.server;
        let ready = state.settings.trusted(&record)
            && server.enabled
            && (!server.requires_secret() || state.signed.contains(&server.name));
        if ready && state.known_tools(&record).is_none() {
            self.gateway_task(Task::Probe(record), cx);
        }
        cx.notify();
    }

    /// Returns to the list. False if no server's page was open.
    pub(in crate::settings_window) fn close_gateway_server(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        let open = self.gateway_open_server().is_some();
        self.gateway.open = None;
        if open {
            self.gateway.confirm = None;
            self.body_scroll.set_offset(Point::default());
            cx.notify();
        }
        open
    }

    fn gateway_server_actions(&self, r: &Record, cx: &mut Context<Self>) -> Div {
        let state = &self.gateway;
        let server = &r.server;
        let id = r.id;
        let trusted = state.settings.trusted(r);
        let signed = state.signed.contains(&server.name);
        let mut buttons = vec![];
        if trusted {
            if server.enabled {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-probe-{id}"),
                    fl!("settings-mcp-probe"),
                    cx,
                    move |v, c| v.gateway_task(Task::Probe(item.clone()), c),
                ));
            }
            if server.auth == Auth::Oauth {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-in-{id}"),
                    if r.shared && r.home != state.settings.member {
                        fl!("settings-mcp-move")
                    } else if signed {
                        fl!("settings-mcp-in-again")
                    } else {
                        fl!("settings-mcp-in")
                    },
                    cx,
                    move |v, c| v.gateway_task(Task::Login(item.clone()), c),
                ));
            }
            if signed {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-out-{id}"),
                    fl!("settings-mcp-out"),
                    cx,
                    move |v, c| v.gateway_task(Task::Forget(item.clone()), c),
                ));
            }
            if state.settings.sync && !state.settings.member.is_empty() && !r.shared {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-share-{id}"),
                    fl!("settings-mcp-share"),
                    cx,
                    move |v, c| {
                        let mut new = item.clone();
                        new.shared = true;
                        v.gateway_task(Task::Put(Some(item.clone()), Box::new(new)), c)
                    },
                ));
            }
        }
        let item = r.clone();
        buttons.push(self.gateway_button(
            format!("mcp-remove-{id}"),
            if state.confirm.as_ref() == Some(r) {
                fl!("settings-mcp-confirm")
            } else {
                fl!("settings-mcp-remove")
            },
            cx,
            move |v, c| v.gateway_request_remove(item.clone(), c),
        ));
        action_row(buttons)
    }

    pub(super) fn render_gateway_page(&self, r: &Record, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        let server = &r.server;
        let id = r.id;
        let editing = state.form.open && state.editing.as_ref().is_some_and(|e| e.id == id);
        let (status, color) = self.gateway_state(r);
        let fact = |key: &str, label: String, value: String| {
            ui::row(theme, format!("mcp-fact-{key}"), label).description(value)
        };
        let mut facts = vec![
            ui::row(theme, "mcp-fact-state", server.name.clone())
                .dot(color)
                .description(status)
                .control(self.gateway_server_controls(r, cx)),
        ];
        facts.push(if server.url.is_some() {
            fact(
                "url",
                fl!("settings-mcp-url"),
                server_target_summary(server),
            )
        } else {
            fact(
                "command",
                fl!("settings-mcp-command"),
                super::form::join_command(
                    &server
                        .command
                        .iter()
                        .chain(&server.args)
                        .cloned()
                        .collect::<Vec<_>>(),
                ),
            )
        });
        if server.url.is_some() {
            let auth = match server.auth {
                Auth::Oauth => "OAuth".to_owned(), // i18n: data
                Auth::Bearer => fl!("settings-mcp-bearer"),
                Auth::Header => fl!("settings-mcp-header-auth"),
                Auth::None => fl!("settings-mcp-no-auth"),
            };
            facts.push(fact("auth", fl!("settings-mcp-auth"), auth));
        }
        if !server.agents.is_empty() {
            let agents: Vec<&str> = server.agents.iter().map(String::as_str).collect();
            facts.push(fact(
                "agents",
                fl!("settings-mcp-agents"),
                agents.join(", "),
            ));
        }
        div()
            .debug_selector(move || format!("mcp-page-{id}"))
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(12.))
            .child(ui::rows_card(theme, facts))
            .children(self.gateway_feedback(Place::Row(id), cx))
            .child(if editing {
                ui::card(theme)
                    .py(px(12.))
                    .child(self.render_gateway_form(cx))
            } else {
                self.gateway_server_actions(r, cx)
            })
            .children(self.render_gateway_tools(r))
    }

    fn render_gateway_tools(&self, r: &Record) -> Vec<AnyElement> {
        let theme = &self.theme;
        let note = |text: String| {
            div()
                .px(px(4.))
                .text_size(px(11.))
                .text_color(rgb(theme.subtext()))
                .child(text)
                .into_any_element()
        };
        let Some(tools) = self.gateway.known_tools(r) else {
            return vec![note(fl!("settings-mcp-tools-unknown"))];
        };
        if tools.is_empty() {
            return vec![note(fl!("settings-mcp-tools-none"))];
        }
        let mut groups = match by_access(tools) {
            Some((read, write)) => vec![
                (
                    "read",
                    fl!("settings-mcp-read-tools", count = read.len()),
                    read,
                ),
                (
                    "write",
                    fl!("settings-mcp-write-tools", count = write.len()),
                    write,
                ),
            ],
            None => vec![(
                "all",
                fl!("settings-mcp-tool-count", count = tools.len()),
                tools.iter().collect(),
            )],
        };
        groups.retain(|(_, _, tools)| !tools.is_empty());
        let mut page: Vec<AnyElement> = groups
            .into_iter()
            .map(|(key, title, tools)| {
                div()
                    .debug_selector(move || format!("mcp-tools-{key}"))
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(ui::section(theme, &title, None))
                    .child(ui::rows_card(
                        theme,
                        tools
                            .into_iter()
                            .map(|tool| self.gateway_tool(tool))
                            .collect(),
                    ))
                    .into_any_element()
            })
            .collect();
        page.push(note(fl!("settings-mcp-tools-note")));
        if !r.server.tools.is_empty() {
            page.push(note(fl!("settings-mcp-tools-limited")));
        }
        page
    }

    fn gateway_tool(&self, tool: &ToolDetail) -> ui::Row {
        // The name comes first: it is what the allowed tools field takes.
        let title = match &tool.title {
            Some(title) if *title != tool.name => format!("{} · {title}", tool.name),
            _ => tool.name.clone(),
        };
        let description = if tool.description.is_empty() {
            fl!("settings-mcp-tool-undescribed")
        } else {
            tool.description.clone()
        };
        ui::row(&self.theme, format!("mcp-tool-{}", tool.name), title).description(description)
    }
}

impl super::Page {
    /// What the server last listed, while its target and filter are the same.
    pub(in crate::settings_window) fn known_tools(&self, r: &Record) -> Option<&[ToolDetail]> {
        self.tools
            .get(&r.id)
            .filter(|(server, _)| same_tools(server, &r.server))
            .map(|(_, tools)| tools.as_slice())
    }

    /// `10 read tools, 20 write tools`, or one number if the server does not
    /// say which are which.
    pub(in crate::settings_window) fn tool_summary(&self, r: &Record) -> Option<String> {
        let Some(tools) = self.known_tools(r) else {
            let count = *self.connections.local.get(&r.server.name)?;
            return Some(fl!("settings-mcp-tool-count", count = count));
        };
        let Some((read, write)) = by_access(tools) else {
            return Some(fl!("settings-mcp-tool-count", count = tools.len()));
        };
        let mut parts = vec![];
        if !read.is_empty() {
            parts.push(fl!("settings-mcp-read-tools", count = read.len()));
        }
        if !write.is_empty() {
            parts.push(fl!("settings-mcp-write-tools", count = write.len()));
        }
        Some(parts.join(", "))
    }
}
