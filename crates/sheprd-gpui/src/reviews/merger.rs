//! Joins findings several sources report at one place into one row. Rows are
//! looked up by place, so merging takes time in proportion to the findings.

use super::view::FindingView;
use std::{collections::HashMap, fmt};

/// Who reported a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source<'a> {
    /// A remote review service, by its id.
    Service(&'a str),
    /// A review agent's report in this worktree, by its id.
    Report(&'a str),
}

impl fmt::Display for Source<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Service(id) => f.write_str(id),
            Self::Report(id) => write!(f, "local:{id}"), // i18n: data
        }
    }
}

/// A finding with every reviewer source that reported it.
pub(crate) struct MergedFinding<'a> {
    /// The most severe report, with the pull request and link of any other.
    pub(crate) finding: FindingView<'a>,
    /// The source of `finding`, which drafts its fix.
    source: Source<'a>,
    /// Tags of every source reporting it, first one first.
    pub(crate) tags: Vec<String>,
    /// Names of every source reporting it, for the hover text.
    pub(crate) names: Vec<&'a str>,
    /// Every source reporting it, which tags and names follow.
    sources: Vec<Source<'a>>,
    /// The `(report, finding)` ids of the worktree findings it stands for,
    /// which are resolved and reopened together.
    pub(super) local_refs: Vec<(&'a str, &'a str)>,
    /// A resolve or reopen of it was sent and not answered yet.
    pub(crate) updating: bool,
}

impl<'a> MergedFinding<'a> {
    fn new(finding: FindingView<'a>, source: Source<'a>, tag: &str, name: &'a str) -> Self {
        Self {
            finding,
            source,
            tags: vec![tag.to_owned()],
            names: vec![name],
            sources: vec![source],
            local_refs: local_ref(source, &finding).into_iter().collect(),
            updating: false,
        }
    }

    fn absorb(&mut self, finding: FindingView<'a>, source: Source<'a>, tag: &str, name: &'a str) {
        self.sources.push(source);
        self.tags.push(tag.to_owned());
        self.names.push(name);
        self.local_refs.extend(local_ref(source, &finding));
        // The more severe report speaks for both, and the row stays on its
        // pull request: Next counts it there, and its link opens there.
        if finding.severity < self.finding.severity {
            let shown = self.finding;
            self.finding = FindingView {
                repository: finding.repository.or(shown.repository),
                pr_number: finding.pr_number.or(shown.pr_number),
                url: finding.url.or(shown.url),
                ..finding
            };
            self.source = source;
        }
    }

    /// Id unique across sources: `service:finding` (or `local:report:finding`).
    pub(crate) fn qualified_id(&self) -> String {
        format!("{}:{}", self.source, self.finding.id)
    }

    /// The first `report:finding` it stands for, when a worktree report has
    /// it: a short key for the row, which [`super::ChatReviews::toggle`]
    /// expands into all of them.
    pub(crate) fn resolve_id(&self) -> Option<String> {
        self.local_refs
            .first()
            .map(|(report, finding)| format!("{report}:{finding}"))
    }

    /// Display name of the source `finding` came from.
    pub(crate) fn source_name(&self) -> &'a str {
        self.sources
            .iter()
            .zip(&self.names)
            .find(|(source, _)| **source == self.source)
            .map_or("", |(_, name)| name)
    }
}

fn local_ref<'a>(source: Source<'a>, finding: &FindingView<'a>) -> Option<(&'a str, &'a str)> {
    match source {
        Source::Report(report) => Some((report, finding.id)),
        Source::Service(_) => None,
    }
}

/// Whether findings of different pull requests are ever the same one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pulls {
    /// Between services, each of which names the pull request.
    Apart,
    /// With a worktree report, which names none.
    Together,
}

/// What two sources' findings share when they are about the same thing.
#[derive(PartialEq, Eq, Hash)]
struct Place<'a> {
    path: &'a str,
    line: Option<u32>,
    /// Tells findings about a whole file apart.
    title: Option<&'a str>,
    security: bool,
    pull: Option<(Option<&'a str>, Option<u64>)>,
}

impl<'a> Place<'a> {
    fn of(finding: &FindingView<'a>, pulls: Pulls) -> Option<Self> {
        let path = finding.file_path?.trim();
        let path = path.strip_prefix("./").unwrap_or(path);
        (!path.is_empty()).then(|| Self {
            path,
            line: finding.line_start,
            title: finding.line_start.is_none().then_some(finding.title),
            security: finding.is_security(),
            pull: (pulls == Pulls::Apart).then_some((finding.repository, finding.pr_number)),
        })
    }
}

/// The rows at one place. A source never joins two of its own findings, so
/// its first goes with the first row of those before it, and so on.
#[derive(Default)]
struct Slot<'a> {
    rows: Vec<usize>,
    source: Option<Source<'a>>,
    /// The rows from before `source` that it has not joined yet.
    next: usize,
    end: usize,
}

impl<'a> Slot<'a> {
    fn row_for(&mut self, source: Source<'a>) -> Option<usize> {
        if self.source != Some(source) {
            self.source = Some(source);
            self.next = 0;
            self.end = self.rows.len();
        }
        let row = self.rows[..self.end].get(self.next).copied()?;
        self.next += 1;
        Some(row)
    }
}

/// Collects findings into rows, each source's in one go.
pub(super) struct Merger<'a> {
    rows: Vec<MergedFinding<'a>>,
    slots: HashMap<Place<'a>, Slot<'a>>,
    pulls: Pulls,
}

impl<'a> Merger<'a> {
    /// A merger that adds to `rows`.
    pub(super) fn new(rows: Vec<MergedFinding<'a>>, pulls: Pulls) -> Self {
        let mut slots: HashMap<Place<'a>, Slot<'a>> = HashMap::new();
        for (index, row) in rows.iter().enumerate() {
            if let Some(place) = Place::of(&row.finding, pulls) {
                slots.entry(place).or_default().rows.push(index);
            }
        }
        Self { rows, slots, pulls }
    }

    pub(super) fn add(
        &mut self,
        finding: FindingView<'a>,
        source: Source<'a>,
        tag: &str,
        name: &'a str,
    ) {
        if let Some(place) = Place::of(&finding, self.pulls) {
            let slot = self.slots.entry(place).or_default();
            if let Some(row) = slot.row_for(source) {
                self.rows[row].absorb(finding, source, tag, name);
                return;
            }
            slot.rows.push(self.rows.len());
        }
        self.rows
            .push(MergedFinding::new(finding, source, tag, name));
    }

    /// The rows, P0 first with security findings leading each tier.
    pub(super) fn finish(self) -> Vec<MergedFinding<'a>> {
        let mut rows = self.rows;
        rows.sort_by(|a, b| {
            let (a, b) = (&a.finding, &b.finding);
            a.severity
                .cmp(&b.severity)
                .then_with(|| b.is_security().cmp(&a.is_security()))
                .then_with(|| b.created_at.cmp(&a.created_at))
                .then_with(|| a.id.cmp(b.id))
        });
        rows
    }
}
