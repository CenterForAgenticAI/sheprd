//! The chat's side of [`crate::watch`]: `sheprd chat watch`, watching the
//! pull requests the agent opens or pushes to, the rail panel that lists
//! them, waiting for the CPU, memory, or disk space, and waking the agent with what changed.

use std::time::Instant;

use sheprd_chat_protocol::{
    Automatic, Command, CommandId, PullRequest, PullRequestAction, Rejection,
    load_watch::{LoadListed, Metric},
    watch::{PANEL_ID, panel},
};

use super::{Session, Update};
use crate::watch::load::LoadWatch;

impl<R: FnMut(Update)> Session<R> {
    /// What `sheprd chat watch` asks for.
    pub(super) fn watch_command(&mut self, command: Command) -> Result<(), Rejection> {
        match command {
            Command::WatchPullRequest { url, each } => self.watch_pull_request(&url, each),
            Command::UnwatchPullRequest { url } => self.unwatch_pull_request(url.as_deref()),
            Command::WatchCpu { below, seconds } => self.watch_load(Metric::Cpu, below, seconds),
            Command::UnwatchCpu => self.unwatch_load(Metric::Cpu),
            Command::WatchMemory { below, seconds } => {
                self.watch_load(Metric::Memory, below, seconds)
            }
            Command::UnwatchMemory => self.unwatch_load(Metric::Memory),
            Command::WatchDisk { free_gb } => self.watch_disk(free_gb),
            Command::UnwatchDisk => self.unwatch_disk(),
            _ => Err(Rejection::Other),
        }
    }

    /// Watches the pull request at `url`, as `sheprd chat watch pr` asks.
    pub(super) fn watch_pull_request(&mut self, url: &str, each: bool) -> Result<(), Rejection> {
        let pull = PullRequest::parse(url.trim()).ok_or(Rejection::InvalidPullRequest)?;
        // A watch nobody can see listed is not started.
        if !self.watch_panel_fits() {
            return Err(Rejection::TooManyRailPanels);
        }
        let now = Instant::now();
        self.watches.watch(&pull, each, now)?;
        self.poll_watches(now);
        Ok(())
    }

    /// Waits for use of `metric` to average under `below` percent over
    /// `seconds`, as `sheprd chat watch cpu` and `memory` ask.
    pub(super) fn watch_load(
        &mut self,
        metric: Metric,
        below: u8,
        seconds: u32,
    ) -> Result<(), Rejection> {
        if !self.watch_panel_fits() {
            return Err(Rejection::TooManyRailPanels);
        }
        let now = Instant::now();
        self.watches.load(metric).watch(below, seconds, now);
        self.show_watches();
        Ok(())
    }

    /// Stops waiting for `metric`.
    pub(super) fn unwatch_load(&mut self, metric: Metric) -> Result<(), Rejection> {
        self.watches.load(metric).stop();
        self.show_watches();
        Ok(())
    }

    /// Waits for `free_gb` gigabytes to be free where the chat works, as
    /// `sheprd chat watch disk` asks.
    pub(super) fn watch_disk(&mut self, free_gb: u32) -> Result<(), Rejection> {
        if !self.watch_panel_fits() {
            return Err(Rejection::TooManyRailPanels);
        }
        let now = Instant::now();
        self.watches.disk.watch(free_gb, now);
        self.poll_watches(now);
        Ok(())
    }

    /// Stops waiting for disk space.
    pub(super) fn unwatch_disk(&mut self) -> Result<(), Rejection> {
        self.watches.disk.stop();
        self.show_watches();
        Ok(())
    }

    /// Stops watching the pull request at `url`, or everything, the CPU,
    /// memory, and disk space too.
    pub(super) fn unwatch_pull_request(&mut self, url: Option<&str>) -> Result<(), Rejection> {
        let url = match url.map(str::trim).filter(|url| !url.is_empty()) {
            Some(url) => Some(
                PullRequest::parse(url)
                    .ok_or(Rejection::InvalidPullRequest)?
                    .url,
            ),
            None => None,
        };
        if url.is_none() {
            self.watches.stop_loads();
        }
        self.watches.stop(url.as_deref());
        self.show_watches();
        Ok(())
    }

