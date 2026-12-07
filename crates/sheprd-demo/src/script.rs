//! What a demo terminal pretends to run, and the screen it draws: an agent
//! working through a task step by step, or a shell running something. The
//! clock advances each one; nothing runs.

use serde_json::{Value, json};

/// How an agent's turn ends once its steps are done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    /// It finished and waits to be read.
    Done,
    /// It stops to ask for permission, until someone answers.
    Permission,
    /// It goes quiet, ready for the next prompt.
    Idle,
    /// It exited with an error.
    Failed,
}

/// Where an agent is in its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Working,
    Ended(Ending),
}

/// An agent: one task done step by step, then an ending.
#[derive(Clone, Debug)]
pub(crate) struct Agent {
    /// The name it reports itself by, as OSC 7501's `app` (`claude`).
    pub(crate) app: String,
    /// What its own screen calls it.
    pub(crate) title: String,
    pub(crate) model: &'static str,
    pub(crate) task: String,
    pub(crate) steps: Vec<String>,
    /// Steps shown so far.
    pub(crate) shown: usize,
    pub(crate) ending: Ending,
    pub(crate) phase: Phase,
    /// Clock ticks since the phase began.
    pub(crate) ticks: u32,
    /// Ticks each step takes.
    pub(crate) pace: u32,
}

impl Agent {
    pub(crate) fn new(
        app: impl Into<String>,
        title: impl Into<String>,
        model: &'static str,
        task: &str,
        steps: &[&str],
        ending: Ending,
    ) -> Self {
        Self {
            app: app.into(),
            title: title.into(),
            model,
            task: task.to_owned(),
            steps: steps.iter().map(|step| (*step).to_owned()).collect(),
            shown: 0,
            ending,
            phase: Phase::Working,
            ticks: 0,
            pace: 6,
        }
    }

    /// Starts at `shown` steps in, so agents begun together look apart.
    pub(crate) fn at(mut self, shown: usize, pace: u32) -> Self {
        self.shown = shown.min(self.steps.len());
        self.pace = pace.max(1);
        self
    }

    /// Starts already ended, as an agent that was done before the demo began.
    pub(crate) fn ended(mut self) -> Self {
        self.shown = self.steps.len();
        self.phase = Phase::Ended(self.ending);
        self
    }

    /// One clock tick; true when the status it reports changed.
    pub(crate) fn tick(&mut self) -> Changed {
        self.ticks = self.ticks.saturating_add(1);
        match self.phase {
            Phase::Working if self.ticks >= self.pace => {
                self.ticks = 0;
                if self.shown < self.steps.len() {
                    self.shown += 1;
                    Changed::Screen
                } else {
                    self.phase = Phase::Ended(self.ending);
                    Changed::Status
                }
            }
            Phase::Working => Changed::Screen,
            // A finished or idle agent picks its work back up after a while,
            // so the demo keeps moving; one asking for permission waits.
            Phase::Ended(Ending::Done | Ending::Idle) if self.ticks >= 80 => {
                self.restart(None);
                Changed::Status
            }
            Phase::Ended(_) => Changed::Nothing,
        }
    }

    /// A new turn: `prompt` when someone sent one, else the same task again.
    pub(crate) fn restart(&mut self, prompt: Option<&str>) {
        if let Some(prompt) = prompt {
            self.task = prompt.to_owned();
        }
        self.shown = 0;
        self.ticks = 0;
        self.phase = Phase::Working;
    }

    /// Forces the agent into `state` immediately (for `sheprd demo set`).
    pub(crate) fn set_state(&mut self, state: crate::spec::AgentState) {
        self.ticks = 0;
        match state {
            crate::spec::AgentState::Working => {
                self.phase = Phase::Working;
                if self.shown >= self.steps.len() {
                    self.shown = 0;
                }
            }
            crate::spec::AgentState::Blocked => {
                self.ending = Ending::Permission;
                self.shown = self.steps.len();
                self.phase = Phase::Ended(Ending::Permission);
            }
            crate::spec::AgentState::Done => {
                self.ending = Ending::Done;
                self.shown = self.steps.len();
                self.phase = Phase::Ended(Ending::Done);
            }
            crate::spec::AgentState::Idle => {
                self.ending = Ending::Idle;
                self.shown = self.steps.len();
                self.phase = Phase::Ended(Ending::Idle);
            }
            crate::spec::AgentState::Failed => {
                self.ending = Ending::Failed;
                self.shown = self.steps.len();
                self.phase = Phase::Ended(Ending::Failed);
            }
        }
    }

    /// The status record herdr-core keeps from the agent's last report.
    pub(crate) fn status(&self) -> Value {
        let (state, kind, msg) = match self.phase {
            Phase::Working => ("working", None, self.current()),
            Phase::Ended(Ending::Done) => ("done", None, "Finished".to_owned()),
            Phase::Ended(Ending::Idle) => ("idle", None, String::new()),
            Phase::Ended(Ending::Failed) => ("failed", None, "Command failed (exit 1)".to_owned()),
            Phase::Ended(Ending::Permission) => (
                "blocked",
                Some("permission"),
                format!("Allow {}?", self.current()),
            ),
        };
        let mut status = json!({"app": self.app, "state": state, "msg": msg, "title": self.task});
        if let Some(kind) = kind {
            status["kind"] = json!(kind);
        }
        status
    }

