//! Narrowing and grouping the Overview's rows: by host (from the top Fleet
//! Strip), by status pill, by free-text search, and grouping active rows by
//! status, repository, or host. The activity bar's counts always reflect every
//! host.

use super::{Row, Sections, State};
use crate::SheprdWindow;
use gpui::*;

/// Which status pill narrows the Overview.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum StatusFilter {
    #[default]
    All,
    Needs,
    Ready,
    Working,
    Idle,
}

impl StatusFilter {
    pub(super) fn matches(self, state: State) -> bool {
        match self {
            Self::All => true,
            Self::Needs => state.needs_you(),
            Self::Ready => state == State::Done,
            Self::Working => state == State::Working,
            Self::Idle => state == State::Idle,
        }
    }
}

/// How active rows are grouped in List mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum GroupBy {
    #[default]
    Status,
    Repo,
    Host,
}

/// Lowercased words from the search field; every word must match a row.
pub(super) fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_lowercase).collect()
}

fn row_matches(row: &Row, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let fields = [
        row.title.as_str(),
        row.detail.as_str(),
        row.doing.as_deref().unwrap_or_default(),
        row.host.as_str(),
        row.workspace.as_str(),
        row.branch.as_deref().unwrap_or_default(),
        row.place.repository.as_deref().unwrap_or_default(),
        row.place.worktree().unwrap_or_default(),
    ];
    words.iter().all(|word| {
        fields
            .iter()
            .any(|field| field.to_lowercase().contains(word.as_str()))
    })
}

impl Sections {
    /// Keeps only the rows of the host `endpoint`.
    pub(crate) fn only_host(&mut self, endpoint: &str) {
        self.retain(|row| row.endpoint == endpoint);
    }

    /// Keeps only the rows matching `status`.
    pub(super) fn only_status(&mut self, status: StatusFilter) {
        if status == StatusFilter::All {
            return;
        }
        self.retain(|row| status.matches(row.state));
    }

    /// Keeps only the rows whose fields contain every word in `words`.
    pub(super) fn only_matching(&mut self, words: &[String]) {
        if words.is_empty() {
            return;
        }
        self.retain(|row| row_matches(row, words));
    }

    fn retain(&mut self, mut keep: impl FnMut(&Row) -> bool) {
        self.pinned.retain(&mut keep);
        self.needs.retain(&mut keep);
        self.working.retain(&mut keep);
        self.ready.retain(&mut keep);
        self.idle.retain(&mut keep);
        self.long_idle.retain(&mut keep);
        self.snoozed.retain(|(row, _)| keep(row));
        self.settled.retain(&mut keep);
    }

    /// Total active rows across every status (pinned included).
    pub(super) fn active_count(&self) -> usize {
        self.pinned.len()
            + self.needs.len()
            + self.ready.len()
            + self.working.len()
            + self.idle.len()
            + self.long_idle.len()
    }

    /// Active rows matching `status`, counting pinned rows in their state too.
    pub(super) fn count_status(&self, status: StatusFilter) -> usize {
        self.active(true)
            .filter(|row| status.matches(row.state))
            .count()
    }
}

impl SheprdWindow {
    /// Sections narrowed by host and search, before the status pill, so the
    /// command bar's status pill counts stay meaningful while one is active.
    pub(super) fn overview_base_sections(&self, cx: &App) -> Sections {
        let mut sections = self.overview_sections(cx);
        if let Some(endpoint) = &self.overview.host_filter {
            sections.only_host(endpoint);
        }
        sections.only_matching(&self.overview.search_words);
        sections
    }

    /// The page's sections as it shows them: host, search, and status applied.
    pub(super) fn overview_page_sections(&self, cx: &App) -> Sections {
        let mut sections = self.overview_base_sections(cx);
        sections.only_status(self.overview.status_filter);
        sections
    }

    /// Whether any filter pill or search query currently hides rows.
    pub(super) fn overview_narrowed(&self) -> bool {
        self.overview.host_filter.is_some()
            || self.overview.status_filter != StatusFilter::All
            || !self.overview.search_words.is_empty()
    }

    pub(super) fn choose_overview_host(
        &mut self,
        endpoint: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.overview.host_filter = endpoint;
        self.overview.host_popover = None;
        self.prune_overview_focus(cx);
        cx.notify();
    }

    pub(super) fn choose_overview_status(&mut self, status: StatusFilter, cx: &mut Context<Self>) {
        self.overview.status_filter = if self.overview.status_filter == status {
            StatusFilter::All
        } else {
            status
        };
        self.prune_overview_focus(cx);
        cx.notify();
    }

    pub(super) fn choose_overview_group(&mut self, group: GroupBy, cx: &mut Context<Self>) {
        self.overview.group_by = group;
        cx.notify();
    }

    /// Drops selection or an open peek drawer if the active filters hid it.
    fn prune_overview_focus(&mut self, cx: &mut Context<Self>) {
        self.overview.selection.clear();
        self.overview.batch_menu = false;
        let sections = self.overview_page_sections(cx);
        if self.inspected_row(&sections).is_none() {
            self.close_overview_inspector(cx);
        }
    }
}
