//! What the section knows of GitHub webhooks beyond a host's status: which
//! repositories have one of their own (`hooks github status`) and where every
//! webhook of a repository sends (`hooks github list`), read only while the
//! Webhooks section is shown. A repository several hosts have is listed by the
//! first that answers, since GitHub tells each the same.

mod adding;
mod copy;
mod deliveries;
mod section;
#[cfg(test)]
mod tests;

pub(super) use copy::{Copying, What};
pub(super) use deliveries::{Delivered, kind};
pub(crate) use section::ago;

use super::{Action, Error, HostState, Machine, clean, fetch};
use crate::{SheprdWindow, sidebar::ActivityPanel};
use gpui::{prelude::*, *};
use sheprd_automation::report::{
    REPOSITORY_WEBHOOK, RepoConnections, RepoWebhooks, WebhookAdding, WebhookOwner,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

/// How often the section's reads are made again while it is shown. Each asks
/// GitHub once per repository.
const EVERY: Duration = Duration::from_secs(60);
/// The most repositories one host is asked to list.
const MAX_REPOSITORIES: usize = 40;
/// How long a command that asks GitHub may stay quiet: two calls of `gh`,
/// each allowed a minute by the daemon's command.
pub(super) const GITHUB_IDLE: Duration = Duration::from_secs(130);

/// A repository's webhooks as one host lists them.
pub(super) struct Listing {
    /// The host that lists it, which "this computer" in it means.
    pub(super) machine: Machine,
    /// `None` until the first answer.
    pub(super) found: Option<Result<Arc<RepoWebhooks>, Arc<Error>>>,
    /// When a host was last asked, so the ones that waited longest go first.
    /// `None` again once a click changed the repository's webhooks: what is
    /// still being read is from before that.
    asked: Option<Instant>,
}

/// What a host said of its repositories' own webhooks.
#[derive(Default)]
struct HostRead {
    at: Option<Instant>,
    task: Option<Task<()>>,
    found: Option<Result<Arc<RepoConnections>, Arc<Error>>>,
}

#[derive(Default)]
pub(crate) struct Webhooks {
    hosts: HashMap<Machine, HostRead>,
    /// By `owner/name`, lowercase.
    pub(super) lists: BTreeMap<String, Listing>,
    /// What the last click asked and the next one confirms.
    pub(super) asking: Option<(Machine, Action)>,
    pub(super) copying: Option<Copying>,
    adding: Option<adding::Adding>,
    scroll: ScrollHandle,
    /// The delivery whose details are open: its webhook's script and
    /// trigger, and its place in the list told by when it came.
    pub(super) open_delivery: Option<(String, String, i64, usize)>,
}

/// One repository of the section: what the hosts' reports say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Repository {
    /// `owner/name`, lowercase.
    pub(super) slug: String,
    /// The host that would connect it: this computer when it has it.
    pub(super) machine: Machine,
    /// What `machine` has: another host's webhook refreshes nothing on it.
    pub(super) link: Link,
}

/// Whether pull requests of a repository follow a webhook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    /// Its own webhook delivers; when it last did.
    Live(i64),
    /// It has one that GitHub has sent nothing to yet.
    Waiting,
    /// It has one, but nothing GitHub sends reaches the host now, so it is
    /// read on a timer.
    Stopped,
    /// Read from GitHub on a timer.
    Polled,
}

/// Whether deliveries reach `host` now; `here` is whether this computer is
/// set to receive them, which its report may be a moment behind.
fn receives(host: &HostState, here: bool) -> bool {
    host.status().is_some_and(|status| status.receiving) && (here || !host.machine.is_local())
}

/// What a repository's own webhook does on a host, whether deliveries reach
/// it (`receiving`) and when the last one came.
fn own_link(receiving: bool, last_delivery: Option<i64>) -> Link {
    match last_delivery {
        _ if !receiving => Link::Stopped,
        Some(at) => Link::Live(at),
        None => Link::Waiting,
    }
}

impl Webhooks {
    /// Reads every host again at the next tick.
    pub(super) fn refresh(&mut self) {
        for host in self.hosts.values_mut() {
            host.at = None;
        }
    }

