//! A right-sidebar panel from command-line flags. Parts show in the order
//! they are given, and neighbours of one kind share a component: two
//! `--row`s are one table, two `--button`s one row of buttons.

use crate::cli::{CliError, args::Args};
use serde::{
    Deserialize,
    de::{IntoDeserializer, value::StrDeserializer},
};
use sheprd_chat_protocol::{
    RailAction, RailBadge, RailButton, RailCheckItem, RailComponent, RailKvRow, RailListItem,
    RailLogLine, RailPanel, RailProgress, RailTone, RailWhen, rail::MAX_ACTIONS,
};

/// The flags that each add to the body, in the order given.
const BODY: [&str; 10] = [
    "--text",
    "--callout",
    "--progress",
    "--row",
    "--item",
    "--todo",
    "--done",
    "--log",
    "--button",
    "--when",
];

/// The panel flags of one command, read before its id is.
pub(super) struct Parts {
    title: Option<String>,
    badge: Option<String>,
    pinned: bool,
    body: Vec<(&'static str, String)>,
}

impl Parts {
    pub(super) fn take(args: &mut Args) -> Result<Self, CliError> {
        Ok(Self {
            title: args.text_option("--title")?,
            badge: args.text_option("--badge")?,
            pinned: args.flag("--pinned"),
            body: args.ordered_options(&BODY)?,
        })
    }

    /// Fails when a panel flag was given with `other`, which takes none.
    /// The `--title` given, taken out, for a command that titles something
    /// other than a built panel.
    pub(super) fn take_title(&mut self) -> Option<String> {
        self.title.take()
    }

    pub(super) fn refuse(&self, other: &'static str) -> Result<(), CliError> {
        let flag = if self.title.is_some() {
            Some("--title")
        } else if self.badge.is_some() {
            Some("--badge")
        } else if self.pinned {
            Some("--pinned")
        } else {
            self.body.first().map(|(flag, _)| *flag)
        };
        flag.map_or(Ok(()), |flag| Err(CliError::Conflicting(flag, other)))
    }

