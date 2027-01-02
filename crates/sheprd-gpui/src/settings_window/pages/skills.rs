//! Settings > Agents & chat > Skills. The local catalog is the source.
//! Scanning is read-only. A reviewed change pins both digests and the SSH target.
use crate::{
    config::{FontConfig, Theme},
    i18n::fl,
    search_input::SearchInput,
    settings_window::SettingsWindow,
};
use gpui::{App, AppContext, Context, Entity, Subscription};
use sheprd_client::ConnectTarget;
use std::collections::BTreeSet;
use sync::{Change, Inventory};

mod render;
mod sync;

#[derive(Default)]
pub(in crate::settings_window) struct Page {
    hosts: Vec<Computer>,
    names: BTreeSet<String>,
    by_host: bool,
    attention: bool,
    skill: String,
    host: usize,
    search: Option<Filters>,
    progress: Option<(usize, usize)>,
    review: Vec<Change>,
    detail: Option<Pair>,
    errors: Vec<String>,
    applied: usize,
}

struct Filters {
    left: Entity<SearchInput>,
    right: Entity<SearchInput>,
    _watch: [Subscription; 2],
}

struct Computer {
    label: String,
    target: Option<String>,
    scan: Option<Result<Inventory, sync::Error>>,
}

impl Inventory {
    fn is_mac(&self) -> bool {
        self.system == "Darwin" // i18n: data
    }
}

impl Computer {
    fn inventory(&self) -> Option<&Inventory> {
        self.scan.as_ref()?.as_ref().ok()
    }

    fn description(&self) -> String {
        match &self.scan {
            None => fl!("settings-skills-checking"),
            Some(Err(_)) => fl!("settings-skills-unavailable"),
            Some(Ok(inv)) => {
                let os = if inv.is_mac() { "macOS" } else { &inv.system };
                format!("{os} · {}", inv.arch)
            }
        }
    }
}

#[derive(Clone)]
struct Pair {
    host: usize,
    name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Setup,
    Different,
    Missing,
    Blocked,
    RemoteOnly,
    Unavailable,
    Ready,
}

fn placeholder(hosts: bool) -> String {
    if hosts {
        fl!("settings-skills-find-host")
    } else {
        fl!("settings-skills-find-skill")
    }
}

impl Page {
    fn status(&self, host: usize, name: &str) -> Status {
        let Some(destination) = self.hosts.get(host).and_then(Computer::inventory) else {
            return Status::Unavailable;
        };
        let Some(origin) = self.hosts.first().and_then(Computer::inventory) else {
            return Status::Unavailable;
        };
        let here = origin.skills.get(name);
        let there = destination.skills.get(name);
        if here.is_some_and(|s| s.digest.is_none()) || there.is_some_and(|s| s.digest.is_none()) {
            return Status::Blocked;
        }
        let Some(source) = here else {
            return Status::RemoteOnly;
        };
        let Some(copy) = there else {
            return Status::Missing;
        };
        if copy.digest != source.digest {
            return Status::Different;
        }
        if name == "bloodshot-short" && (!destination.is_mac() || !destination.missing.is_empty()) {
            return Status::Setup;
        }
        Status::Ready
    }

    fn change(&self, pair: &Pair) -> Option<Change> {
        let target = self.hosts.get(pair.host)?.target.clone()?;
        let status = self.status(pair.host, &pair.name);
        if !matches!(status, Status::Missing | Status::Different) {
            return None;
        }
        Some(Change {
            target,
            name: pair.name.clone(),
            digest: self
                .hosts
                .first()?
                .inventory()?
                .skills
                .get(&pair.name)?
                .digest
                .clone()?,
            before: self
                .hosts
                .get(pair.host)?
                .inventory()?
                .skills
                .get(&pair.name)
                .and_then(|s| s.digest.clone()),
            selected: status == Status::Missing,
        })
    }

    fn pairs(&self) -> Vec<Pair> {
        if self.by_host {
            return self
                .names
                .iter()
                .filter(|name| self.relevant(self.host, name))
                .map(|name| Pair {
                    host: self.host,
                    name: name.clone(),
                })
                .collect();
        }
        if self.skill.is_empty() {
            return Vec::new();
        }
        (0..self.hosts.len())
            .filter(|&host| self.relevant(host, &self.skill))
            .map(|host| Pair {
                host,
                name: self.skill.clone(),
            })
            .collect()
    }

    // A skill found only on another host is informational, never a proposed deletion.
    fn relevant(&self, host: usize, name: &str) -> bool {
        [0, host].into_iter().any(|index| {
            self.hosts
                .get(index)
                .and_then(Computer::inventory)
                .is_some_and(|inv| inv.skills.contains_key(name))
        })
    }

    fn choose(&mut self, by_host: bool, pair: Option<&Pair>, cx: &mut App) {
        self.by_host = by_host;
        if let Some(pair) = pair {
            self.skill = pair.name.clone();
            self.host = pair.host;
        }
        self.detail = None;
        self.attention = by_host && pair.is_none();
        if let Some(inputs) = &self.search {
            for (input, hosts) in [(&inputs.left, by_host), (&inputs.right, !by_host)] {
                input.update(cx, |field, cx| {
                    field.clear(cx);
                    field.set_placeholder_with(move || placeholder(hosts), cx);
                });
            }
        }
    }

