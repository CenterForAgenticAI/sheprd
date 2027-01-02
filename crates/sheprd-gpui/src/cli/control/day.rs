//! `sheprd day ...`: what the day journal recorded.
use super::{Args, CliError};
use chrono::NaiveDate;
use sheprd_traces::day::Event;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Date {
    Today,
    Yesterday,
    On(NaiveDate),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DayCommand {
    List,
    Show {
        date: Date,
        /// Only these kinds of entry; every kind when empty.
        kinds: Vec<&'static str>,
        /// Only the newest this many.
        limit: Option<usize>,
    },
}

pub(super) fn day(args: &mut Args) -> Result<DayCommand, CliError> {
    let kinds = args
        .options("--kind")?
        .into_iter()
        .map(|given| {
            Event::KINDS
                .iter()
                .copied()
                .find(|kind| given == *kind)
                .ok_or(CliError::InvalidValue("KIND"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let limit = args.number("--limit", 1..=1_000_000)?;
    let date = match args.optional_text()?.as_deref() {
        Some("list") if kinds.is_empty() && limit.is_none() => return Ok(DayCommand::List),
        Some("list") => {
            return Err(CliError::InvalidValue(
                "--kind and --limit go with a date, not day list",
            ));
        }
        None | Some("today") => Date::Today,
        Some("yesterday") => Date::Yesterday,
        Some(date) => Date::On(
            date.parse()
                .map_err(|_| CliError::InvalidValue("DATE (YYYY-MM-DD)"))?,
        ),
    };
    Ok(DayCommand::Show { date, kinds, limit })
}