    /// The repositories to show, by name, from what `hosts` report and what
    /// each said of those not connected.
    /// `here` is whether this computer is set to receive webhooks.
    pub(super) fn repositories(&self, hosts: &[HostState], here: bool) -> Vec<Repository> {
        let mut found: BTreeMap<String, Repository> = BTreeMap::new();
        for host in hosts {
            for (slug, link) in self.links(host, here) {
                let entry = found.entry(slug.clone()).or_insert_with(|| Repository {
                    slug,
                    machine: host.machine.clone(),
                    link,
                });
                if entry.machine == host.machine {
                    entry.link = entry.link.better(link);
                } else if host.machine.is_local() {
                    entry.machine = host.machine.clone();
                    entry.link = link;
                }
            }
        }
        found.into_values().collect()
    }

    /// `host`'s repositories: those with a webhook, and those without.
    fn links(&self, host: &HostState, here: bool) -> Vec<(String, Link)> {
        let mut links = Vec::new();
        let receiving = receives(host, here);
        for hook in host.status().map_or(&[][..], |status| &status.webhooks) {
            if let Some(repo) = &hook.repo {
                let link = match &hook.script {
                    // A trigger's own does not refresh pull requests alone.
                    Some(_) => Link::Polled,
                    None if receiving && self.gone(&host.machine, repo) => Link::Polled,
                    None => own_link(receiving && !hook.out_of_date, hook.last_delivery),
                };
                links.push((repo.to_ascii_lowercase(), link));
            }
        }
        if let Some(Ok(said)) = self
            .hosts
            .get(&host.machine)
            .and_then(|read| read.found.as_ref())
        {
            links.extend(
                said.not_connected
                    .iter()
                    .map(|slug| (slug.to_ascii_lowercase(), Link::Polled)),
            );
        }
        links
    }

    /// Whether GitHub, as `machine` listed it, has no working webhook of
    /// `slug`'s own to that machine, whatever its record says: deleted there
    /// or from another computer, turned off, or sending to an old address.
    fn gone(&self, machine: &Machine, slug: &str) -> bool {
        let Some(list) = self
            .lists
            .get(&slug.to_ascii_lowercase())
            .filter(|list| list.machine == *machine)
        else {
            return false;
        };
        let Some(Ok(found)) = &list.found else {
            return false;
        };
        // Until the fleet is known, one of its own may read as unknown.
        found.fleet_known
            && !found.hooks.iter().any(|hook| {
                hook.owner == WebhookOwner::ThisComputer
                    && hook.trigger.as_deref() == Some(REPOSITORY_WEBHOOK)
                    && hook.active
                    && !hook.out_of_date
            })
    }

    /// Shows what `action`, which `machine` just did, changed on GitHub, and
    /// has the repository read again before the others.
    pub(super) fn changed(&mut self, hosts: &[HostState], machine: &Machine, action: &Action) {
        if matches!(action, Action::HookAdd { .. }) {
            self.adding = None;
        }
        let repo = match action {
            Action::HookAdd { repo, .. }
            | Action::HookRemove { repo, .. }
            | Action::HookConnect { repo } => Some(repo),
            Action::HookDrop { script, trigger } | Action::HookRotate { script, trigger } => hosts
                .iter()
                .find(|host| host.machine == *machine)
                .and_then(HostState::status)
                .into_iter()
                .flat_map(|status| &status.webhooks)
                .find(|hook| hook.script.as_ref() == Some(script) && hook.trigger == *trigger)
                .and_then(|hook| hook.repo.as_ref()),
            _ => None,
        };
        let Some(list) = repo.and_then(|repo| self.lists.get_mut(&repo.to_ascii_lowercase()))
        else {
            return;
        };
        list.asked = None;
        let here = list.machine == *machine;
        match (action, &mut list.found) {
            // What it lacked a moment ago says nothing now.
            (Action::HookConnect { .. }, found) => *found = None,
            (Action::HookRemove { id, .. }, Some(Ok(found))) => {
                Arc::make_mut(found).hooks.retain(|hook| hook.id != *id);
            }
            (Action::HookDrop { trigger, .. }, Some(Ok(found))) if here => {
                Arc::make_mut(found).hooks.retain(|hook| {
                    hook.owner != WebhookOwner::ThisComputer
                        || hook.trigger.as_ref() != Some(trigger)
                });
            }
            _ => {}
        }
    }

