//! `chat`: the native views of `herdr-acp` chats over their panes.
use super::{Args, ChatRailCommand, ChatReviewCommand, CliError, Switch, duration, unknown};
use sheprd_chat_protocol::{
    Once, OnceContext, disk_watch,
    load_watch::{self, Metric},
};
use std::ffi::OsString;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkSelector {
    Current,
    Pane(String),
    Thread(sheprd_chat_protocol::thread::ThreadId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatCommand {
    Inbox {
        pane: Option<String>,
        action: Option<sheprd_chat_protocol::inbox::Action>,
        until_ms: Option<u64>,
    },
    /// The window's chat panes and how each shows.
    Status,
    Link(LinkSelector),
    /// Open a tab running a chat with `agent`, else the caller's own
    /// chat's agent with that chat's settings.
    New {
        agent: Option<sheprd_chat_protocol::Agent>,
        /// The pane whose workspace and folder it starts in, else the caller's.
        pane: Option<String>,
        /// A model for this chat alone, by id or display name.
        model: Option<String>,
        /// A brief it starts with, as another agent's first prompt.
        brief: Option<BriefSource>,
        no_push: bool,
    },
    NewSpace {
        agent: Option<sheprd_chat_protocol::Agent>,
        label: String,
        /// A model for this chat alone, by id or display name.
        model: Option<String>,
        brief: Option<BriefSource>,
        no_push: bool,
        /// The host to create the space on, by ID or label; absent, the
        /// caller's.
        host: Option<String>,
    },
    /// Tell a chat the caller's chat started something more.
    Message {
        /// The pane it runs in, or its endpoint id.
        pane: String,
        text: BriefSource,
    },
    /// Send the caller's own chat a prompt another agent or model answers,
    /// after which the chat goes back to its own.
    Once {
        once: Once,
        text: BriefSource,
    },
    Fork {
        pane: Option<String>,
        entry: u64,
    },
    /// List the earlier sessions of a project a chat can continue, or
    /// continue one, by its session id, in a new chat tab.
    Resume {
        /// The pane whose folder names the project and whose workspace the
        /// chat opens in, else the caller's.
        pane: Option<String>,
        /// The project's folder, else the pane's, else the caller's own.
        cwd: Option<String>,
        /// The session to continue; none lists them.
        session: Option<String>,
        search: Option<String>,
        /// List every project's sessions.
        all: bool,
        closed: bool,
    },
    /// Move a pane's terminal agent into a chat there.
    Convert {
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// The person's text shortcuts, which every chat's composer offers.
    Shortcuts,
    Commands {
        pane: Option<String>,
    },
    /// The roles an agent can act in, or switch a chat to one.
    Role {
        pane: Option<String>,
        /// Its id or name, or `none`.
        role: Option<String>,
    },
    /// The agent's previous prompt suggestions in this chat.
    Suggestions {
        pane: Option<String>,
    },
    /// Star or unstar a pane's agent.
    Favorite {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// Turn Auto on or off in a pane's chat.
    Auto {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// Alert once a pane's agent finishes, or cancel that.
    Alert {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// Read the time limit of a pane's chat, or set or shorten it.
    Timer {
        seconds: Option<u32>,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// Mark a pane's agent unread (`On`) or read (`Off`).
    Unread {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// The pull requests the caller's chat lists in its rail, as the agent
    /// of that chat.
    PullRequests(ChatPrCommand),
    /// What the caller's chat watches to wake its agent, as the agent of
    /// that chat.
    Watch(ChatWatchCommand),
    /// Agent-authored panels in the caller's chat right sidebar.
    Rail(ChatRailCommand),
    /// Worktree-scoped agent review reports merged into Review issues.
    Review(ChatReviewCommand),
    /// Open voice mode over a pane's chat (`On`), or end it (`Off`).
    Voice {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// Show the chat view over a pane (`On`), or its terminal (`Off`).
    View {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// List a chat's available ACP agents and models, or switch its agent
    /// and/or model.
    Switch {
        agent: Option<sheprd_chat_protocol::Agent>,
        model: Option<String>,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
}

/// Where `chat new` reads its brief from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BriefSource {
    /// `--prompt TEXT`.
    Text(String),
    /// `--prompt-file PATH`; `-` is standard input.
    File(OsString),
}

/// `--prompt` or `--prompt-file`, at most one of them.
fn brief(args: &mut Args) -> Result<Option<BriefSource>, CliError> {
    let text = args.text_option("--prompt")?;
    let file = args.option("--prompt-file")?;
    match (text, file) {
        (Some(_), Some(_)) => Err(CliError::Conflicting("--prompt", "--prompt-file")),
        (Some(text), None) => Ok(Some(BriefSource::Text(text))),
        (None, Some(file)) => Ok(Some(BriefSource::File(file))),
        (None, None) => Ok(None),
    }
}

/// `chat watch`: what wakes the caller's chat's agent on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatWatchCommand {
    List,
    /// Watch the pull request at `url`; `each` also wakes the agent for
    /// every check that passes.
    PullRequest {
        url: String,
        each: bool,
    },
    /// Wake the agent once use of `metric` averages under `below` percent
    /// over `seconds`.
    Load {
        metric: Metric,
        below: u8,
        seconds: u32,
    },
    /// Stop watching the pull request at `url`, or everything.
    Stop {
        url: Option<String>,
    },
    /// Stop waiting for the CPU or memory.
    StopLoad(Metric),
    /// Wake the agent once `free_gb` gigabytes are free where it works.
    Disk {
        free_gb: u32,
    },
    /// Stop waiting for disk space.
    StopDisk,
}

/// `chat pr`: read or add to the pull requests the caller's chat lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatPrCommand {
    List,
    /// Add the pull request at `url`, one the chat did not see `gh` change.
    Add {
        url: String,
    },
    /// Print what was written on the pull request at `url` by those the
    /// project trusts, or by everyone else when `outside`.
    Comments {
        url: String,
        outside: bool,
    },
}

pub(super) fn chat(args: &mut Args) -> Result<ChatCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(ChatCommand::Status);
    };
    let switch = match verb.to_str() {
        Some("status" | "list") => return Ok(ChatCommand::Status),
        Some("push") => {
            use sheprd_chat_protocol::inbox::Action;
            let pane = args.text_option("--pane")?;
            let action = match args.optional_text()?.as_deref() {
                None => None,
                Some("on") => Some(Action::UnmutePush),
                Some("off") => Some(Action::MutePush),
                _ => return Err(CliError::InvalidValue("chat push")),
            };
            return Ok(ChatCommand::Inbox {
                pane,
                action,
                until_ms: None,
            });
        }
        Some("inbox") => {
            use sheprd_chat_protocol::inbox::Action;
            let pane = args.text_option("--pane")?;
            let until_ms = args
                .text_option("--until-ms")?
                .map(|v| {
                    v.parse::<u64>()
                        .map_err(|_| CliError::InvalidValue("--until-ms"))
                })
                .transpose()?;
            let action = match args.optional_text()?.as_deref() {
                None => None,
                Some("settle") => Some(Action::Settle),
                Some("snooze") => Some(Action::Snooze),
                Some("wake" | "reopen") => Some(Action::Wake),
                Some("undo") => Some(Action::Undo),
                Some("cancel") => Some(Action::Cancel),
                Some("failover") => {
                    let agent = args
                        .optional_text()?
                        .ok_or(CliError::InvalidValue("AGENT"))?
                        .to_ascii_lowercase()
                        .parse()
                        .map_err(|_| CliError::InvalidValue("AGENT"))?;
                    Some(Action::RequestFailover(agent))
                }
                _ => return Err(CliError::InvalidValue("chat inbox")),
            };
            if (action == Some(Action::Snooze)) != until_ms.is_some() {
                return Err(CliError::InvalidValue("--until-ms"));
            }
            return Ok(ChatCommand::Inbox {
                pane,
                action,
                until_ms,
            });
        }
        Some("shortcuts") => return Ok(ChatCommand::Shortcuts),
        Some("link") => {
            let pane = args.text_option("--pane")?;
            let thread = args.text_option("--thread")?;
            return Ok(ChatCommand::Link(match (pane, thread) {
                (Some(_), Some(_)) => return Err(CliError::Conflicting("--pane", "--thread")),
                (None, Some(id)) => LinkSelector::Thread(
                    id.parse().map_err(|_| CliError::InvalidValue("--thread"))?,
                ),
                (Some(pane), None) => LinkSelector::Pane(pane),
                (None, None) => LinkSelector::Current,
            }));
        }
        Some("commands") => {
            return Ok(ChatCommand::Commands {
                pane: args.text_option("--pane")?,
            });
        }
        Some("role") => {
            let pane = args.text_option("--pane")?;
            return Ok(ChatCommand::Role {
                pane,
                role: args.optional_text()?,
            });
        }
        Some("suggestions") => {
            return Ok(ChatCommand::Suggestions {
                pane: args.text_option("--pane")?,
            });
        }
        Some("pr") => return pull_requests(args).map(ChatCommand::PullRequests),
        Some("watch") => return watch(args).map(ChatCommand::Watch),
        Some("rail") => return super::rail::rail(args).map(ChatCommand::Rail),
        Some("review") => return super::chat_review::review(args).map(ChatCommand::Review),
        Some("new") => {
            let pane = args.text_option("--pane")?;
            let space = args.text_option("--new-space")?;
            let host = args.text_option("--host")?;
            let no_push = args.flag("--no-push");
            let model = args.text_option("--model")?;
            let brief = brief(args)?;
            if no_push && brief.is_none() {
                return Err(CliError::MissingArgument {
                    command: "chat new --no-push",
                    what: "--prompt or --prompt-file",
                });
            }
            let agent = args
                .optional_text()?
                .map(|agent| agent.parse())
                .transpose()
                .map_err(|_| CliError::InvalidValue("AGENT"))?;
            if let Some(label) = space {
                if pane.is_some() {
                    return Err(CliError::Conflicting("--pane", "--new-space"));
                }
                return Ok(ChatCommand::NewSpace {
                    agent,
                    label,
                    model,
                    brief,
                    no_push,
                    host,
                });
            }
            if host.is_some() {
                return Err(CliError::MissingArgument {
                    command: "chat new --host",
                    what: "--new-space",
                });
            }
            return Ok(ChatCommand::New {
                agent,
                pane,
                model,
                brief,
                no_push,
            });
        }
        Some("message") => {
            let missing = |what| CliError::MissingArgument {
                command: "chat message",
                what,
            };
            let pane = args.text_option("--pane")?.ok_or(missing("--pane ID"))?;
            let text = brief(args)?.ok_or(missing("--prompt or --prompt-file"))?;
            return Ok(ChatCommand::Message { pane, text });
        }
        Some("once") => return once(args),
        Some("fork") => {
            let pane = args.text_option("--pane")?;
            let entry = args
                .optional_text()?
                .ok_or(CliError::MissingArgument {
                    command: "chat fork",
                    what: "PROMPT_ENTRY",
                })?
                .parse()
                .map_err(|_| CliError::InvalidValue("PROMPT_ENTRY"))?;
            return Ok(ChatCommand::Fork { pane, entry });
        }
        Some("resume") => {
            let pane = args.text_option("--pane")?;
            let cwd = args.text_option("--cwd")?;
            let all = args.flag("--all");
            let closed = args.flag("--closed");
            let search = args.text_option("--search")?;
            let session = args.optional_text()?;
            if let Some(text) = &search {
                if text.trim().is_empty() || text.len() > 1024 {
                    return Err(CliError::InvalidValue("--search"));
                }
                if session.is_some() {
                    return Err(CliError::Conflicting("--search", "SESSION"));
                }
            }
            if closed && session.is_some() {
                return Err(CliError::Conflicting("--closed", "SESSION"));
            }
            if all && (cwd.is_some() || session.is_some()) {
                return Err(CliError::Conflicting(
                    "--all",
                    if cwd.is_some() { "--cwd" } else { "SESSION" },
                ));
            }
            return Ok(ChatCommand::Resume {
                pane,
                cwd,
                session,
                search,
                all,
                closed,
            });
        }
        Some("favorite") => {
            let (switch, pane) = pane_switch(args, "chat favorite")?;
            return Ok(ChatCommand::Favorite { switch, pane });
        }
        Some("auto") => {
            let (switch, pane) = pane_switch(args, "chat auto")?;
            return Ok(ChatCommand::Auto { switch, pane });
        }
        Some("alert") => {
            let (switch, pane) = pane_switch(args, "chat alert")?;
            return Ok(ChatCommand::Alert { switch, pane });
        }
        Some("timer") => {
            // The pane first, as it may come before the time.
            let pane = args.text_option("--pane")?;
            let time = |word: OsString| {
                word.to_str()
                    .and_then(sheprd_chat_protocol::time_limit::parse)
                    .ok_or(CliError::InvalidValue("TIME"))
            };
            let seconds = args.verb().map(time).transpose()?;
            return Ok(ChatCommand::Timer { seconds, pane });
        }
        Some("unread") => {
            let (switch, pane) = pane_switch(args, "chat unread")?;
            return Ok(ChatCommand::Unread { switch, pane });
        }
        Some("voice") => {
            let (switch, pane) = pane_switch(args, "chat voice")?;
            return Ok(ChatCommand::Voice { switch, pane });
        }
        Some("convert") => {
            return Ok(ChatCommand::Convert {
                pane: args.text_option("--pane")?,
            });
        }
        Some("switch") => {
            let pane = args.text_option("--pane")?;
            let model = args.text_option("--model")?;
            if let Some(model) = &model
                && !crate::control::protocol::chat::valid_model(model)
            {
                return Err(CliError::InvalidValue("MODEL"));
            }
            let agent = args
                .optional_text()?
                .map(|agent| agent.to_ascii_lowercase().parse())
                .transpose()
                .map_err(|_| CliError::InvalidValue("AGENT"))?;
            return Ok(ChatCommand::Switch { agent, model, pane });
        }
        Some("show") => Switch::On,
        Some("hide") => Switch::Off,
        Some("toggle") => Switch::Toggle,
        _ => return Err(unknown("chat", verb)),
    };
    Ok(ChatCommand::View {
        switch,
        pane: args.text_option("--pane")?,
    })
}

/// `chat once [AGENT] [--model MODEL] [--context prompt|short|full]`, with the
/// prompt. It names an agent, a model, or both.
fn once(args: &mut Args) -> Result<ChatCommand, CliError> {
    let missing = |what| CliError::MissingArgument {
        command: "chat once",
        what,
    };
    let model = args.text_option("--model")?;
    let context = args
        .text_option("--context")?
        .map(|word| OnceContext::parse(&word).ok_or(CliError::InvalidValue("--context")))
        .transpose()?
        .unwrap_or_default();
    let text = brief(args)?.ok_or(missing("--prompt or --prompt-file"))?;
    let agent = args
        .optional_text()?
        .map(|agent| agent.to_ascii_lowercase().parse())
        .transpose()
        .map_err(|_| CliError::InvalidValue("AGENT"))?;
    let once = Once {
        agent,
        model: model.map(|model| model.trim().to_owned()),
        context,
    };
    if once.agent.is_none() && once.model.is_none() {
        return Err(missing("AGENT or --model MODEL"));
    }
    if !once.is_valid() {
        return Err(CliError::InvalidValue("MODEL"));
    }
    Ok(ChatCommand::Once { once, text })
}

/// `[on|off|toggle] [--pane ID]`, in either order, toggling unless told.
fn pane_switch(
    args: &mut Args,
    command: &'static str,
) -> Result<(Switch, Option<String>), CliError> {
    // The pane first, as it may come before the switch.
    let pane = args.text_option("--pane")?;
    let switch = match args.verb() {
        None => Switch::Toggle,
        Some(word) => match word.to_str() {
            Some("on") => Switch::On,
            Some("off") => Switch::Off,
            Some("toggle") => Switch::Toggle,
            _ => return Err(unknown(command, word)),
        },
    };
    Ok((switch, pane))
}

fn pull_requests(args: &mut Args) -> Result<ChatPrCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(ChatPrCommand::List);
    };
    let url = |args: &mut Args| {
        let url = args.required_text("a pull request URL")?;
        // Refused here, before anything reaches the chat or GitHub.
        sheprd_chat_protocol::PullRequest::parse(url.trim())
            .map(|_| url)
            .ok_or(CliError::InvalidValue("URL"))
    };
    match verb.to_str() {
        Some("list") => Ok(ChatPrCommand::List),
        Some("add") => Ok(ChatPrCommand::Add { url: url(args)? }),
        Some("comments") => {
            let outside = args.flag("--outside");
            Ok(ChatPrCommand::Comments {
                url: url(args)?,
                outside,
            })
        }
        _ => Err(unknown("chat pr", verb)),
    }
}

fn watch(args: &mut Args) -> Result<ChatWatchCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(ChatWatchCommand::List);
    };
    if let Some(metric) = verb.to_str().and_then(Metric::from_id) {
        return watch_load(args, metric);
    }
    // Refused here, before anything reaches the chat.
    let valid = |url: &str| {
        sheprd_chat_protocol::PullRequest::parse(url.trim())
            .map(|_| ())
            .ok_or(CliError::InvalidValue("URL"))
    };
    match verb.to_str() {
        Some("list") => Ok(ChatWatchCommand::List),
        Some("pr") => {
            let each = args.flag("--each");
            let url = args.required_text("a pull request URL")?;
            valid(&url)?;
            Ok(ChatWatchCommand::PullRequest { url, each })
        }
        Some("disk") => {
            let size = args
                .text_option("--free")?
                .ok_or(CliError::MissingArgument {
                    command: "chat watch disk",
                    what: "--free SIZE",
                })?;
            let free_gb = gigabytes(&size)
                .filter(|size| disk_watch::FREE_GB.contains(size))
                .ok_or(CliError::InvalidValue("--free (such as 50GB or 1TB)"))?;
            Ok(ChatWatchCommand::Disk { free_gb })
        }
        Some("stop") => {
            let url = args.optional_text()?;
            if url.as_deref() == Some("disk") {
                return Ok(ChatWatchCommand::StopDisk);
            }
            if let Some(metric) = url.as_deref().and_then(Metric::from_id) {
                return Ok(ChatWatchCommand::StopLoad(metric));
            }
            if let Some(url) = &url {
                valid(url)?;
            }
            Ok(ChatWatchCommand::Stop { url })
        }
        _ => Err(unknown("chat watch", verb)),
    }
}

/// `--below PERCENT [--for DURATION]`, for the CPU or memory.
fn watch_load(args: &mut Args, metric: Metric) -> Result<ChatWatchCommand, CliError> {
    let below = args
        .number("--below", load_watch::BELOW)?
        .ok_or(CliError::MissingArgument {
            command: match metric {
                Metric::Cpu => "chat watch cpu",
                Metric::Memory => "chat watch memory",
            },
            what: "--below PERCENT",
        })?;
    let seconds = args
        .text_option("--for")?
        .map(|text| {
            duration(&text)
                .and_then(|seconds| u32::try_from(seconds).ok())
                .filter(|seconds| load_watch::SECONDS.contains(seconds))
                .ok_or(CliError::InvalidValue("--for (10s to 1h)"))
        })
        .transpose()?
        .unwrap_or(load_watch::DEFAULT_SECONDS);
    Ok(ChatWatchCommand::Load {
        metric,
        below,
        seconds,
    })
}

/// A size in whole gigabytes or terabytes, `50GB` or `1TB`, as gigabytes.
fn gigabytes(text: &str) -> Option<u32> {
    let (number, unit) = text.split_at(text.find(|c: char| !c.is_ascii_digit())?);
    let number: u32 = number.parse().ok()?;
    match unit.to_ascii_uppercase().as_str() {
        "GB" => Some(number),
        "TB" => number.checked_mul(1000),
        _ => None,
    }
}
