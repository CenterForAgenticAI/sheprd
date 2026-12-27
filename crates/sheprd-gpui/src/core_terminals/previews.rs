//! Non-blocking terminal output previews for listed terminal agents across both
//! Herdr 1 (`pane.read`) and herdr-core (`terminal.read`).
//!
//! Reads visible text from already-open terminal surfaces/views with zero IPC,
//! and periodically samples background terminal agents off the UI thread
//! without focusing, attaching, or resizing any pane.

use super::{Host, SheprdWindow, selection};
use gpui::App;
use sheprd_backend::{AgentStatus, FrameData, TerminalId};
use sheprd_client::{ConnectTarget, protocol::SurfaceRect};
use sheprd_core_client::CoreBackend;
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{Receiver, TryRecvError, sync_channel},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How often background working terminal screens are re-sampled.
const POLL_EVERY: Duration = Duration::from_secs(3);
/// Retry interval after a failed read so dead/unsupported endpoints stay quiet.
const RETRY_EVERY: Duration = Duration::from_secs(15);
/// Maximum background terminal reads per poll cycle across all hosts.
const MAX_READS_PER_PASS: usize = 16;
/// Maximum preview characters emitted to hosted UI rows (matches chat previews).
const MAX_PREVIEW_CHARS: usize = 220;
/// Stop climbing past a blank line once the bottom paragraph is this long.
const MIN_PARAGRAPH_CHARS: usize = 80;
/// Maximum substantive lines merged into one preview snippet.
const MAX_MERGED_LINES: usize = 4;

type Key = (String, String);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    text: String,
    changed_at_ms: Option<u64>,
    seen_frame_rev: u64,
}

#[derive(Clone, Copy, Debug)]
struct ReadStamp {
    seq: u64,
    status: AgentStatus,
    at: Instant,
    failed: bool,
}

enum Source {
    Herdr1(ConnectTarget),
    Core(CoreBackend),
}

struct ReadJob {
    endpoint: String,
    pane: String,
    seq: u64,
    status: AgentStatus,
    source: Source,
}

struct ReadOutcome {
    endpoint: String,
    pane: String,
    seq: u64,
    status: AgentStatus,
    text: Option<String>,
    failed: bool,
}

/// Cached terminal previews across Herdr 1 and herdr-core endpoints.
#[derive(Default)]
pub(crate) struct TerminalPreviews {
    entries: HashMap<Key, Entry>,
    reads: HashMap<Key, ReadStamp>,
    revision: u64,
    last_scan: Option<Instant>,
    last: Option<Instant>,
    pending: Option<Receiver<Vec<ReadOutcome>>>,
}

impl TerminalPreviews {
    /// Coalesce bursts of terminal output before walking every open pane.
    fn scan_due(&mut self, now: Instant) -> bool {
        if self
            .last_scan
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(500))
        {
            return false;
        }
        self.last_scan = Some(now);
        true
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn get(&self, endpoint: &str, pane: &str) -> Option<crate::chat::RowPreview> {
        let entry = self.entries.get(&(endpoint.to_owned(), pane.to_owned()))?;
        Some(crate::chat::RowPreview {
            text: Some(entry.text.clone()),
            turn_started_ms: None,
            last_turn_ended_ms: entry.changed_at_ms,
        })
    }

    fn record(
        &mut self,
        endpoint: String,
        pane: String,
        text: String,
        frame_rev: Option<u64>,
        now_ms: u64,
    ) -> bool {
        let key = (endpoint, pane);
        match self.entries.get_mut(&key) {
            Some(existing) => {
                if let Some(rev) = frame_rev {
                    existing.seen_frame_rev = rev;
                }
                if existing.text == text {
                    return false;
                }
                existing.text = text;
                existing.changed_at_ms = Some(now_ms);
                self.revision = self.revision.saturating_add(1);
                true
            }
            None => {
                // First observation at startup does not invent a "now" timestamp.
                self.entries.insert(
                    key,
                    Entry {
                        text,
                        changed_at_ms: None,
                        seen_frame_rev: frame_rev.unwrap_or(0),
                    },
                );
                self.revision = self.revision.saturating_add(1);
                true
            }
        }
    }

