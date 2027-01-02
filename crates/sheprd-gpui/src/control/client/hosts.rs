//! `pr`, `host`, `cloud`, `ports`, `usage`, `system`, `security`, and
//! `automation`.
mod batch;
mod capacity;
mod cloud;
pub(super) mod exec;
mod metrics;
mod text;

pub(super) use text::{bytes, update_batch};

#[cfg(test)]
mod tests;

use super::{Context, Output, unexpected};
use crate::{
    cli::control::{
        AutomationCommand, CloudCommand, HostCommand, PortsCommand, PrCommand, SecurityCommand,
    },
    control::protocol::{
        ErrorCode, Request, Response,
        hosts::{HostOp, Reply},
    },
};
pub(super) use capacity::capacity;
pub(super) use metrics::metrics;

/// No pull request: said on stderr, exiting [`super::exit::NOTHING`].
fn no_pr(note: Option<String>) -> crate::Result<Output> {
    let text = note.unwrap_or_else(|| "No pull request for this branch".into());
    Ok(Output::data(
        text.clone(),
        &serde_json::json!({ "pr": null, "note": text }),
    )?
    .nothing())
}

/// `pr calls`: read from this computer's own log, so no app need run.
fn github_calls(hours: usize) -> crate::Result<Output> {
    use sheprd_client::github_calls;
    let since = github_calls::now_ms().saturating_sub(hours as u64 * 60 * 60 * 1000);
    let totals = match github_calls::directory() {
        Some(dir) => github_calls::totals(&dir, since)?,
        None => Vec::new(),
    };
    let output = Output::data(text::github_calls(&totals, hours), &totals)?;
    Ok(if totals.is_empty() {
        output.nothing()
    } else {
        output
    })
}

pub(super) fn pr(command: PrCommand, context: &Context) -> crate::Result<Output> {
    if let PrCommand::Review {
        url,
        branch,
        service,
    } = command
    {
        return pr_review(url, branch, service, context);
    }
    if let PrCommand::Calls { hours } = command {
        return github_calls(hours);
    }
    let checks_only = matches!(command, PrCommand::Checks);
    let op = match command {
        PrCommand::Status | PrCommand::Checks => HostOp::Pr,
        PrCommand::Comments => HostOp::PrComments,
        PrCommand::Description => HostOp::PrDescription,
        PrCommand::Open => HostOp::PrOpen,
        PrCommand::Create => HostOp::PrCreate {},
        PrCommand::Quota => HostOp::PrQuota,
        PrCommand::Draft { draft, url } => HostOp::PrDraft { draft, url },
        PrCommand::Merge => HostOp::PrMerge,
        PrCommand::Queue(change) => HostOp::PrQueue { change },
        PrCommand::Calls { .. } | PrCommand::Review { .. } => unreachable!(),
    };
    match context.call(Request::Host, op)? {
        Response::Host {
            reply: Reply::PrQuota { accounts },
        } => Output::data(text::quotas(&accounts), &accounts),
        Response::Host {
            reply: Reply::PrDescription(description),
        } => Output::data(text::description(&description), &description),
        Response::Done { message } => Ok(Output::message(message)),
        Response::Host {
            reply: Reply::Pr { pr: None, note },
        } => no_pr(note),
        Response::Host {
            reply: Reply::Pr { pr: Some(pr), .. },
        } => {
            if checks_only {
                Output::data(text::checks(&pr.checks), &pr.checks)
            } else {
                Output::data(text::pr(&pr), &pr)
            }
        }
        Response::Host {
            reply: Reply::Comments { comments },
        } => {
            let output = Output::data(text::comments(&comments), &comments)?;
            Ok(if comments.is_empty() {
                output.nothing()
            } else {
                output
            })
        }
        response => Err(unexpected(response)),
    }
}

/// One service's answer to `pr review`.
#[cfg(feature = "reviews")]
#[derive(serde::Serialize)]
struct Queued {
    service: String,
    ok: bool,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    review_id: Option<String>,
}

