//! `suggest`: list, add, dismiss, and show the window's suggestions.
use super::{Context, Output, unexpected};
use crate::{
    cli::control::SuggestCommand,
    control::protocol::{
        Request, Response,
        suggest::{Reply, SuggestAction, SuggestOp, SuggestionInfo},
    },
};

pub(super) fn run(command: SuggestCommand, context: &Context) -> crate::Result<Output> {
    let op = match command {
        SuggestCommand::List => SuggestOp::List,
        SuggestCommand::Add(suggestion) => SuggestOp::Add { suggestion },
        SuggestCommand::Dismiss { key } => SuggestOp::Dismiss { key },
        SuggestCommand::Show => SuggestOp::Show,
    };
    match context.call(Request::Suggest, op)? {
        Response::Suggest { reply } => output(reply),
        response => Err(unexpected(response)),
    }
}

fn line(info: &SuggestionInfo) -> String {
    let action = match &info.action {
        SuggestAction::Chat {
            agent: Some(agent), ..
        } => format!("start {agent}"),
        SuggestAction::Chat { agent: None, .. } => "start an agent".to_owned(),
        SuggestAction::Open { panel } => format!("open {}", panel.name()),
    };
    format!(
        "{}  {} ({}, {})\n    {}",
        info.key,
        info.title,
        action,
        crate::ago::english(info.age_seconds),
        info.reason
    )
}

pub(super) fn output(reply: Reply) -> crate::Result<Output> {
    match reply {
        Reply::Suggestions { suggestions } => {
            let json = serde_json::json!({ "suggestions": suggestions });
            if suggestions.is_empty() {
                return Ok(Output::data("No suggestions are waiting", &json)?.nothing());
            }
            let text = suggestions.iter().map(line).collect::<Vec<_>>().join("\n");
            Output::data(text, &json)
        }
        Reply::Added { key, offered } => {
            let text = if offered {
                format!("Suggested {key}")
            } else {
                format!("Not suggested: {key} was dismissed today, or its kind is off in Settings")
            };
            Output::data(text, &serde_json::json!({ "key": key, "offered": offered }))
        }
        Reply::Dismissed { key, found } => {
            let text = if found {
                format!("Dismissed {key}; it is not suggested again today")
            } else {
                format!("No suggestion {key} is waiting; it is not suggested today")
            };
            Output::data(text, &serde_json::json!({ "key": key, "found": found }))
        }
        Reply::Shown { count } => {
            let json = serde_json::json!({ "count": count });
            if count == 0 {
                return Ok(Output::data("No suggestions are waiting", &json)?.nothing());
            }
            Output::data(format!("Showing {count} suggestions"), &json)
        }
    }
}
