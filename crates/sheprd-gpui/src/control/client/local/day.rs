//! `sheprd day`: reads the day journal's files; the app need not run.

use super::Output;
use crate::{
    cli::control::{Date, DayCommand},
    control::{Error, ErrorCode},
};
use chrono::{Days, Local, NaiveDate, TimeZone};
use sheprd_traces::day::{self, Entry, Event, Place, Scroll};
use std::path::Path;

pub(in crate::control::client) fn day(command: DayCommand) -> crate::Result<Output> {
    let dir = day::dir().ok_or(crate::Error::MissingStateRoot)?;
    match command {
        DayCommand::List => list(&dir),
        DayCommand::Show { date, kinds, limit } => {
            let today = Local::now().date_naive();
            let date = match date {
                Date::Today => today,
                Date::Yesterday => today - Days::new(1),
                Date::On(date) => date,
            };
            show(&dir, date, &kinds, limit)
        }
    }
}

/// The journal failing to read, as `sheprd traces` reports its index's.
fn unreadable(error: sheprd_traces::Error) -> crate::Error {
    Error::Rejected {
        code: ErrorCode::Failed,
        message: error.to_string(),
    }
    .into()
}

fn list(dir: &Path) -> crate::Result<Output> {
    let mut lines = Vec::new();
    let mut days = Vec::new();
    for date in day::days(dir).map_err(unreadable)?.into_iter().rev() {
        let path = day::file(dir, date);
        let bytes = std::fs::metadata(&path).map_or(0, |metadata| metadata.len());
        lines.push(format!(
            "{date}  {} KB  {}",
            bytes.div_ceil(1024),
            path.display()
        ));
        days.push(serde_json::json!({
            "date": date.to_string(), "bytes": bytes, "path": path.display().to_string(),
        }));
    }
    let data = serde_json::json!({ "days": days });
    if lines.is_empty() {
        return Ok(Output::data(format!("No day recorded yet. {TURN_ON}"), &data)?.nothing());
    }
    Output::data(lines.join("\n"), &data)
}

const TURN_ON: &str =
    "If the day journal is off, turn it on with: sheprd config set day_journal.enabled true";

fn show(
    dir: &Path,
    date: NaiveDate,
    kinds: &[&str],
    limit: Option<usize>,
) -> crate::Result<Output> {
    let day = day::read(dir, date).map_err(unreadable)?;
    let recorded = !day.entries.is_empty();
    let mut entries = day.entries;
    if !kinds.is_empty() {
        entries.retain(|entry| kinds.contains(&entry.event.kind()));
    }
    if let Some(limit) = limit {
        entries.drain(..entries.len().saturating_sub(limit));
    }
    let data = serde_json::json!({
        "date": date.to_string(), "entries": entries, "unreadable": day.unreadable,
    });
    if entries.is_empty() {
        let text = if recorded {
            format!("Nothing of that kind on {date}")
        } else {
            format!("Nothing recorded on {date}. {TURN_ON}")
        };
        return Ok(Output::data(text, &data)?.nothing());
    }
    let mut lines: Vec<String> = entries.iter().map(line).collect();
    if day.unreadable > 0 {
        lines.push(format!("{} unreadable lines skipped", day.unreadable));
    }
    Output::data(lines.join("\n"), &data)
}

fn line(entry: &Entry) -> String {
    let time = Local.timestamp_millis_opt(entry.at).single().map_or_else(
        || entry.at.to_string(),
        |at| at.format("%H:%M:%S").to_string(),
    );
    let said = said(&entry.event);
    // A workspace's name is another program's text.
    let said: String = said.chars().filter(|c| !c.is_control()).collect();
    format!("{time}  {:<11}  {said}", entry.event.kind())
        .trim_end()
        .to_owned()
}

fn said(event: &Event) -> String {
    match event {
        Event::Active { window: Some(id) } => format!("window {id} in front"),
        Event::Active { window: None } => "in another app".to_owned(),
        Event::App {
            name,
            subject,
            detail,
        } => join([
            Some(name.as_str()),
            Some(subject.as_str()),
            detail.as_deref(),
        ]),
        Event::Chat {
            action, pane, chat, ..
        } => match chat {
            Some(chat) => format!("{action}  chat {chat}"),
            None => format!("{action}  new chat over {pane}"),
        },
        Event::Command { name, .. } => name.clone(),
        Event::Place { place, .. } => place_said(place),
        Event::Pull(pull) => join([
            Some(pull.url.as_str()),
            Some(pull.state.as_str()),
            pull.draft.then_some("draft"),
            pull.queued.then_some("queued"),
            pull.checks
                .as_ref()
                .map(|checks| format!("checks {checks}"))
                .as_deref(),
            pull.review
                .as_ref()
                .map(|review| format!("review {review}"))
                .as_deref(),
        ]),
        Event::PullAction { action, url } => format!("{action}  {url}"),
        Event::Scroll { scroll, .. } => match scroll {
            Scroll::Chat { entry: None, .. } => "chat, following the end".to_owned(),
            Scroll::Chat {
                entry: Some(entry), ..
            } => format!("chat, at entry {entry}"),
            Scroll::Terminal { rows, .. } => format!("terminal, {rows} rows up"),
            Scroll::Unknown => String::new(),
        },
        Event::Started { version } => format!("Sheprd {version}"),
        Event::Stopped | Event::Unknown => String::new(),
        Event::View { view, .. } => join([
            Some(format!("{}x{}", view.width, view.height).as_str()),
            view.fullscreen.then_some("full screen"),
            Some(if view.sidebar {
                "sidebar shown"
            } else {
                "sidebar hidden"
            }),
            (view.groups.len() > 1)
                .then(|| format!("{} groups", view.groups.len()))
                .as_deref(),
        ]),
    }
}

fn place_said(place: &Place) -> String {
    join([
        Some(place.shows.as_str()),
        place.name.as_deref(),
        place.label.as_deref(),
        place.folder.as_deref(),
        place
            .chat
            .as_ref()
            .map(|chat| format!("chat {chat}"))
            .as_deref(),
    ])
}

fn join<'a>(parts: impl IntoIterator<Item = Option<&'a str>>) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join("  ")
}

#[cfg(test)]
mod tests;