#[cfg(feature = "reviews")]
fn pr_review(
    url: Option<String>,
    branch: Option<String>,
    service: Option<String>,
    context: &Context,
) -> crate::Result<Output> {
    let rejected = |code, message: String| -> crate::Error {
        crate::control::Error::Rejected { code, message }.into()
    };
    // A config that does not load must not silently send a saved token to
    // the default server under the default organization.
    let config = crate::config::Config::load()?;
    if !config.features.review_services {
        return Err(rejected(
            ErrorCode::Unsupported,
            "Review services are turned off in Settings > Labs".into(),
        ));
    }
    let named = service;
    let services: Vec<_> = match &named {
        Some(id) => match config.reviews.service(id) {
            Some(found) if found.enabled => vec![found.clone()],
            Some(_) => {
                return Err(rejected(
                    ErrorCode::Unsupported,
                    format!("Review service {id:?} is turned off in Settings > Providers"),
                ));
            }
            None => {
                return Err(rejected(
                    ErrorCode::NotFound,
                    format!("No review service {id:?}; see `sheprd review-service list`"),
                ));
            }
        },
        None => config.reviews.enabled().cloned().collect(),
    };
    let (pr_url, default_branch) = match url {
        Some(url) => (url, branch),
        None => match context.call(Request::Host, HostOp::Pr)? {
            Response::Host {
                reply: Reply::Pr { pr: None, note },
            } => return no_pr(note),
            Response::Host {
                reply: Reply::Pr { pr: Some(pr), .. },
            } => {
                let pr_url = pr.url;
                let pr_base = pr.base;
                let default_branch =
                    branch.or_else(|| (!pr_base.trim().is_empty()).then_some(pr_base));
                (pr_url, default_branch)
            }
            response => return Err(unexpected(response)),
        },
    };
    let target = sheprd_review::PullRequestTarget::from_url(&pr_url, default_branch.as_deref())
        .map_err(|err| rejected(ErrorCode::InvalidRequest, err.to_string()))?;
    let store = sheprd_review::select_store(config.reviews.allow_plaintext_credentials);
    let mut results = Vec::new();
    for service in &services {
        let queued = crate::reviews::fresh_client(service, store)
            .and_then(|mut client| client.trigger_code_review(&target));
        // Asked for all, a service that is not signed in or offers no
        // reviews is skipped rather than failed.
        let quiet = matches!(
            queued,
            Err(sheprd_review::Error::NotSignedIn | sheprd_review::Error::Unsupported(_))
        );
        if quiet && named.is_none() {
            continue;
        }
        results.push(match queued {
            Ok(queued) => Queued {
                service: service.id.clone(),
                ok: true,
                message: queued.message,
                review_id: queued.review_id,
            },
            Err(error) => Queued {
                service: service.id.clone(),
                ok: false,
                message: error.to_string(),
                review_id: None,
            },
        });
    }
    if results.is_empty() {
        return Err(rejected(
            ErrorCode::Unsupported,
            "No signed-in review service offers reviews; set one up in Settings > Providers > Review services".into(),
        ));
    }
    let text = results
        .iter()
        .map(|r| format!("{}: {}", r.service, r.message))
        .collect::<Vec<_>>()
        .join("\n");
    let failed = results.iter().all(|r| !r.ok);
    let output = Output::data(text, &results)?;
    Ok(if failed { output.failed() } else { output })
}

#[cfg(not(feature = "reviews"))]
fn pr_review(
    _url: Option<String>,
    _branch: Option<String>,
    _service: Option<String>,
    _context: &Context,
) -> crate::Result<Output> {
    Err(crate::control::Error::Rejected {
        code: ErrorCode::Unsupported,
        message: "Review services are not built in this binary".into(),
    }
    .into())
}