    /// Updates a cached preview from an already-open terminal frame with zero IPC.
    fn observe_rect(
        &mut self,
        endpoint: &str,
        pane: &str,
        frame_rev: u64,
        frame: &FrameData,
        rect: SurfaceRect,
        now_ms: u64,
    ) -> bool {
        if frame_rev > 0
            && self
                .entries
                .get(&(endpoint.to_owned(), pane.to_owned()))
                .is_some_and(|entry| entry.seen_frame_rev == frame_rev)
        {
            return false;
        }
        let Some(text) = extract_rect_preview(frame, rect) else {
            return false;
        };
        self.record(
            endpoint.to_owned(),
            pane.to_owned(),
            text,
            Some(frame_rev),
            now_ms,
        )
    }

    fn is_due(&self, key: &Key, seq: u64, status: AgentStatus, now: Instant) -> bool {
        let Some(read) = self.reads.get(key) else {
            return true;
        };
        let since = now.saturating_duration_since(read.at);
        if read.failed {
            return since >= RETRY_EVERY;
        }
        read.seq != seq
            || read.status != status
            || (status == AgentStatus::Working && since >= POLL_EVERY)
    }

    /// Drains any finished background reads and launches a bounded batch when due.
    fn poll(
        &mut self,
        candidates: Vec<ReadJob>,
        active_keys: &HashSet<Key>,
        now: Instant,
        now_ms: u64,
    ) -> bool {
        let mut changed = false;
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(outcomes) => {
                    for out in outcomes {
                        let key = (out.endpoint.clone(), out.pane.clone());
                        self.reads.insert(
                            key,
                            ReadStamp {
                                seq: out.seq,
                                status: out.status,
                                at: now,
                                failed: out.failed,
                            },
                        );
                        if let Some(text) = out.text {
                            changed |= self.record(out.endpoint, out.pane, text, None, now_ms);
                        }
                    }
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }

        let before = self.entries.len();
        self.entries.retain(|key, _| active_keys.contains(key));
        self.reads.retain(|key, _| active_keys.contains(key));
        if self.entries.len() != before {
            self.revision = self.revision.saturating_add(1);
            changed = true;
        }

        let mut jobs: Vec<ReadJob> = candidates
            .into_iter()
            .filter(|job| {
                let key = (job.endpoint.clone(), job.pane.clone());
                self.is_due(&key, job.seq, job.status, now)
            })
            .collect();
        jobs.truncate(MAX_READS_PER_PASS);

        // First-seen panes launch immediately; steady-state working refreshes wait POLL_EVERY.
        let has_unseen = jobs.iter().any(|job| {
            !self
                .reads
                .contains_key(&(job.endpoint.clone(), job.pane.clone()))
        });
        let due = has_unseen
            || self
                .last
                .is_none_or(|last| now.duration_since(last) >= POLL_EVERY);

        if self.pending.is_none() && due && !jobs.is_empty() {
            self.last = Some(now);
            let (send, receive) = sync_channel(1);
            let started = std::thread::Builder::new()
                .name("terminal-previews".into())
                .spawn(move || {
                    let mut out = Vec::with_capacity(jobs.len());
                    for job in jobs {
                        let raw = match &job.source {
                            Source::Herdr1(target) => {
                                sheprd_client::herdr::api::read_pane_visible(target, &job.pane).ok()
                            }
                            Source::Core(backend) => {
                                backend.core().read(&job.pane).ok().map(|r| r.text)
                            }
                        };
                        let failed = raw.is_none();
                        let text = raw.as_deref().and_then(extract_terminal_preview);
                        out.push(ReadOutcome {
                            endpoint: job.endpoint,
                            pane: job.pane,
                            seq: job.seq,
                            status: job.status,
                            text,
                            failed,
                        });
                    }
                    let _ = send.send(out);
                });
            match started {
                Ok(_) => self.pending = Some(receive),
                Err(error) => tracing::warn!(%error, "Could not start terminal preview worker"),
            }
        }
        changed
    }
}