    /// Watches `pull` when the agent opened it or pushed to it, and looks
    /// sooner at a watched one it commented on.
    pub(super) fn arm_watch(&mut self, pull: &PullRequest) {
        let touched = pull.actions.iter().any(|action| {
            matches!(
                action,
                PullRequestAction::Created | PullRequestAction::Pushed
            )
        });
        if touched && self.watch_panel_fits() {
            self.watches.arm(pull, Instant::now());
        } else if pull.actions.contains(&PullRequestAction::Commented) {
            self.watches.expect_review(pull, Instant::now());
        }
    }

    /// Takes what GitHub answered, starts the looks that are due, and wakes
    /// the agent with the update due by `now`.
    pub(super) fn poll_watches(&mut self, now: Instant) {
        let update = self.watches.poll(now, &self.config.cwd);
        let loads = Metric::ALL.map(|metric| (metric, self.watches.load(metric).poll(now)));
        let disk = self.watches.disk.poll(&self.config.cwd, now);
        self.show_watches();
        self.show_prs_ready();
        let waited = disk.is_some() || loads.iter().any(|(_, news)| news.is_some());
        if waited || update.is_some() {
            self.unshelve();
        }
        for (metric, news) in loads {
            let Some(news) = news else {
                continue;
            };
            let words = crate::watch::load::words(news);
            let header = metric.automatic().header();
            if let Err(Rejection::QueueFull) =
                self.wake_with(CommandId::random(), header, &words, None)
            {
                let retry = now + crate::watch::RETRY;
                self.watches.load(metric).hold(news, retry);
            }
        }
        if let Some(news) = disk {
            let words = crate::watch::disk::words(news);
            let header = Automatic::Disk.header();
            if let Err(Rejection::QueueFull) =
                self.wake_with(CommandId::random(), header, &words, None)
            {
                self.watches.disk.hold(news, now + crate::watch::RETRY);
            }
        }
        let Some(update) = update else {
            return;
        };
        match self.wake_with(
            CommandId::random(),
            crate::watch::HEADER,
            &update.text,
            None,
        ) {
            Ok(()) => {}
            Err(Rejection::QueueFull) => self.watches.hold(update, now),
            // A chat that ended or was settled has nobody to wake.
            Err(_) => {}
        }
    }

    /// Whether the rail lists the watches or has room to.
    fn watch_panel_fits(&self) -> bool {
        let panels = &self.transcript.rail_panels;
        panels.len() < sheprd_chat_protocol::MAX_RAIL_PANELS
            || panels.iter().any(|known| known.id == PANEL_ID)
    }

    /// Lists the watches in the rail, or removes the panel once none is
    /// left. Watches the rail has no more room to list, as when its panel
    /// was removed and others took its place, stop, with a notice.
    fn show_watches(&mut self) {
        let listed = self.watches.listed();
        let old = self
            .transcript
            .rail_panels
            .iter()
            .find(|known| known.id == PANEL_ID);
        let loads: Vec<LoadListed> = self
            .watches
            .loads
            .iter()
            .filter_map(LoadWatch::listed)
            .collect();
        let new = panel(&listed, &loads, self.watches.disk.listed().as_ref());
        if old == new.as_ref() {
            return;
        }
        let shown = match new {
            Some(new) => self.upsert_rail_panel(new),
            None => self.remove_rail_panel(PANEL_ID),
        };
        if shown.is_err() && self.watches.clear() {
            self.notice(
                sheprd_chat_protocol::NoticeLevel::Warning,
                "Sheprd stopped this chat's watches: the side rail has no room to list them. \
                 Remove a panel, then run `sheprd chat watch pr URL`, or `sheprd chat watch` \
                 with `cpu`, `memory`, or `disk`."
                    .to_owned(),
            );
        }
    }
}