pub(super) fn host(command: HostCommand, context: &Context) -> crate::Result<Output> {
    let op = match command {
        HostCommand::List => HostOp::List,
        HostCommand::Calls => HostOp::Calls,
        HostCommand::Rank => HostOp::Rank,
        HostCommand::Select(id) => HostOp::Select { id },
        HostCommand::Mute { host, muted } => HostOp::Mute { host, muted },
        HostCommand::Pause { host, paused } => HostOp::Pause { host, paused },
        HostCommand::PauseTag { tag, paused } => HostOp::PauseTag { tag, paused },
        HostCommand::PauseAll { paused } => HostOp::PauseAll { paused },
        HostCommand::Tag { id, tags } => HostOp::Tag { id, tags },
        HostCommand::Update(host) => HostOp::Update { host },
        HostCommand::UpdateAll => HostOp::UpdateAll,
        HostCommand::Setup => HostOp::Setup,
    };
    match context.call(Request::Host, op)? {
        Response::Done { message } => Ok(Output::message(message)),
        Response::Host {
            reply: Reply::Hosts { hosts },
        } => Output::data(text::hosts(&hosts), &hosts),
        Response::Host {
            reply: Reply::Calls { hosts },
        } => {
            let output = Output::data(text::calls(&hosts), &hosts)?;
            Ok(if hosts.is_empty() {
                output.nothing()
            } else {
                output
            })
        }
        Response::Host {
            reply: Reply::Rank(rank),
        } => Output::data(text::rank(&rank), &rank),
        Response::Host {
            reply: Reply::Update { host, latest, note },
        } => {
            let json = serde_json::json!({ "host": host, "latest": latest, "note": note });
            match latest {
                Some(latest) => Output::data(text::update_asked(&host, &latest), &json),
                None => Ok(Output::data(text::no_update(&host, note.as_deref()), &json)?.nothing()),
            }
        }
        Response::Host {
            reply: Reply::UpdateAll { targets, skipped },
        } => {
            let json = serde_json::json!({ "targets": targets, "skipped": skipped });
            let output = Output::data(update_batch(&targets, &skipped, false), &json)?;
            Ok(if targets.is_empty() {
                output.nothing()
            } else {
                output
            })
        }
        Response::Host {
            reply: Reply::Setup { hosts },
        } => {
            let json = serde_json::json!({ "hosts": hosts });
            Output::data(text::setup_opened(&hosts), &json)
        }
        response => Err(unexpected(response)),
    }
}

pub(super) fn cloud(command: CloudCommand, context: &Context) -> crate::Result<Output> {
    match command {
        CloudCommand::List => cloud::list(),
        CloudCommand::Add => context.act(Request::Host, HostOp::Cloud),
        CloudCommand::Setup(id) => context.act(Request::Host, HostOp::CloudSetup { id }),
        CloudCommand::Images => cloud::images(),
        CloudCommand::ImagesBuild(provider) => {
            context.act(Request::Host, HostOp::CloudImages { provider })
        }
        CloudCommand::Batch(command) => batch::run(command, context),
        CloudCommand::Exec(command) => exec::run(command, context),
    }
}

pub(super) fn ports(command: PortsCommand, context: &Context) -> crate::Result<Output> {
    let op = match command {
        PortsCommand::List => HostOp::Ports,
        PortsCommand::Forward(port) => HostOp::Forward { port },
        PortsCommand::Unforward(port) => HostOp::Unforward { port },
        PortsCommand::Open(port) => HostOp::OpenPort { port },
        PortsCommand::All => HostOp::LocalPorts,
        PortsCommand::Signal(port, action) => HostOp::SignalPort { port, action },
    };
    match context.call(Request::Host, op)? {
        Response::Done { message } => Ok(Output::message(message)),
        Response::Host {
            reply: Reply::Ports(ports),
        } => {
            let empty = ports.listening.is_empty() && ports.forwards.is_empty();
            let output = Output::data(text::ports(&ports), &ports)?;
            Ok(if empty { output.nothing() } else { output })
        }
        Response::Host {
            reply: Reply::LocalPorts(ports),
        } => {
            let empty = ports.listening.is_empty();
            let output = Output::data(text::local_ports(&ports), &ports)?;
            Ok(if empty { output.nothing() } else { output })
        }
        response => Err(unexpected(response)),
    }
}

pub(super) fn usage(context: &Context) -> crate::Result<Output> {
    match context.call(Request::Host, HostOp::Usage)? {
        Response::Host {
            reply: reply @ Reply::Usage { .. },
        } => {
            let empty = matches!(&reply, Reply::Usage { usage, .. } if usage.is_empty());
            let output = Output::data(text::usage(&reply), &reply)?;
            Ok(if empty { output.nothing() } else { output })
        }
        response => Err(unexpected(response)),
    }
}