impl SheprdWindow {
    /// Refreshes cached terminal agent previews from open views/surfaces and
    /// background Herdr 1 / herdr-core reads. Returns true when any preview changed.
    pub(super) fn poll_core_previews(&mut self, cx: &App) -> bool {
        let now = Instant::now();
        if !self.core_terminals.previews.scan_due(now) {
            return false;
        }
        let now_ms = unix_now_ms();
        let mut changed = false;
        let mut active_keys: HashSet<Key> = HashSet::new();
        let mut candidates: Vec<ReadJob> = Vec::new();

        // 1. Instant zero-IPC extraction from currently visible Herdr 1 surface panes.
        if let Some(endpoint) = self.endpoints.get(self.selected_endpoint)
            && let Some(surface) = self.live.surface.as_deref()
        {
            let ep_id = endpoint.id.clone();
            let rev = surface.surface_revision;
            for pane in &surface.panes {
                if self.chats.row_preview(&pane.pane_id).is_some() {
                    continue;
                }
                active_keys.insert((ep_id.clone(), pane.pane_id.clone()));
                changed |= self.core_terminals.previews.observe_rect(
                    &ep_id,
                    &pane.pane_id,
                    rev,
                    &surface.frame,
                    pane.inner_rect,
                    now_ms,
                );
            }
        }

        // 2. Instant zero-IPC extraction from open herdr-core views.
        let open_core: Vec<(String, String, u64, std::sync::Arc<FrameData>)> = self
            .core_terminals
            .views
            .iter()
            .filter_map(|((tab, id), view)| {
                let host = self.core_terminals.host_of(*tab);
                let ep_id = self.endpoint_id_for_host(&host)?;
                let (rev, frame) = view.read(cx).preview_frame();
                Some((ep_id, id.as_str().to_owned(), rev, frame?.clone()))
            })
            .collect();
        for (ep_id, pane_id, rev, frame) in &open_core {
            active_keys.insert((ep_id.clone(), pane_id.clone()));
            changed |= self.core_terminals.previews.observe_rect(
                ep_id,
                pane_id,
                *rev,
                frame,
                SurfaceRect {
                    x: 0,
                    y: 0,
                    width: frame.width,
                    height: frame.height,
                },
                now_ms,
            );
        }

        // 3. Background Herdr 1 terminal agents (skip ACP chats and non-socket remote targets).
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            let Some(snapshot) = live.snapshot.as_deref() else {
                continue;
            };
            let target = &endpoint.connection.target;
            let can_read = matches!(
                target,
                ConnectTarget::Local
                    | ConnectTarget::Session { .. }
                    | ConnectTarget::Socket(_)
                    | ConnectTarget::Wsl { .. }
            );
            for agent in &snapshot.agents {
                if index == self.selected_endpoint
                    && self.chats.row_preview(&agent.pane_id).is_some()
                {
                    continue;
                }
                let key = (endpoint.id.clone(), agent.pane_id.clone());
                active_keys.insert(key);
                if can_read {
                    candidates.push(ReadJob {
                        endpoint: endpoint.id.clone(),
                        pane: agent.pane_id.clone(),
                        seq: agent.state_change_seq,
                        status: agent.agent_status,
                        source: Source::Herdr1(target.clone()),
                    });
                }
            }
        }

        // 4. Background herdr-core terminal agents (skip ACP chats and tmux panes).
        for (scope, sess) in &self.core_terminals.sessions {
            let host = Host::of(scope);
            let Some(ep_id) = self.endpoint_id_for_host(&host) else {
                continue;
            };
            let backend = self.core_terminals.backend_of(&host).cloned();
            let recency = self.core_terminals.recency.get(scope);
            for agent in &sess.agents {
                if self.chats.row_preview(&agent.pane).is_some() {
                    continue;
                }
                let Ok(id) = TerminalId::new(agent.pane.as_str()) else {
                    continue;
                };
                active_keys.insert((ep_id.clone(), agent.pane.clone()));
                if !id.is_tmux()
                    && let Some(backend) = &backend
                {
                    candidates.push(ReadJob {
                        endpoint: ep_id.clone(),
                        pane: agent.pane.clone(),
                        seq: recency.map_or(0, |r| r.of(&agent.pane)),
                        status: agent.status,
                        source: Source::Core(backend.clone()),
                    });
                }
            }
        }