    /// Keeps what `machine` said GitHub has for `slug`.
    fn answered(&mut self, machine: &Machine, slug: &str, found: Result<RepoWebhooks, Error>) {
        let Some(list) = self.lists.get_mut(slug).filter(|list| list.asked.is_some()) else {
            return;
        };
        // One host's answer outlives another's failure.
        if found.is_err() && list.machine != *machine && matches!(list.found, Some(Ok(_))) {
            return;
        }
        list.machine = machine.clone();
        list.found = Some(found.map(Arc::new).map_err(Arc::new));
    }

    /// Why `machine` could not say which repositories it has.
    pub(super) fn host_error(&self, machine: &Machine) -> Option<&Error> {
        match self.hosts.get(machine)?.found.as_ref()? {
            Err(error) => Some(error),
            Ok(_) => None,
        }
    }

    /// Whether any host is still being asked.
    pub(super) fn reading(&self) -> bool {
        self.hosts.values().any(|read| read.task.is_some())
    }

    /// The repositories `machine` lists this time, those asked about longest
    /// ago first: the ones `owned`, whose card is about it, and those of its
    /// others that no host could list yet.
    fn claim(
        &mut self,
        machine: &Machine,
        slugs: BTreeSet<String>,
        owned: &BTreeSet<String>,
    ) -> Vec<String> {
        let mut slugs: Vec<_> = slugs
            .into_iter()
            .filter(|slug| {
                owned.contains(slug)
                    || self.lists.get(slug).is_none_or(|list| {
                        list.machine == *machine || matches!(list.found, Some(Err(_)))
                    })
            })
            .collect();
        slugs.sort_by_key(|slug| self.lists.get(slug).and_then(|list| list.asked));
        slugs.truncate(MAX_REPOSITORIES);
        for slug in &slugs {
            // What was listed stays shown while it is read again.
            self.lists.entry(slug.clone()).or_insert_with(|| Listing {
                machine: machine.clone(),
                found: None,
                asked: None,
            });
        }
        slugs
    }

    /// Drops what hosts no longer reached said, and what a host said of a
    /// repository it no longer has, so another can list it.
    fn keep(&mut self, hosts: &[HostState]) {
        self.hosts
            .retain(|machine, _| hosts.iter().any(|host| host.machine == *machine));
        let has: Vec<(&Machine, BTreeSet<String>)> = hosts
            .iter()
            .map(|host| {
                let slugs = self.links(host, true).into_iter().map(|(slug, _)| slug);
                (&host.machine, slugs.collect())
            })
            .collect();
        self.lists.retain(|slug, list| {
            has.iter()
                .any(|(machine, slugs)| **machine == list.machine && slugs.contains(slug))
        });
    }
}

impl Link {
    /// The better of what one host's webhooks for a repository say: a
    /// script's own beside the one that refreshes pull requests.
    fn better(self, other: Self) -> Self {
        match (self, other) {
            (Self::Live(a), Self::Live(b)) => Self::Live(a.max(b)),
            (live @ Self::Live(_), _) | (_, live @ Self::Live(_)) => live,
            (Self::Waiting, _) | (_, Self::Waiting) => Self::Waiting,
            (Self::Stopped, _) | (_, Self::Stopped) => Self::Stopped,
            (Self::Polled, Self::Polled) => Self::Polled,
        }
    }
}

impl SheprdWindow {
    /// The Webhooks section was picked: reads what is due at once.
    pub(crate) fn webhooks_section_opened(&mut self, cx: &mut Context<Self>) {
        self.automations.webhooks.asking = None;
        self.read_automation_webhooks(cx);
    }

    /// How many repositories have a webhook to this computer; `None` until
    /// it was read.
    pub(crate) fn connected_repositories(&self) -> Option<usize> {
        let status = self.automations.host(&Machine::Local)?.status()?;
        let slugs: BTreeSet<_> = status
            .webhooks
            .iter()
            .filter(|hook| !hook.unused)
            .filter_map(|hook| hook.repo.as_ref())
            .map(|repo| repo.to_ascii_lowercase())
            .collect();
        Some(slugs.len())
    }