pub(super) fn usage_pick(context: &Context) -> crate::Result<Output> {
    match context.call(Request::Host, HostOp::UsagePick)? {
        Response::Host {
            reply: Reply::UsagePick(pick),
        } => {
            let none = pick.agent.is_none();
            let output = Output::data(text::usage_pick(&pick), &pick)?;
            Ok(if none { output.nothing() } else { output })
        }
        response => Err(unexpected(response)),
    }
}

pub(super) fn security(command: SecurityCommand, context: &Context) -> crate::Result<Output> {
    if let SecurityCommand::Open { repository, item } = command {
        return context.act(Request::Host, HostOp::SecurityOpen { repository, item });
    }
    match context.call(Request::Host, HostOp::Security)? {
        Response::Host {
            reply: reply @ Reply::Security { .. },
        } => {
            let empty = matches!(&reply, Reply::Security { repositories, .. }
                if repositories.iter().all(|repo| repo.alerts.is_empty() && repo.reports.is_empty()));
            let output = Output::data(text::security(&reply), &reply)?;
            Ok(if empty { output.nothing() } else { output })
        }
        response => Err(unexpected(response)),
    }
}

pub(super) fn automation(command: AutomationCommand, context: &Context) -> crate::Result<Output> {
    match command {
        AutomationCommand::Approve { file, host } => {
            let path = script_path(&file)?;
            context.act(Request::Host, HostOp::AutomationApprove { path, host })
        }
        AutomationCommand::Run {
            file,
            trigger,
            host,
            selection,
            input,
        } => {
            // Allow bare script names (e.g. `review-spaces`) without turning
            // them into a nonexistent path under the caller's cwd.
            let is_bare_name =
                file.components().count() == 1 && !file.exists() && file.extension().is_none();
            let path = if is_bare_name {
                file.into_os_string().into_string().map_err(|_| {
                    crate::control::Error::Rejected {
                        code: ErrorCode::InvalidRequest,
                        message: "The script name must be UTF-8".to_owned(),
                    }
                })?
            } else {
                script_path(&file)?
            };
            let input = match input {
                Some(mut run_input) if host.is_none() => {
                    // Resolve relative local input paths against the caller's
                    // working directory; remote host paths stay untouched when
                    // `--host` is explicitly named.
                    for item in &mut run_input.items {
                        match item {
                            sheprd_automation::report::ItemRef::File { path }
                            | sheprd_automation::report::ItemRef::Repo { path } => {
                                *path = script_path(std::path::Path::new(path))?;
                            }
                            sheprd_automation::report::ItemRef::Space {
                                path: Some(path), ..
                            } => {
                                *path = script_path(std::path::Path::new(path))?;
                            }
                            _ => {}
                        }
                    }
                    Some(run_input)
                }
                other => other,
            };
            context.act(
                Request::Host,
                HostOp::AutomationRun {
                    path,
                    trigger,
                    host,
                    selection,
                    input,
                },
            )
        }
    }
}

/// The script's path as its host lists it: resolved where it exists here,
/// else made absolute against the caller's directory, since a remote
/// host's file is not on this machine.
pub(super) fn script_path(file: &std::path::Path) -> crate::Result<String> {
    let rejected = |message: String| {
        crate::control::Error::Rejected {
            code: ErrorCode::InvalidRequest,
            message,
        }
        .into()
    };
    let path = match file.canonicalize() {
        Ok(path) => path,
        // Not here: a remote host's file. A Unix absolute path stays as it
        // is, so a Windows client does not put its own drive in front.
        Err(_) if file.to_str().is_some_and(|text| text.starts_with('/')) => file.to_owned(),
        Err(_) => std::path::absolute(file)
            .map_err(|error| rejected(format!("Cannot resolve {}: {error}", file.display())))?,
    };
    path.into_os_string()
        .into_string()
        .map_err(|_| rejected("The path must be UTF-8".to_owned()))
}

pub(super) fn system(context: &Context) -> crate::Result<Output> {
    match context.call(Request::Host, HostOp::System)? {
        Response::Host {
            reply: reply @ Reply::System { .. },
        } => {
            let empty = matches!(&reply, Reply::System { load: None, .. });
            let output = Output::data(text::system(&reply), &reply)?;
            Ok(if empty { output.nothing() } else { output })
        }
        response => Err(unexpected(response)),
    }
}