    pub(super) fn panel(self, id: String) -> Result<RailPanel, CliError> {
        let mut panel = RailPanel {
            id,
            title: self.title.ok_or(CliError::MissingArgument {
                command: "chat rail add ID",
                what: "--title TEXT",
            })?,
            icon: None,
            badge: self.badge.map(|badge| {
                let (tone, text) = toned(&badge);
                RailBadge { text, tone }
            }),
            pinned: self.pinned,
            below_header: None,
            body: Vec::new(),
        };
        for (flag, value) in self.body {
            add(&mut panel.body, flag, &value)?;
        }
        panel.validate().map_err(CliError::RailPanel)?;
        Ok(panel)
    }
}

fn add(body: &mut Vec<RailComponent>, flag: &'static str, value: &str) -> Result<(), CliError> {
    let invalid = || CliError::InvalidValue(flag);
    match flag {
        "--text" => {
            let (tone, text) = toned(value);
            body.push(RailComponent::Text {
                text,
                tone,
                bold: false,
                mono: false,
            });
        }
        "--callout" => {
            let (tone, text) = toned(value);
            body.push(RailComponent::Callout {
                tone,
                title: None,
                text,
            });
        }
        "--progress" => body.push(RailComponent::Progress(
            progress(value).ok_or_else(invalid)?,
        )),
        "--row" => {
            let (key, value) = value.split_once('=').ok_or_else(invalid)?;
            let row = RailKvRow {
                key: key.trim().to_owned(),
                value: value.trim().to_owned(),
                badge: None,
                copy: false,
                mono: false,
                url: None,
            };
            match body.last_mut() {
                Some(RailComponent::Kv { rows }) => rows.push(row),
                _ => body.push(RailComponent::Kv { rows: vec![row] }),
            }
        }
        "--item" => {
            let (tone, title) = toned(value);
            let item = RailListItem {
                title,
                dot: tone,
                subtitle: None,
                badge: None,
                value: None,
                spark: None,
                mono: false,
                action: None,
            };
            match body.last_mut() {
                Some(RailComponent::List { items, .. }) => items.push(item),
                _ => body.push(RailComponent::List {
                    id: None,
                    items: vec![item],
                }),
            }
        }
        "--todo" | "--done" => {
            let item = |at: usize| RailCheckItem {
                id: format!("item-{at}"),
                label: value.to_owned(),
                detail: None,
                checked: flag == "--done",
                interactive: false,
                badge: None,
            };
            match body.last_mut() {
                Some(RailComponent::Checklist { items, .. }) => items.push(item(items.len() + 1)),
                _ => body.push(RailComponent::Checklist {
                    id: None,
                    items: vec![item(1)],
                }),
            }
        }
        "--log" => {
            let (tone, text) = toned(value);
            let line = RailLogLine { text, tone };
            match body.last_mut() {
                Some(RailComponent::Log { lines }) => lines.push(line),
                _ => body.push(RailComponent::Log { lines: vec![line] }),
            }
        }
        "--button" => {
            let (label, action) = value.split_once('=').ok_or_else(invalid)?;
            let (tone, label) = toned(label);
            let button = RailButton {
                label,
                tone,
                action: action_of(action).ok_or_else(invalid)?,
                when: Vec::new(),
            };
            match body.last_mut() {
                Some(RailComponent::Actions { buttons }) if buttons.len() < MAX_ACTIONS => {
                    buttons.push(button);
                }
                _ => body.push(RailComponent::Actions {
                    buttons: vec![button],
                }),
            }
        }
        "--when" => {
            let Some(RailComponent::Actions { buttons }) = body.last_mut() else {
                return Err(CliError::InvalidValue(
                    "--when: it goes after the --button it is for",
                ));
            };
            let when = when(value).ok_or_else(invalid)?;
            if let Some(button) = buttons.last_mut() {
                button.when.push(when);
            }
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

/// `[TONE:]TEXT`. A first word that is no tone stays in the text.
fn toned(value: &str) -> (RailTone, String) {
    if let Some((name, text)) = value.split_once(':')
        && let Some(tone) = tone(name)
    {
        return (tone, text.trim().to_owned());
    }
    (RailTone::Normal, value.trim().to_owned())
}

fn tone(name: &str) -> Option<RailTone> {
    let name: StrDeserializer<'_, serde::de::value::Error> = name.into_deserializer();
    RailTone::deserialize(name).ok()
}

/// `[LABEL=]N[/MAX]`, N a percentage without MAX.
fn progress(value: &str) -> Option<RailProgress> {
    let (label, amount) = match value.rsplit_once('=') {
        Some((label, amount)) => (Some(label.trim().to_owned()), amount),
        None => (None, value),
    };
    let (done, max) = match amount.split_once('/') {
        Some((done, max)) => (done, max.trim().parse().ok()?),
        None => (amount.strip_suffix('%').unwrap_or(amount), 100),
    };
    let done: u64 = done.trim().parse().ok()?;
    (max > 0 && done <= max).then(|| RailProgress {
        label,
        value: Some(done),
        max,
        ..RailProgress::default()
    })
}

/// What a button does: `send:PROMPT`, `draft:PROMPT`, `copy:TEXT`,
/// `merge:PR_URL`, or an `https://` address to open.
fn action_of(value: &str) -> Option<RailAction> {
    let value = value.trim();
    let (kind, rest) = value.split_once(':')?;
    Some(match kind {
        "send" => RailAction::Send {
            prompt: rest.trim().to_owned(),
        },
        "draft" => RailAction::Draft {
            prompt: rest.trim().to_owned(),
        },
        "copy" => RailAction::Copy {
            text: rest.trim().to_owned(),
        },
        "merge" => RailAction::MergePullRequest {
            url: rest.trim().to_owned(),
        },
        "https" => RailAction::OpenUrl {
            url: value.to_owned(),
        },
        _ => return None,
    })
}

/// `CONDITION:PR_URL`, named as in panel JSON; `greptile_below:N:PR_URL`.
fn when(value: &str) -> Option<RailWhen> {
    let (kind, rest) = value.trim().split_once(':')?;
    let url = rest.to_owned();
    Some(match kind {
        "pr_ready" => RailWhen::PrReady { url },
        "pr_conflicts" => RailWhen::PrConflicts { url },
        "checks_failed" => RailWhen::ChecksFailed { url },
        "greptile_below" => {
            let (score, url) = rest.split_once(':')?;
            RailWhen::GreptileBelow {
                url: url.to_owned(),
                score: score.parse().ok()?,
            }
        }
        _ => return None,
    })
}
