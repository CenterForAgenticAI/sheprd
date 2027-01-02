//! Two independently scrolling lists. Search includes ready items.
use crate::{
    direction::Logical,
    i18n::fl,
    settings_window::{
        SettingsWindow,
        pages::skills::{Pair, Status},
        ui,
    },
};
use gpui::{prelude::*, *};
use std::collections::BTreeMap;

impl Status {
    fn label(self) -> String {
        match self {
            Self::Setup => fl!("settings-skills-setup"),
            Self::Different => fl!("settings-skills-different"),
            Self::Missing => fl!("settings-skills-missing"),
            Self::Ready => fl!("settings-skills-ready"),
            Self::Unavailable => fl!("settings-skills-unavailable"),
            Self::Blocked => fl!("settings-skills-blocked"),
            Self::RemoteOnly => fl!("settings-skills-remote"),
        }
    }

    fn color(self) -> u32 {
        match self {
            Self::Setup => 0xdf990d,
            Self::Different => 0x9271e9,
            Self::Ready => 0x1ca788,
            Self::Blocked => 0xde655c,
            _ => 0x929baa,
        }
    }
}

fn row() -> Div {
    div().row().items_center().gap(px(7.)).min_w_0()
}
fn column() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
fn list(id: impl Into<SharedString>) -> Stateful<Div> {
    column().id(id.into()).flex_1().overflow_y_scroll()
}

impl SettingsWindow {
    fn skill_note(&self, text: String) -> Div {
        div()
            .text_size(px(12.))
            .text_color(rgb(self.theme.subtext()))
            .child(text)
    }

    fn skill_tab(&self, id: &'static str, label: String, selected: bool) -> Stateful<Div> {
        ui::button(&self.theme, id, label, true)
            .text_size(px(12.))
            .px(px(7.))
            .when(selected, |button| {
                button
                    .bg(rgb(self.theme.active))
                    .font_weight(FontWeight::SEMIBOLD)
            })
    }