        changed |= self
            .core_terminals
            .previews
            .poll(candidates, &active_keys, now, now_ms);
        changed
    }

    fn endpoint_id_for_host(&self, host: &Host) -> Option<String> {
        self.endpoints
            .iter()
            .find(|ep| Host::of(&crate::browser::scope(ep)) == *host)
            .map(|ep| ep.id.clone())
    }

    /// Cached terminal preview for any terminal agent (Herdr 1 or herdr-core).
    pub(crate) fn terminal_agent_preview(
        &self,
        endpoint: &str,
        pane: &str,
    ) -> Option<crate::chat::RowPreview> {
        self.core_terminals.previews.get(endpoint, pane)
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Extracts a clean 1–3 line preview from a [`SurfaceRect`] sub-region of a
/// [`FrameData`], omitting concealed (`HIDDEN`) cells.
pub(crate) fn extract_rect_preview(frame: &FrameData, rect: SurfaceRect) -> Option<String> {
    if frame.width == 0 || frame.height == 0 || rect.width == 0 || rect.height == 0 {
        return None;
    }
    let row_end = rect.y.saturating_add(rect.height).min(frame.height);
    let col_end = rect.x.saturating_add(rect.width).min(frame.width);
    let mut raw = String::new();
    for row in rect.y..row_end {
        let mut line = String::new();
        for col in rect.x..col_end {
            line.push_str(selection::symbol(frame, row, col));
        }
        raw.push_str(line.trim_end());
        raw.push('\n');
    }
    extract_terminal_preview(&raw)
}

/// Extracts the latest meaningful assistant / command output from raw terminal
/// text, filtering out TUI prompt bars, dividers, mode footers, and hook noise.
pub(crate) fn extract_terminal_preview(raw: &str) -> Option<String> {
    let cleaned = strip_ansi(raw);
    // If the terminal agent is waiting on an interactive question / approval menu,
    // surface the question itself (matching iOS companion previews).
    if let Some(menu) = sheprd_client::herdr::prompt::read(&cleaned) {
        let question = menu.question.join(" ");
        if let Some(formatted) = format_preview(&question) {
            return Some(formatted);
        }
    }

    let mut picked: Vec<&str> = Vec::new();
    let mut fallback: Option<&str> = None;
    let mut char_count = 0usize;
    let mut saw_gap_after_content = false;

    for raw_line in cleaned.lines().rev() {
        let line = raw_line.trim();
        if line.is_empty() {
            if !picked.is_empty() {
                if char_count >= MIN_PARAGRAPH_CHARS {
                    break;
                }
                saw_gap_after_content = true;
            }
            continue;
        }
        if is_hard_chrome(line) {
            if !picked.is_empty() && char_count >= MIN_PARAGRAPH_CHARS {
                break;
            }
            continue;
        }
        if is_soft_status(line) {
            if fallback.is_none() {
                fallback = Some(line);
            }
            if !picked.is_empty() && char_count >= MIN_PARAGRAPH_CHARS {
                break;
            }
            continue;
        }
        if saw_gap_after_content && char_count >= MIN_PARAGRAPH_CHARS {
            break;
        }
        saw_gap_after_content = false;
        picked.push(line);
        char_count += line.chars().count() + 1;
        if picked.len() >= MAX_MERGED_LINES || char_count >= MAX_PREVIEW_CHARS {
            break;
        }
    }

    if picked.is_empty() {
        let fb = fallback?;
        return format_preview(fb);
    }
    picked.reverse();
    let joined = picked.join(" ");
    format_preview(&joined)
}

fn format_preview(text: &str) -> Option<String> {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (idx, ch) in collapsed.chars().enumerate() {
        if idx >= MAX_PREVIEW_CHARS {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    Some(out)
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    let mut prev_esc = false;
                    for c in chars.by_ref() {
                        if c == '\x07' || (prev_esc && c == '\\') {
                            break;
                        }
                        prev_esc = c == '\x1b';
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else if ch == '\n' || ch == '\t' || !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

fn is_hard_chrome(line: &str) -> bool {
    // Pure divider / box-drawing / rule lines
    if line.chars().all(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '\u{2500}'..='\u{259f}' | '-' | '=' | '_' | '~' | '·' | '•' | '|' | '+'
            )
    }) {
        return true;
    }
    // Empty or placeholder prompt lines
    let trimmed_prompt = line
        .trim_start_matches(['>', '❯', '›', '$', '%', 'λ', '│'])
        .trim();
    if trimmed_prompt.is_empty() {
        return true;
    }
    if line.starts_with('⎿') {
        return true;
    }
    let lower = line.to_ascii_lowercase();
    const FOOTER_PATTERNS: &[&str] = &[
        "shift+tab to cycle",
        "bypass permissions",
        "auto mode on",
        "accept edits on",
        "plan mode on",
        "esc to interrupt",
        "? for shortcuts",
        "ctrl+o to",
        "ctrl+c to",
        "update installed",
        "restart to update",
        "context left until",
        "auto-compact",
        "ide connected",
        "↓ to manage",
        "stop hook failed",
        "userpromptsubmit hook failed",
        "pretooluse hook failed",
        "posttooluse hook failed",
        "the request failed (econnrefused)",
        "(disable recaps in /config)",
    ];
    if FOOTER_PATTERNS.iter().any(|pat| lower.contains(pat)) {
        return true;
    }
    if (lower.starts_with("• ran ") || lower.starts_with("● ran ") || lower.starts_with("ran "))
        && lower.contains("hook")
    {
        return true;
    }
    false
}

fn is_soft_status(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if lower.starts_with("waiting for ") {
        return true;
    }
    let spinner_prefix = line.starts_with("* ")
        || line.starts_with("✻ ")
        || line.starts_with("✽ ")
        || line.starts_with("✶ ")
        || line.starts_with("✳ ")
        || line.starts_with("✢ ");
    spinner_prefix && (lower.contains(" for ") || lower.contains("done "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_scans_coalesce_bursts_without_postponing_the_next_scan() {
        let mut previews = TerminalPreviews::default();
        let now = Instant::now();
        assert!(previews.scan_due(now));
        for ms in 1..500 {
            assert!(!previews.scan_due(now + Duration::from_millis(ms)));
        }
        assert!(previews.scan_due(now + Duration::from_millis(500)));
    }

    #[test]
    fn extracts_claude_code_response_past_hooks_and_footer() {
        let screen = "\
• Ran 4 stop hooks
  ⎿  Stop hook failed
     the request failed (ECONNREFUSED)

  Beta v20261205.1 is published and verified. It's built from c78e6b1, the current main.

  Only installs on the beta channel are offered it. To make it the stable release, run just release-promote 20261205.1, or ask me to.

• Ran 4 stop hooks
  ⎿  Stop hook failed
     the request failed (ECONNREFUSED)

* Brewed for 3m 42s · done 10:52 AM
                                         ✓ Update installed · Restart to update
────────────────────────────────────────────────────────────────────────────────
>
────────────────────────────────────────────────────────────────────────────────
  ▸▸ auto mode on (shift+tab to cycle) · ↓ to manage     ctx: 31%  42%  $1.12
";
        let preview = extract_terminal_preview(screen);
        assert_eq!(
            preview.as_deref(),
            Some(
                "Only installs on the beta channel are offered it. To make it the stable release, run just release-promote 20261205.1, or ask me to."
            )
        );
    }

    #[test]
    fn falls_back_to_working_status_when_no_prose_exists() {
        let screen = "\
* Waiting for 2 background agents to finish
──────────────────────────────────────────────
>
▸▸ bypass permissions on (shift+tab to cycle)
";
        assert_eq!(
            extract_terminal_preview(screen).as_deref(),
            Some("* Waiting for 2 background agents to finish")
        );
    }

    #[test]
    fn strips_ansi_escapes_and_merges_wrapped_lines() {
        let screen = "\x1b[32mThe release build passed all checks\x1b[0m\n\x1b[1mand artifacts are uploaded.\x1b[0m\n───────\n> \n";
        assert_eq!(
            extract_terminal_preview(screen).as_deref(),
            Some("The release build passed all checks and artifacts are uploaded.")
        );
    }
}
