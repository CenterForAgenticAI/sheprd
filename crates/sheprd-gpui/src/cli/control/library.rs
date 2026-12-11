//! `library`: what people and agents sent each other in chats.
use super::{Args, CliError, unknown};
use sheprd_library::{Author, Filter, Kind, MAX_LIMIT};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryCommand {
    /// The newest items matching the filter.
    List { filter: Box<Filter>, limit: usize },
    /// Where an item's file is on this computer.
    Path { id: Uuid },
}

const DEFAULT_LIMIT: usize = 20;

pub(super) fn library(args: &mut Args) -> Result<LibraryCommand, CliError> {
    let kind = args
        .text_option("--kind")?
        .map(|kind| Kind::parse(&kind).ok_or(CliError::InvalidValue("--kind")))
        .transpose()?;
    let author = match args.text_option("--from")?.as_deref() {
        None => None,
        Some("me") => Some(Author::User),
        Some("agents") => Some(Author::Agent),
        Some(_) => return Err(CliError::InvalidValue("--from")),
    };
    let repository = args.text_option("--repo")?;
    let given = args.number("--limit", 1..=MAX_LIMIT)?;
    let narrowed = kind.is_some() || author.is_some() || repository.is_some() || given.is_some();
    let list = |query| LibraryCommand::List {
        filter: Box::new(Filter {
            kind,
            author,
            repository: repository.clone(),
            query,
            ..Filter::default()
        }),
        limit: given.unwrap_or(DEFAULT_LIMIT),
    };
    let Some(verb) = args.verb() else {
        return Ok(list(String::new()));
    };
    Ok(match verb.to_str() {
        Some("list") => list(String::new()),
        Some("search") => list(args.words()?.ok_or(CliError::MissingArgument {
            command: "library search",
            what: "WORDS",
        })?),
        Some("path") => {
            if narrowed {
                return Err(CliError::InvalidValue(
                    "--kind, --from, --repo, and --limit go with library list and library search",
                ));
            }
            LibraryCommand::Path {
                id: args
                    .required_text("ITEM")?
                    .parse()
                    .map_err(|_| CliError::InvalidValue("ITEM"))?,
            }
        }
        _ => return Err(unknown("library", verb)),
    })
}
