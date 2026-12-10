//! `suggest`: what the app proposes to do next outside any prompt, which
//! scripts and agents can add to.
use super::{Args, CliError, unknown};
use crate::control::protocol::{
    app::ActivityPanel,
    suggest::{NewSuggestion, SuggestAction},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestCommand {
    List,
    Add(NewSuggestion),
    Dismiss { key: String },
    Show,
}

pub(super) fn command(args: &mut Args) -> Result<SuggestCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(SuggestCommand::List);
    };
    Ok(match verb.to_str() {
        Some("list") => SuggestCommand::List,
        Some("show") => SuggestCommand::Show,
        Some("dismiss") => SuggestCommand::Dismiss {
            key: args.required_text("KEY")?,
        },
        Some("add") => SuggestCommand::Add(add(args)?),
        _ => return Err(unknown("suggest", verb)),
    })
}

fn add(args: &mut Args) -> Result<NewSuggestion, CliError> {
    let key = args.text_option("--key")?;
    let reason = args.text_option("--reason")?;
    let prompt = args.text_option("--prompt")?;
    let agent = args.text_option("--agent")?;
    let open = args.text_option("--open")?;
    let action = match (prompt, open) {
        (Some(prompt), None) => SuggestAction::Chat { agent, prompt },
        (None, Some(panel)) if agent.is_none() => SuggestAction::Open {
            panel: ActivityPanel::parse(&panel).ok_or(CliError::InvalidValue(
                "--open section (usage, pull-requests, issues, tasks, security, automations, ports, traces, memory, overview, workspaces)",
            ))?,
        },
        (None, Some(_)) => return Err(CliError::Conflicting("--agent", "--open")),
        (Some(_), Some(_)) => return Err(CliError::Conflicting("--prompt", "--open")),
        (None, None) => {
            return Err(CliError::MissingArgument {
                command: "suggest add",
                what: "--prompt TEXT or --open SECTION",
            });
        }
    };
    let title = args.words()?.ok_or(CliError::MissingArgument {
        command: "suggest add",
        what: "TITLE",
    })?;
    Ok(NewSuggestion {
        key,
        title,
        reason,
        action,
    })
}