    /// The step under way, or the last one shown.
    fn current(&self) -> String {
        let index = if self.phase == Phase::Working {
            self.shown
        } else {
            self.shown.saturating_sub(1)
        };
        self.steps
            .get(index)
            .or_else(|| self.steps.last())
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn lines(&self, cwd: &str) -> Vec<Line> {
        let mut lines = vec![
            Line::new(
                Style::Accent,
                format!(" * {} · {} · {cwd}", self.title, self.model),
            ),
            Line::rule(),
            Line::new(Style::Bold, format!(" > {}", self.task)),
            Line::blank(),
        ];
        for step in &self.steps[..self.shown] {
            lines.push(Line::new(Style::Plain, format!(" ● {step}")));
        }
        match self.phase {
            Phase::Working => {
                let spinner = ['|', '/', '-', '\\'][(self.ticks % 4) as usize];
                lines.push(Line::blank());
                lines.push(Line::new(
                    Style::Accent,
                    format!(" {spinner} {}… (esc to interrupt)", self.current()),
                ));
            }
            Phase::Ended(Ending::Done) => {
                lines.push(Line::blank());
                lines.push(Line::new(Style::Good, " Done. All checks pass.".to_owned()));
            }
            Phase::Ended(Ending::Idle) => {}
            Phase::Ended(Ending::Failed) => {
                lines.push(Line::blank());
                lines.push(Line::new(
                    Style::Warn,
                    " Failed: test suite exited with status 1.".to_owned(),
                ));
            }
            Phase::Ended(Ending::Permission) => {
                lines.push(Line::blank());
                lines.push(Line::new(
                    Style::Warn,
                    format!(" Allow {}?", self.current()),
                ));
                lines.push(Line::new(Style::Plain, "   1. Yes".to_owned()));
                lines.push(Line::new(
                    Style::Plain,
                    "   2. Yes, and don't ask again".to_owned(),
                ));
                lines.push(Line::new(
                    Style::Plain,
                    "   3. No, tell it what to do".to_owned(),
                ));
            }
        }
        lines
    }
}

/// What a tick changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Changed {
    Nothing,
    Screen,
    Status,
}

/// A shell showing a command's output scroll by, then its prompt.
#[derive(Clone, Debug)]
pub(crate) struct Shell {
    pub(crate) command: String,
    pub(crate) output: Vec<String>,
    /// Output lines shown so far; the output repeats once it ends.
    pub(crate) shown: usize,
    /// What the person typed since the prompt, echoed.
    pub(crate) typed: String,
}

impl Shell {
    pub(crate) fn new(command: &str, output: &[&str]) -> Self {
        Self {
            command: command.to_owned(),
            output: output.iter().map(|line| (*line).to_owned()).collect(),
            shown: 0,
            typed: String::new(),
        }
    }

    pub(crate) fn tick(&mut self) -> Changed {
        if self.output.is_empty() {
            return Changed::Nothing;
        }
        self.shown = if self.shown >= self.output.len() {
            0
        } else {
            self.shown + 1
        };
        Changed::Screen
    }

    pub(crate) fn lines(&self, cwd: &str) -> Vec<Line> {
        let mut lines = Vec::new();
        if !self.command.is_empty() {
            lines.push(Line::new(
                Style::Accent,
                format!("{cwd} $ {}", self.command),
            ));
        }
        for line in &self.output[..self.shown.min(self.output.len())] {
            let style = if line.contains("FAILED") || line.contains("error") {
                Style::Warn
            } else if line.ends_with(" ok") || line.contains("passed") {
                Style::Good
            } else {
                Style::Plain
            };
            lines.push(Line::new(style, line.clone()));
        }
        if self.output.is_empty() || self.shown >= self.output.len() {
            lines.push(Line::new(Style::Accent, format!("{cwd} $ {}", self.typed)));
        }
        lines
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    Bold,
    Accent,
    Good,
    Warn,
    Dim,
}

impl Style {
    fn sgr(self) -> &'static str {
        match self {
            Self::Plain => "\x1b[0m",
            Self::Bold => "\x1b[0;1m",
            Self::Accent => "\x1b[0;36m",
            Self::Good => "\x1b[0;32m",
            Self::Warn => "\x1b[0;33m",
            Self::Dim => "\x1b[0;2m",
        }
    }
}

/// One line of a made-up screen, in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    style: Style,
    text: String,
}

impl Line {
    pub(crate) fn new(style: Style, text: String) -> Self {
        Self { style, text }
    }

    fn blank() -> Self {
        Self::new(Style::Plain, String::new())
    }

    fn rule() -> Self {
        Self::new(Style::Dim, "─".repeat(200))
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

/// A full repaint of `lines` at `cols` by `rows`: the newest lines that fit,
/// each cut to the width. Every character here is one cell wide.
pub(crate) fn paint(lines: &[Line], cols: u16, rows: u16) -> Vec<u8> {
    let rows = usize::from(rows.max(1));
    let cols = usize::from(cols.max(1));
    let start = lines.len().saturating_sub(rows);
    let mut out = String::from("\x1b[?25l\x1b[H\x1b[2J");
    for (index, line) in lines[start..].iter().enumerate() {
        if index > 0 {
            out.push_str("\r\n");
        }
        out.push_str(line.style.sgr());
        out.extend(line.text.chars().take(cols));
    }
    out.push_str("\x1b[0m");
    out.into_bytes()
}

/// The screen as plain text, as `terminal.read` answers.
pub(crate) fn text(lines: &[Line], cols: u16) -> String {
    lines
        .iter()
        .map(|line| {
            line.text()
                .chars()
                .take(usize::from(cols))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
