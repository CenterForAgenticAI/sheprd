use super::*;
use crate::library::Command;

/// What another computer reads of this host's library, or removes from it.
pub(super) fn parse(args: impl Iterator<Item = OsString>) -> Result<Parsed, Error> {
    let Some(mut args) = unless_help(args) else {
        return Ok(Parsed::Help);
    };
    let action = utf8(args.next(), "library command")?;
    let (mut after, mut before, mut dry_run, mut id, mut replica) = (0, None, false, None, None);
    while let Some(arg) = args.next() {
        match (action.as_str(), arg.to_str()) {
            ("export", Some("--after")) => after = value(args.next(), "--after")?,
            ("export", Some("--replica")) => replica = Some(value(args.next(), "--replica")?),
            ("purge", Some("--before")) => before = Some(value(args.next(), "--before")?),
            ("purge", Some("--dry-run")) => dry_run = true,
            ("fetch", Some(text)) if id.is_none() && !text.starts_with('-') => {
                id = Some(value(Some(arg), "item id")?);
            }
            _ => return Err(Error::UnknownOption(arg)),
        }
    }
    let command = match action.as_str() {
        "export" => Command::Export { after, replica },
        "fetch" => Command::Fetch(id.ok_or(Error::MissingValue("item id"))?),
        "purge" => Command::Purge {
            before: before.ok_or(Error::MissingValue("--before"))?,
            dry_run,
        },
        _ => return Err(Error::UnknownOption(action.into())),
    };
    Ok(Parsed::Library(command))
}

fn value<T: std::str::FromStr>(value: Option<OsString>, option: &'static str) -> Result<T, Error> {
    utf8(value, option)?
        .parse()
        .map_err(|_| Error::MissingValue(option))
}
