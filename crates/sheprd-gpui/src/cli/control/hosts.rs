//! `pr`, `host`, `cloud`, `ports`, `security`, and `automation`.
use super::{Args, BatchCommand, CliError, ExecCommand, batch, exec, unknown};
use sheprd_control_protocol::protocol::hosts::{PortAction, QueueOp};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrCommand {
    Status,
    Checks,
    Comments,
    Description,
    Open,
    Create,
    Draft {
        draft: bool,
        url: Option<String>,
    },
    Quota,
    /// What this computer's programs asked of GitHub in the last hours.
    Calls {
        hours: usize,
    },
    /// Open the merge dialog, which the user confirms.
    Merge,
    /// Open the merge queue confirmation.
    Queue(QueueOp),
    /// Queue an asynchronous review of `url` (or the caller's branch's PR)
    /// on `service`, or on every enabled review service that offers reviews.
    Review {
        url: Option<String>,
        branch: Option<String>,
        service: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCommand {
    List,
    /// The SSH commands each feature ran on each host.
    Calls,
    /// The hosts the caller's worktree could move to, best first.
    Rank,
    Select(String),
    /// Mute or unmute a host by ID or label; absent, the caller's.
    Mute {
        host: Option<String>,
        muted: bool,
    },
    /// Pause or resume a saved device by ID or label.
    Pause {
        host: String,
        paused: bool,
    },
    /// Pause or resume every saved device carrying `tag`.
    PauseTag {
        tag: String,
        paused: bool,
    },
    /// Pause or resume every saved remote device (leaving Local connected).
    PauseAll {
        paused: bool,
    },
    /// Replace a host's tags; none clears them.
    Tag {
        id: String,
        tags: Vec<String>,
    },
    /// Ask to update Sheprd on a host by ID or label; absent, the caller's.
    Update(Option<String>),
    /// Ask to update Sheprd across every connected machine and this computer.
    UpdateAll,
    /// Open the window that sets up every other host like this computer.
    Setup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloudCommand {
    /// Saved cloud machines, read from this machine's settings.
    List,
    /// Open the settings that add one; creating a machine costs money, so
    /// the user chooses there.
    Add,
    /// Run the configured setup script on a saved machine again.
    Setup(String),
    /// Sandbox images, read from this machine's records.
    Images,
    /// Build the caller's repository's sandbox images, for one provider or
    /// every one that holds images.
    ImagesBuild(Option<String>),
    /// Machines handled in batches: destroying them, and following that.
    Batch(BatchCommand),
    /// One command on a saved machine.
    Exec(ExecCommand),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecurityCommand {
    List,
    /// Show an alert (`42`) or a private report (`GHSA-…`) of `repository`
    /// in the section, beside its list.
    Open {
        repository: String,
        item: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomationCommand {
    /// Open the approval of the script at `file` on `host` (an endpoint ID
    /// or label; absent, the caller's host). The user approves in the app.
    Approve {
        file: std::path::PathBuf,
        host: Option<String>,
    },
    /// Run an already-approved automation script with the window's active
    /// selection, explicit typed inputs, or the caller's pane.
    Run {
        file: std::path::PathBuf,
        trigger: Option<String>,
        host: Option<String>,
        selection: bool,
        input: Option<sheprd_automation::report::RunInput>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortsCommand {
    List,
    Forward(u16),
    Unforward(u16),
    Open(u16),
    /// Every port this computer's user listens on.
    All,
    /// Stop or pause (through the app's confirmation) or resume the
    /// processes listening on a port of this computer.
    Signal(u16, PortAction),
}

pub(super) fn pr(args: &mut Args) -> Result<PrCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(PrCommand::Status);
    };
    Ok(match verb.to_str() {
        Some("status") => PrCommand::Status,
        Some("checks") => PrCommand::Checks,
        Some("comments") => PrCommand::Comments,
        Some("description") => PrCommand::Description,
        Some("open") => PrCommand::Open,
        Some("create") => PrCommand::Create,
        Some("quota") => PrCommand::Quota,
        Some("calls") => PrCommand::Calls {
            hours: args.number("--hours", 1..=168)?.unwrap_or(1),
        },
        Some(verb @ ("draft" | "ready")) => PrCommand::Draft {
            draft: verb == "draft",
            url: args.optional_text()?,
        },
        Some("merge") => PrCommand::Merge,
        Some("queue") => {
            let Some(change) = args.verb() else {
                return Err(CliError::MissingArgument {
                    command: "pr queue",
                    what: "add|remove",
                });
            };
            PrCommand::Queue(match change.to_str() {
                Some("add") => QueueOp::Add,
                Some("remove") => QueueOp::Remove,
                _ => return Err(unknown("pr queue", change)),
            })
        }
        Some("review") => PrCommand::Review {
            branch: args.text_option("--branch")?,
            service: args.text_option("--service")?,
            url: args.optional_text()?,
        },
        // `pr greptile`, from before review services: the Greptile service.
        Some("greptile") => PrCommand::Review {
            branch: args.text_option("--branch")?,
            service: Some("greptile".to_owned()), // i18n: data
            url: args.optional_text()?,
        },
        _ => return Err(unknown("pr", verb)),
    })
}

pub(super) fn host(args: &mut Args) -> Result<HostCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(HostCommand::List);
    };
    Ok(match verb.to_str() {
        Some("list") => HostCommand::List,
        Some("calls") => HostCommand::Calls,
        Some("rank") => HostCommand::Rank,
        Some("select") => HostCommand::Select(args.required_text("HOST")?),
        Some(verb @ ("mute" | "unmute")) => HostCommand::Mute {
            host: args.optional_text()?,
            muted: verb == "mute",
        },
        Some(verb @ ("pause" | "resume")) => {
            let paused = verb == "pause";
            let all = args.flag("--all");
            let tag = args.text_option("--tag")?;
            if all {
                if tag.is_some() || args.optional_text()?.is_some() {
                    return Err(CliError::MissingArgument {
                        command: if paused { "host pause" } else { "host resume" },
                        what: "HOST, --tag TAG, or --all",
                    });
                }
                HostCommand::PauseAll { paused }
            } else if let Some(tag) = tag {
                HostCommand::PauseTag { tag, paused }
            } else {
                HostCommand::Pause {
                    host: args.required_text("HOST")?,
                    paused,
                }
            }
        }
        Some("tag") => HostCommand::Tag {
            id: args.required_text("HOST")?,
            tags: std::iter::from_fn(|| args.optional_text().transpose())
                .collect::<Result<_, _>>()?,
        },
        Some("update") => {
            let all = args.flag("--all");
            let host = args.optional_text()?;
            if all {
                if host.is_some() {
                    return Err(CliError::MissingArgument {
                        command: "host update",
                        what: "HOST or --all",
                    });
                }
                HostCommand::UpdateAll
            } else {
                HostCommand::Update(host)
            }
        }
        Some("setup") => HostCommand::Setup,
        _ => return Err(unknown("host", verb)),
    })
}

pub(super) fn security(args: &mut Args) -> Result<SecurityCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(SecurityCommand::List);
    };
    Ok(match verb.to_str() {
        Some("list") => SecurityCommand::List,
        Some("open") => SecurityCommand::Open {
            repository: args.required_text("REPOSITORY")?,
            item: args.required_text("ALERT|GHSA")?,
        },
        _ => return Err(unknown("security", verb)),
    })
}

pub(super) fn automation(args: &mut Args) -> Result<AutomationCommand, CliError> {
    let verb = args.verb().ok_or(CliError::MissingArgument {
        command: "automation",
        what: "approve|run",
    })?;
    Ok(match verb.to_str() {
        Some("approve") => AutomationCommand::Approve {
            host: args.text_option("--host")?,
            file: args.required("FILE")?.into(),
        },
        Some("run") => parse_automation_run(args)?,
        _ => return Err(unknown("automation", verb)),
    })
}

fn parse_automation_run(args: &mut Args) -> Result<AutomationCommand, CliError> {
    use sheprd_automation::report::{InputKind, ItemRef, RunInput};

    let trigger = args.text_option("--trigger")?;
    let host = args.text_option("--host")?;
    let selection = args.flag("--selection");

    let collect = |args: &mut Args, flag: &'static str| -> Result<Vec<String>, CliError> {
        args.options(flag)?
            .into_iter()
            .map(|value| value.into_string().map_err(CliError::InvalidEncoding))
            .collect()
    };

    let spaces = collect(args, "--space")?;
    let panes = collect(args, "--pane")?;
    let prs = collect(args, "--pr")?;
    let issues = collect(args, "--issue")?;
    let repos = collect(args, "--repo")?;
    let files = collect(args, "--file")?;

    let kinds = [
        (!spaces.is_empty(), InputKind::Space, spaces),
        (!panes.is_empty(), InputKind::Pane, panes),
        (!prs.is_empty(), InputKind::Pr, prs),
        (!issues.is_empty(), InputKind::Issue, issues),
        (!repos.is_empty(), InputKind::Repo, repos),
        (!files.is_empty(), InputKind::File, files),
    ];
    let active: Vec<(InputKind, Vec<String>)> = kinds
        .into_iter()
        .filter(|(present, _, _)| *present)
        .map(|(_, kind, vals)| (kind, vals))
        .collect();
    if active.len() > 1 || (selection && !active.is_empty()) {
        return Err(CliError::InvalidValue("--selection"));
    }
    let input = match active.into_iter().next() {
        Some((kind, vals)) => {
            let mut items = Vec::with_capacity(vals.len());
            for val in vals {
                let item = match kind {
                    InputKind::Space => {
                        if val.starts_with('/') || val.contains('/') {
                            ItemRef::Space {
                                id: None,
                                path: Some(val),
                                name: None,
                            }
                        } else {
                            ItemRef::Space {
                                id: Some(val),
                                path: None,
                                name: None,
                            }
                        }
                    }
                    InputKind::Pane => ItemRef::Pane { id: val },
                    InputKind::Pr => {
                        let (repo, num_str) = match val.split_once('#') {
                            Some((repo, num)) if !repo.is_empty() => (Some(repo.to_owned()), num),
                            Some((_, num)) => (None, num),
                            None => (None, val.as_str()),
                        };
                        let number = num_str
                            .parse::<u64>()
                            .ok()
                            .filter(|n| *n > 0)
                            .ok_or(CliError::InvalidValue("--pr"))?;
                        ItemRef::Pr {
                            repo,
                            number: Some(number),
                            pane: None,
                        }
                    }
                    InputKind::Issue => {
                        let (repo, num_str) = match val.split_once('#') {
                            Some((repo, num)) if !repo.is_empty() => (Some(repo.to_owned()), num),
                            Some((_, num)) => (None, num),
                            None => (None, val.as_str()),
                        };
                        let number = num_str
                            .parse::<u64>()
                            .ok()
                            .filter(|n| *n > 0)
                            .ok_or(CliError::InvalidValue("--issue"))?;
                        ItemRef::Issue { repo, number }
                    }
                    InputKind::Repo => ItemRef::Repo { path: val },
                    InputKind::File => ItemRef::File { path: val },
                };
                items.push(item);
            }
            Some(RunInput::new(kind, items))
        }
        None => None,
    };
    let file = args.required("FILE")?.into();
    Ok(AutomationCommand::Run {
        file,
        trigger,
        host,
        selection,
        input,
    })
}

pub(super) fn cloud(args: &mut Args) -> Result<CloudCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(CloudCommand::List);
    };
    if let Some(Some(command)) = verb
        .to_str()
        .map(|verb| batch::parse(verb, args))
        .transpose()?
    {
        return Ok(CloudCommand::Batch(command));
    }
    Ok(match verb.to_str() {
        Some("list") => CloudCommand::List,
        Some("add") => CloudCommand::Add,
        Some("setup") => CloudCommand::Setup(args.required_text("ID")?),
        Some("images") => match args.verb() {
            None => CloudCommand::Images,
            Some(verb) => match verb.to_str() {
                Some("list") => CloudCommand::Images,
                Some("build") => CloudCommand::ImagesBuild(args.optional_text()?),
                _ => return Err(unknown("cloud images", verb)),
            },
        },
        Some("exec") => CloudCommand::Exec(exec::parse(args)?),
        _ => return Err(unknown("cloud", verb)),
    })
}

fn port(args: &mut Args) -> Result<u16, CliError> {
    args.required_text("PORT")?
        .parse()
        .ok()
        .filter(|port| *port > 0)
        .ok_or(CliError::InvalidValue("PORT"))
}

pub(super) fn ports(args: &mut Args) -> Result<PortsCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(PortsCommand::List);
    };
    Ok(match verb.to_str() {
        Some("list") => PortsCommand::List,
        Some("forward") => PortsCommand::Forward(port(args)?),
        Some("unforward") => PortsCommand::Unforward(port(args)?),
        Some("open") => PortsCommand::Open(port(args)?),
        Some("all") => PortsCommand::All,
        Some("stop") => PortsCommand::Signal(port(args)?, PortAction::Stop),
        Some("pause") => PortsCommand::Signal(port(args)?, PortAction::Pause),
        Some("resume") => PortsCommand::Signal(port(args)?, PortAction::Resume),
        _ => return Err(unknown("ports", verb)),
    })
}