    pub(in crate::settings_window) fn skills_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.skills;
        let enabled = page.progress.is_none() && page.review.is_empty();
        let refresh = ui::button(
            &self.theme,
            "skills-library",
            fl!("settings-skills-refresh"),
            enabled,
        )
        .when(enabled, |b| {
            b.on_click(cx.listener(|view, _, _, cx| view.open_skills(cx)))
        });
        row()
            .text_size(px(12.))
            .when_some(page.progress, |bar, (current, total)| {
                bar.child(self.skill_note(fl!(
                    "settings-skills-count",
                    current = current,
                    total = total
                )))
            })
            .child(refresh)
            .when(page.review.is_empty(), |bar| {
                bar.children(
                    [
                        (false, "skills-by-skill", fl!("settings-skills-section")),
                        (true, "skills-by-host", fl!("settings-skills-hosts")),
                    ]
                    .into_iter()
                    .map(|(mode, id, label)| {
                        self.skill_tab(id, label, page.by_host == mode)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.skills.choose(mode, None, cx);
                                cx.notify();
                            }))
                    }),
                )
            })
    }

    pub(in crate::settings_window) fn render_skills(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.skills;
        let Some(search) = &page.search else {
            return div();
        };
        let mut body = column().flex_1().overflow_hidden().text_size(px(13.));
        if !page.review.is_empty() {
            return body.child(self.skill_review(cx));
        }
        if page.applied > 0 {
            body = body.child(
                self.skill_note(fl!("settings-skills-applied", count = page.applied))
                    .px(px(14.))
                    .py(px(6.)),
            );
        }
        if !page.errors.is_empty() {
            body = body.child(
                div()
                    .id("skill-errors")
                    .max_h(px(72.))
                    .overflow_y_scroll()
                    .px(px(14.))
                    .children(page.errors.iter().map(|e| self.skill_note(e.clone()))),
            );
        }
        let query = search.left.read(cx).text().trim().to_lowercase();
        let catalog = column()
            .w(relative(0.29))
            .min_w(px(155.))
            .max_w(px(246.))
            .flex_none()
            .border_r_1()
            .border_color(rgb(self.theme.active))
            .px(px(9.))
            .pt(px(12.))
            .gap(px(8.))
            .child(div().child(search.left.clone()))
            .child(self.skill_catalog(&query, cx));
        let right = if let Some(pair) = &page.detail {
            self.skill_detail(pair, cx)
        } else {
            self.skill_summary(cx)
        };
        body.child(
            div()
                .row()
                .min_h_0()
                .flex_1()
                .child(catalog)
                .child(column().p(px(14.)).flex_1().gap(px(10.)).child(right)),
        )
    }

    fn skill_catalog(&self, query: &str, cx: &mut Context<Self>) -> Div {
        let page = &self.skills;
        let by_host = page.by_host;
        let items: Vec<_> = if by_host {
            page.hosts
                .iter()
                .enumerate()
                .map(|(host, h)| {
                    (
                        h.label.clone(),
                        Pair {
                            host,
                            name: page.skill.clone(),
                        },
                        h.description(),
                    )
                })
                .collect()
        } else {
            page.names
                .iter()
                .map(|name| {
                    let installed = page
                        .hosts
                        .iter()
                        .filter_map(|h| h.inventory())
                        .filter(|inv| inv.skills.contains_key(name))
                        .count();
                    (
                        name.clone(),
                        Pair {
                            host: page.host,
                            name: name.clone(),
                        },
                        fl!(
                            "settings-skills-count",
                            current = installed,
                            total = page.hosts.len()
                        ),
                    )
                })
                .collect()
        };
        let title = if by_host {
            fl!("settings-skills-hosts")
        } else {
            fl!("settings-skills-section")
        };
        let mut catalog = list(format!("skills-catalog-{by_host}-{query}")).gap(px(2.));
        let mut visible = 0;
        for (index, (label, pair, description)) in items.iter().enumerate() {
            if !label.to_lowercase().contains(query)
                && !label.replace('-', " ").to_lowercase().contains(query)
            {
                continue;
            }
            visible += 1;
            let selected = if by_host {
                page.host == pair.host
            } else {
                page.skill == pair.name
            };
            let needs = |host, name: &str| {
                page.relevant(host, name) && page.status(host, name) != Status::Ready
            };
            let issues = if by_host {
                page.names
                    .iter()
                    .filter(|name| needs(pair.host, name))
                    .count()
            } else {
                (0..page.hosts.len())
                    .filter(|&host| needs(host, &pair.name))
                    .count()
            };
            let pair = pair.clone();
            let id = format!("skills-item-{index}");
            let title = div()
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(label.clone());
            let icon = if by_host {
                "icons/computer.svg"
            } else {
                "icons/sparkles.svg"
            };
            let badge = if issues == 0 {
                "✓".to_string()
            } else {
                issues.to_string()
            };
            let color = if issues == 0 {
                Status::Ready
            } else {
                Status::Setup
            };
            catalog = catalog.child(
                row()
                    .id(id.clone())
                    .debug_selector(move || id.clone())
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .flex_none()
                    .rounded(px(7.))
                    .px(px(7.))
                    .py(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(self.theme.surface)))
                    .when(selected, |item| item.bg(rgb(self.theme.active)))
                    .child(
                        svg()
                            .path(icon)
                            .size(px(15.))
                            .flex_none()
                            .text_color(rgb(self.theme.subtext())),
                    )
                    .child(
                        column()
                            .flex_1()
                            .child(title)
                            .child(self.skill_note(description.clone()).truncate()),
                    )
                    .when(page.progress.is_none(), |item| {
                        item.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(self.theme.ink(color.color())))
                                .child(badge),
                        )
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let page = &mut view.skills;
                        page.detail = None;
                        page.host = pair.host;
                        page.skill = pair.name.clone();
                        page.attention = by_host && issues > 0;
                        if let Some(search) = &page.search {
                            search.right.update(cx, |input, cx| input.clear(cx));
                        }
                        cx.notify();
                    })),
            );
        }
        column()
            .flex_1()
            .gap(px(5.))
            .child(self.skill_note(format!("{title} · {visible}")).px(px(6.)))
            .child(catalog)
    }

    fn skill_explanation(&self, pair: &Pair, status: Status) -> String {
        let host = self.skills.hosts.get(pair.host);
        match status {
            Status::Setup => match host.and_then(|h| h.inventory()) {
                Some(inv) if inv.is_mac() => fl!(
                    "settings-skills-setup-missing",
                    tools = inv.missing.join(", ")
                ),
                _ => fl!("settings-skills-setup-os"),
            },
            Status::Different => fl!("settings-skills-compare"),
            Status::Ready => fl!("settings-skills-installed"),
            Status::Missing => fl!("settings-skills-available"),
            Status::Blocked => fl!("settings-skills-protected"),
            Status::RemoteOnly => fl!("settings-skills-keep"),
            Status::Unavailable => fl!("settings-skills-offline"),
        }
    }
    fn skill_summary(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.skills;
        let Some(search) = &page.search else {
            return div();
        };
        let mut content = column().flex_1().gap(px(10.));
        let computer = page.hosts.get(page.host);
        if let Some(err) = page
            .hosts
            .first()
            .and_then(|h| h.scan.as_ref())
            .and_then(|s| s.as_ref().err())
        {
            content = content
                .child(self.skill_note(crate::notifications::safe_text(&err.to_string(), 150)));
        }
        if !page.by_host && page.skill.is_empty() {
            return content.child(self.skill_note(if page.progress.is_some() {
                fl!("settings-skills-checking")
            } else {
                fl!("settings-skills-empty")
            }));
        }
        let (title, subtitle, icon) = if page.by_host {
            let Some(host) = computer else { return content };
            (host.label.clone(), host.description(), "icons/computer.svg")
        } else {
            (
                page.skill.clone(),
                fl!("settings-skills-trigger", name = page.skill.clone()),
                "icons/sparkles.svg",
            )
        };
        let mut groups = BTreeMap::<Status, Vec<Pair>>::new();
        let mut changes = Vec::new();
        for pair in page.pairs() {
            if let Some(change) = page.change(&pair) {
                changes.push(change);
            }
            groups
                .entry(page.status(pair.host, &pair.name))
                .or_default()
                .push(pair);
        }
        let total: usize = groups.values().map(Vec::len).sum();
        let issues = total - groups.get(&Status::Ready).map_or(0, Vec::len);
        let heading = row()
            .child(ui::squircle(icon, self.theme.primary(), 31.))
            .child(
                column()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(self.skill_note(subtitle).truncate()),
            )
            .when(!changes.is_empty() && page.progress.is_none(), |r| {
                r.child(
                    ui::primary_button(
                        &self.theme,
                        "skills-sync",
                        fl!("settings-skills-sync", count = changes.len()),
                        true,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.skills.review = changes.clone();
                        cx.notify();
                    })),
                )
            });
        content = content.child(heading);
        if page.by_host
            && let Some(Err(err)) = computer.and_then(|h| h.scan.as_ref())
        {
            return content
                .child(self.skill_note(fl!("settings-skills-offline")))
                .child(self.skill_note(crate::notifications::safe_text(&err.to_string(), 180)));
        }
        let mut bar = div()
            .row()
            .w_full()
            .flex_none()
            .rounded(px(3.))
            .overflow_hidden()
            .h(px(5.));
        let mut legend = div().row().flex_wrap().gap(px(9.));
        for (&status, items) in &groups {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative(items.len() as f32 / total as f32))
                    .bg(rgb(status.color())),
            );
            legend = legend.child(
                row()
                    .child(div().size(px(7.)).rounded_full().bg(rgb(status.color())))
                    .child(self.skill_note(format!("{} {}", items.len(), status.label()))),
            );
        }
        let filter = row()
            .flex_wrap()
            .child(div().flex_1().min_w(px(84.)).child(search.right.clone()))
            .children(
                [
                    (
                        true,
                        "skills-attention",
                        fl!("settings-skills-attention"),
                        issues,
                    ),
                    (false, "skills-all", fl!("settings-skills-all"), total),
                ]
                .into_iter()
                .map(|(attention, id, label, n)| {
                    self.skill_tab(id, format!("{label} · {n}"), page.attention == attention)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.skills.attention = attention;
                            if let Some(search) = &view.skills.search {
                                search.right.update(cx, |input, cx| input.clear(cx));
                            }
                            cx.notify();
                        }))
                }),
            );
        let query = search.right.read(cx).text().trim().to_lowercase();
        let mut results = list(format!(
            "skills-results-{}-{}-{}-{}-{query}",
            page.by_host, page.skill, page.host, page.attention
        ));
        let mut shown = 0;
        for (status, items) in groups {
            if page.attention && query.is_empty() && status == Status::Ready {
                continue;
            }
            let mut rows = Vec::new();
            for pair in items {
                let Some(host) = page.hosts.get(pair.host) else {
                    continue;
                };
                let name = if page.by_host {
                    pair.name.clone()
                } else {
                    host.label.clone()
                };
                if !name.to_lowercase().contains(&query)
                    && !name.replace('-', " ").to_lowercase().contains(&query)
                {
                    continue;
                }
                let action = match status {
                    Status::Missing => fl!("settings-skills-install"),
                    Status::Different => fl!("settings-skills-review"),
                    _ => fl!("settings-skills-details"),
                };
                let id = format!("skills-pair-{shown}");
                let explanation = self.skill_explanation(&pair, status);
                let icon = if page.by_host {
                    "icons/sparkles.svg"
                } else {
                    "icons/computer.svg"
                };
                rows.push(
                    row()
                        .flex_none()
                        .py(px(10.))
                        .border_b_1()
                        .border_color(rgb(self.theme.active))
                        .child(
                            svg()
                                .path(icon)
                                .size(px(16.))
                                .text_color(rgb(self.theme.subtext())),
                        )
                        .child(
                            column()
                                .flex_1()
                                .child(div().font_weight(FontWeight::MEDIUM).child(name))
                                .child(self.skill_note(explanation)),
                        )
                        .child(
                            ui::button(&self.theme, id, action, true).on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.skills.detail = Some(pair.clone());
                                    cx.notify();
                                },
                            )),
                        ),
                );
                shown += 1;
            }
            if rows.is_empty() {
                continue;
            }
            results = results
                .child(
                    self.skill_note(format!("{} · {}", status.label(), rows.len()))
                        .flex_none()
                        .pt(px(10.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .children(rows);
        }
        if shown == 0 {
            let empty = if page.progress.is_some() {
                fl!("settings-skills-checking")
            } else if !query.is_empty() {
                fl!("settings-skills-no-results")
            } else if total == 0 {
                fl!("settings-skills-empty")
            } else {
                fl!("settings-skills-ok")
            };
            results = results.child(self.skill_note(empty));
        }
        content
            .child(bar)
            .child(legend)
            .child(filter)
            .child(results)
    }

    fn skill_detail(&self, pair: &Pair, cx: &mut Context<Self>) -> Div {
        let page = &self.skills;
        let Some(host) = page.hosts.get(pair.host) else {
            return div();
        };
        let status = page.status(pair.host, &pair.name);
        let by_host = !page.by_host;
        let change = page.change(pair);
        let cross = pair.clone();
        let jump = if by_host {
            fl!("settings-skills-view-host")
        } else {
            fl!("settings-skills-view-skill")
        };
        let mut detail = list("skill-detail")
            .gap(px(10.))
            .child(
                row()
                    .flex_wrap()
                    .child(
                        ui::button(
                            &self.theme,
                            "skills-close",
                            fl!("settings-skills-close"),
                            true,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.skills.detail = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::button(&self.theme, "skills-cross", jump, true).on_click(cx.listener(
                            move |view, _, _, cx| {
                                view.skills.choose(by_host, Some(&cross), cx);
                                cx.notify();
                            },
                        )),
                    )
                    .when_some(change.filter(|_| page.progress.is_none()), |r, change| {
                        r.child(
                            ui::primary_button(
                                &self.theme,
                                "skills-preview",
                                fl!("settings-skills-review"),
                                true,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.skills.review = vec![change.clone()];
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} · {}", pair.name, host.label)),
            )
            .child(self.skill_note(host.target.clone().unwrap_or_else(|| host.description())))
            .child(status.label())
            .child(self.skill_note(self.skill_explanation(pair, status)));
        if let Some(Err(err)) = &host.scan {
            detail = detail
                .child(self.skill_note(crate::notifications::safe_text(&err.to_string(), 220)));
        }
        for (label, h) in [
            (fl!("settings-skills-local"), page.hosts.first()),
            (fl!("settings-skills-destination"), Some(host)),
        ] {
            if let Some(digest) = h
                .and_then(|h| h.inventory())
                .and_then(|inv| inv.skills.get(&pair.name))
                .and_then(|s| s.digest.as_ref())
            {
                detail = detail.child(self.skill_note(format!(
                    "{label} · {}",
                    digest.chars().take(12).collect::<String>()
                )));
            }
        }
        if let Some(source) = page
            .hosts
            .first()
            .and_then(|h| h.inventory())
            .and_then(|inv| inv.skills.get(&pair.name))
        {
            detail = detail.child(fl!("settings-skills-files")).children(
                source
                    .paths
                    .iter()
                    .map(|p| self.skill_note(p.clone()).flex_none()),
            );
        }
        column().flex_1().child(detail)
    }

    fn skill_review(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.skills;
        let count = page.review.iter().filter(|c| c.selected).count();
        let entries = page.review.iter().enumerate().map(|(index, change)| {
            let label = if change.before.is_some() {
                fl!("settings-skills-update")
            } else {
                fl!("settings-skills-install")
            };
            let id = format!("skills-select-{index}");
            let title = format!("{label} · {} → {}", change.name, change.target);
            let files = page
                .hosts
                .first()
                .and_then(|h| h.inventory())
                .and_then(|inv| inv.skills.get(&change.name))
                .map(|s| s.paths.join(", "))
                .unwrap_or_default();
            row()
                .id(id.clone())
                .debug_selector(move || id.clone())
                .role(Role::CheckBox)
                .aria_toggled(change.selected.into())
                .aria_label(title.clone())
                .flex_none()
                .cursor_pointer()
                .py(px(10.))
                .border_b_1()
                .border_color(rgb(self.theme.active))
                .child(
                    div()
                        .size(px(17.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(self.theme.muted))
                        .flex()
                        .justify_center()
                        .items_center()
                        .when(change.selected, |d| d.child("✓")),
                )
                .child(column().flex_1().child(title).child(self.skill_note(files)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(item) = view.skills.review.get_mut(index) {
                        item.selected = !item.selected;
                        cx.notify();
                    }
                }))
        });
        column()
            .flex_1()
            .gap(px(12.))
            .p(px(18.))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("settings-skills-confirm")),
            )
            .child(self.skill_note(fl!("settings-skills-confirm-note")))
            .child(list("skill-review").children(entries))
            .child(
                row()
                    .justify_end()
                    .child(
                        ui::button(
                            &self.theme,
                            "skills-cancel",
                            fl!("settings-skills-cancel"),
                            true,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.skills.review.clear();
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::primary_button(
                            &self.theme,
                            "skills-apply",
                            fl!("settings-skills-apply", count = count),
                            count > 0,
                        )
                        .when(count > 0, |b| {
                            b.on_click(cx.listener(|view, _, _, cx| view.apply_skills(cx)))
                        }),
                    ),
            )
    }
}