    /// What `owner/name`'s own webhook to this computer does for its pull
    /// requests.
    pub(crate) fn repository_link(&self, slug: &str) -> Option<Link> {
        let host = self.automations.host(&Machine::Local)?;
        let status = host.status()?;
        let receiving = self.host_receives(host);
        status
            .webhooks
            .iter()
            .find(|hook| {
                hook.script.is_none()
                    && hook
                        .repo
                        .as_ref()
                        .is_some_and(|repo| repo.eq_ignore_ascii_case(slug))
            })
            .map(|hook| {
                if receiving && self.automations.webhooks.gone(&host.machine, slug) {
                    return Link::Polled;
                }
                own_link(receiving && !hook.out_of_date, hook.last_delivery)
            })
    }

    /// Whether what GitHub sends reaches `host` now.
    pub(super) fn host_receives(&self, host: &HostState) -> bool {
        receives(host, self.receives_webhooks())
    }

    /// Whether this computer is set to receive webhooks. The demo's samples
    /// come without the setting.
    pub(super) fn receives_webhooks(&self) -> bool {
        self.config.remote.webhooks || crate::demo::active()
    }

    /// Opens Settings where webhooks are turned on.
    fn open_webhook_settings(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        crate::settings_window::open_remote(cx.entity().downgrade(), cx);
    }

    /// Asks each host that is due, when the section is shown.
    pub(super) fn read_automation_webhooks(&mut self, cx: &mut Context<Self>) {
        if self.activity_section() != Some(ActivityPanel::Webhooks) {
            return;
        }
        let now = Instant::now();
        self.automations.webhooks.keep(&self.automations.hosts);
        let due: Vec<_> = self
            .automations
            .hosts
            .iter()
            .filter(|host| host.status().is_some())
            .filter(
                |host| match self.automations.webhooks.hosts.get(&host.machine) {
                    Some(read) => {
                        read.task.is_none()
                            && read.at.is_none_or(|at| {
                                now.saturating_duration_since(at)
                                    >= crate::stagger::period(&host.machine, EVERY)
                            })
                    }
                    None => true,
                },
            )
            .map(|host| (host.machine.clone(), host.host.clone()))
            .collect();
        for (machine, host) in due {
            let cancelled = self.automations.cancelled();
            let key = machine.clone();
            let task = cx.spawn(async move |this, cx| {
                let (asked, stop) = (host.clone(), cancelled.clone());
                let found = cx
                    .background_executor()
                    .spawn(async move { fetch::repo_connections(&asked, &stop) })
                    .await;
                let Ok(claimed) = this.update(cx, |this, cx| {
                    cx.notify();
                    this.install_repo_connections(&machine, found)
                }) else {
                    return;
                };
                // One at a time: each is a call of `gh` on that host.
                let mut left = false;
                for slug in claimed {
                    // Nobody reads on for a section that was left, and a
                    // change is read first.
                    match this.update(cx, |this, _| this.ask_webhooks_of(&slug, &machine)) {
                        Ok(true) => {}
                        Ok(false) => {
                            left = true;
                            break;
                        }
                        Err(_) => return,
                    }
                    let (asked, stop) = (host.clone(), cancelled.clone());
                    let repo = slug.clone();
                    let found = cx
                        .background_executor()
                        .spawn(async move { fetch::repo_webhooks(&asked, &repo, &stop) })
                        .await;
                    let shown = this.update(cx, |this, cx| {
                        this.automations.webhooks.answered(&machine, &slug, found);
                        cx.notify();
                    });
                    if shown.is_err() {
                        return;
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    if let Some(read) = this.automations.webhooks.hosts.get_mut(&machine) {
                        read.task = None;
                        if left {
                            // The rest is read as soon as it is shown again.
                            read.at = None;
                        }
                    }
                    cx.notify();
                });
            });
            let read = self.automations.webhooks.hosts.entry(key).or_default();
            read.at = Some(now);
            read.task = Some(task);
        }
    }

    /// Whether `machine` should still be asked for `slug`'s webhooks, as the
    /// section is shown and nothing asked to start over; notes when it was.
    fn ask_webhooks_of(&mut self, slug: &str, machine: &Machine) -> bool {
        if self.activity_section() != Some(ActivityPanel::Webhooks) {
            return false;
        }
        let webhooks = &mut self.automations.webhooks;
        if webhooks
            .hosts
            .get(machine)
            .is_some_and(|read| read.at.is_none())
        {
            return false;
        }
        if let Some(list) = webhooks.lists.get_mut(slug) {
            list.asked = Some(Instant::now());
        }
        true
    }