    pub(in crate::settings_window) fn refresh_appearance(
        &self,
        font: &FontConfig,
        theme: &Theme,
        cx: &mut App,
    ) {
        if let Some(inputs) = &self.search {
            for input in [&inputs.left, &inputs.right] {
                input.update(cx, |field, cx| {
                    field.set_appearance(font.clone(), theme.clone(), cx);
                });
            }
        }
    }
}

impl SettingsWindow {
    fn skill_hosts(&self, cx: &App) -> Vec<Computer> {
        let mut hosts = vec![Computer {
            label: fl!("settings-skills-here"),
            target: None,
            scan: None,
        }];
        let Some(source) = self.source.upgrade() else {
            return hosts;
        };
        let mut seen = BTreeSet::new();
        for endpoint in &source.read(cx).endpoints {
            let ConnectTarget::Ssh { target, .. } = &endpoint.connection.target else {
                continue;
            };
            if !endpoint.enabled || !seen.insert(target) {
                continue;
            }
            hosts.push(Computer {
                label: endpoint.label.clone(),
                target: Some(target.clone()),
                scan: None,
            });
        }
        hosts
    }

    pub(in crate::settings_window) fn open_skills(&mut self, cx: &mut Context<Self>) {
        if self.skills.progress.is_some() {
            return;
        }
        let mut search = |hosts| {
            let font = self.ui_font().clone();
            let theme = self.theme.clone();
            cx.new(|cx| {
                let mut field = SearchInput::new(cx);
                field.set_appearance(font, theme, cx);
                field.set_placeholder_with(move || placeholder(hosts), cx);
                field
            })
        };
        let left = search(self.skills.by_host);
        let right = search(!self.skills.by_host);
        let watch = [
            cx.observe(&left, |_, _, cx| cx.notify()),
            cx.observe(&right, |_, _, cx| cx.notify()),
        ];
        self.skills.search = Some(Filters {
            left,
            right,
            _watch: watch,
        });
        self.skills.errors.clear();
        self.skills.applied = 0;
        self.refresh_skills(cx);
    }

    fn refresh_skills(&mut self, cx: &mut Context<Self>) {
        let hosts = self.skill_hosts(cx);
        let page = &mut self.skills;
        let previous = page.hosts.get(page.host).and_then(|h| h.target.as_ref());
        page.host = hosts
            .iter()
            .position(|h| h.target.as_ref() == previous)
            .unwrap_or_default();
        page.hosts = hosts;
        page.names.clear();
        page.review.clear();
        page.detail = None;
        page.progress = Some((0, page.hosts.len()));
        let targets: Vec<_> = page
            .hosts
            .iter()
            .enumerate()
            .map(|(i, h)| (i, h.target.clone()))
            .collect();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            for batch in targets.chunks(4) {
                let scans: Vec<_> = batch
                    .iter()
                    .cloned()
                    .map(|(index, target)| {
                        executor.spawn(async move { (index, sync::scan(target.as_deref())) })
                    })
                    .collect();
                for scan in scans {
                    let (index, result) = scan.await;
                    if this
                        .update(cx, |view, cx| {
                            let page = &mut view.skills;
                            if let Ok(inv) = &result {
                                page.names.extend(inv.skills.keys().cloned());
                            }
                            if let Some(host) = page.hosts.get_mut(index) {
                                host.scan = Some(result);
                            }
                            if !page.names.contains(&page.skill) {
                                page.skill = page.names.first().cloned().unwrap_or_default();
                            }
                            page.progress =
                                (index + 1 < targets.len()).then_some((index + 1, targets.len()));
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn apply_skills(&mut self, cx: &mut Context<Self>) {
        if self.skills.progress.is_some() || self.host.is_some() || self.quitting {
            return;
        }
        let changes: Vec<_> = self
            .skills
            .review
            .iter()
            .filter(|c| c.selected)
            .cloned()
            .collect();
        if changes.is_empty() {
            return;
        }
        self.skills.review.clear();
        self.skills.errors.clear();
        self.skills.applied = 0;
        let count = changes.len();
        self.skills.progress = Some((0, count));
        cx.notify();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            for (index, change) in changes.into_iter().enumerate() {
                let enabled = this.update(cx, |view, cx| {
                    view.skill_hosts(cx)
                        .iter()
                        .any(|h| h.target.as_ref() == Some(&change.target))
                });
                let Ok(enabled) = enabled else { return };
                let label = format!("{} · {}", change.target, change.name);
                let result = if enabled {
                    executor
                        .spawn(async move { sync::copy(&change) })
                        .await
                        .map_err(|e| e.to_string())
                } else {
                    Err(fl!("settings-skills-unavailable"))
                };
                if this
                    .update(cx, |view, cx| {
                        let page = &mut view.skills;
                        if let Err(error) = result {
                            page.errors.push(format!(
                                "{label} · {}",
                                crate::notifications::safe_text(&error, 180)
                            ));
                        } else {
                            page.applied += 1;
                        }
                        page.progress = Some((index + 1, count));
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |view, cx| view.refresh_skills(cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