    /// Keeps what `machine` said, and the repositories it is to list.
    fn install_repo_connections(
        &mut self,
        machine: &Machine,
        found: Result<RepoConnections, Error>,
    ) -> Vec<String> {
        let webhooks = &mut self.automations.webhooks;
        if let Some(read) = webhooks.hosts.get_mut(machine) {
            read.found = Some(found.map(Arc::new).map_err(Arc::new));
        }
        let Some(host) = self
            .automations
            .hosts
            .iter()
            .find(|h| h.machine == *machine)
        else {
            return Vec::new();
        };
        // Only their names count here.
        let slugs = webhooks.links(host, true).into_iter().map(|(slug, _)| slug);
        let slugs = slugs.collect();
        let owned = webhooks
            .repositories(&self.automations.hosts, true)
            .into_iter()
            .filter(|one| one.machine == *machine)
            .map(|one| one.slug)
            .collect();
        webhooks.claim(machine, slugs, &owned)
    }

    /// A button for something that cannot be undone here: the first click
    /// asks, with `sure` in its place, and the second does it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn automation_sure_button(
        &self,
        id: impl Into<SharedString>,
        icon: &'static str,
        label: String,
        sure: String,
        host: &HostState,
        action: Action,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let asked = self
            .automations
            .webhooks
            .asking
            .as_ref()
            .is_some_and(|(machine, asked)| *machine == host.machine && *asked == action);
        let doing = host.doing(&action);
        let danger = rgb(self.theme.ink(self.theme.palette[1]));
        let machine = host.machine.clone();
        let label = match (doing, asked) {
            (true, _) => action.doing(),
            (false, true) => sure,
            (false, false) => label,
        };
        self.automation_button(id, icon, label)
            .text_color(danger)
            .when(asked && !doing, |button| button.border_color(danger))
            .when(host.busy.is_some() && !doing, |button| button.opacity(0.5))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                // A double click asks; it does not confirm too.
                if event.click_count() > 1 {
                    return;
                }
                if asked {
                    this.automations.webhooks.asking = None;
                    this.automation_action(&machine, action.clone(), cx);
                } else {
                    this.automations.webhooks.asking = Some((machine.clone(), action.clone()));
                }
                cx.notify();
            }))
            .into_any_element()
    }
}

/// A host's repositories once read: only names GitHub could give one, and no
/// more than a section can hold.
pub(super) fn cleaned_connections(mut said: RepoConnections) -> RepoConnections {
    const MAX: usize = 500;
    said.repositories.retain(|one| is_slug(&one.repo));
    said.repositories.truncate(MAX);
    for one in &mut said.repositories {
        one.state = clean::line(&one.state, 64);
        one.last_event = one.last_event.as_ref().map(|event| clean::line(event, 64));
    }
    said.not_connected.retain(|slug| is_slug(slug));
    said.not_connected.truncate(MAX);
    said
}

/// What connecting would do, once read; `None` when it names no repository.
pub(super) fn cleaned_adding(mut would: WebhookAdding) -> Option<WebhookAdding> {
    // A script may name 16.
    would.events.truncate(16);
    for event in &mut would.events {
        *event = clean::line(event, 64);
    }
    is_slug(&would.repo).then_some(would)
}

/// Whether `text` is shaped as GitHub's `owner/name`.
fn is_slug(text: &str) -> bool {
    let part = |part: &str, most: usize| {
        (1..=most).contains(&part.len())
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    };
    text.split_once('/')
        .is_some_and(|(owner, name)| part(owner, 64) && part(name, 100))
}

/// What GitHub's or another computer's strings are cut to once read.
pub(super) fn cleaned(mut list: RepoWebhooks) -> RepoWebhooks {
    const NAME: usize = 256;
    list.repo = clean::line(&list.repo, NAME);
    for name in &mut list.not_heard_from {
        *name = clean::line(name, NAME);
    }
    for hook in &mut list.hooks {
        hook.host = clean::line(&hook.host, NAME);
        for text in [
            &mut hook.computer,
            &mut hook.trigger,
            &mut hook.last_response,
        ]
        .into_iter()
        .flatten()
        {
            *text = clean::line(text, NAME);
        }
        for name in &mut hook.claimed_by {
            *name = clean::line(name, NAME);
        }
        // Not shown, and for this computer's own it holds the token.
        hook.url = None;
    }
    list
}
