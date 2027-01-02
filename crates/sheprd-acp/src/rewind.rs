//! Rewind into a fresh conversation. Never truncate a provider session or replay a prompt.
//! The original thread stays readable even if the new launch fails.
use crate::cli::{Error, Parsed};
use anyhow::{Context, ensure};
use sheprd_chat_protocol::{
    EntryId, EntryKind, continuation, handoff, restore,
    thread::{
        self, Record, ThreadId,
        continuation::{Launch, MAX_QUOTE, Parent},
        file::Contents,
    },
};
use sheprd_vcs::checkpoint::{TurnKey, rewind};
use std::{
    ffi::OsString,
    io::{self, BufRead, IsTerminal, Read, Write},
    path::Path,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Command {
    thread: ThreadId,
    prompt: EntryId,
    edit: bool,
    files: bool,
    apply: bool,
}

pub(crate) fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Parsed, Error> {
    let first = args.next().ok_or(Error::Rewind)?;
    if first == "-h" || first == "--help" {
        return Ok(Parsed::Help);
    }
    let thread = first
        .to_str()
        .and_then(|s| s.parse().ok())
        .ok_or(Error::Rewind)?;
    let prompt = EntryId(
        args.next()
            .and_then(|s| s.to_str()?.parse().ok())
            .ok_or(Error::Rewind)?,
    );
    let mut command = Command {
        thread,
        prompt,
        edit: false,
        files: false,
        apply: false,
    };
    for flag in args {
        match flag.to_str() {
            Some(thread::continuation::EDIT_OPTION) if !command.edit => command.edit = true,
            Some("--files") if !command.files => command.files = true,
            Some("--apply") if !command.apply => command.apply = true,
            _ => return Err(Error::UnknownOption(flag)),
        }
    }
    Ok(Parsed::Rewind(command))
}

/// Provider replay may include reconstructed prompts with private payloads.
/// Only verified saved prompts are eligible for editing or quotation.
fn history(dir: &Path, id: ThreadId, prompt: EntryId) -> anyhow::Result<Contents> {
    let (mut contents, replayed) = Contents::read_with_replay(&thread::transcript_path(dir, &id))?;
    ensure!(
        !replayed.contains(&prompt),
        "cannot verify a replayed prompt"
    );
    contents.entries.retain(|e| {
        !replayed.contains(&e.id) || !matches!(e.kind, EntryKind::User { guest: None, .. })
    });
    Ok(contents)
}

/// Produce a fresh, reviewable continuation strictly before the prompt.
/// This never initiates a turn or changes the source.
fn before(
    dir: &Path,
    contents: &Contents,
    record: &Record,
    command: &Command,
) -> anyhow::Result<Launch> {
    let prompt = command.prompt;
    let index = contents
        .entries
        .binary_search_by_key(&prompt, |e| e.id)
        .map_err(|_| anyhow::anyhow!("prompt is missing from kept history"))?;
    let selected = &contents.entries[index].kind;
    ensure!(
        matches!(selected, EntryKind::User { guest: None, .. }),
        "select a local user prompt"
    );
    ensure!(
        command.edit || record.thread.segments.len() == 1,
        "provider changed in this thread"
    );
    let agent = record.thread.agent_at(prompt).context("missing provider")?;
    let draft = if command.edit {
        Some(
            record
                .thread
                .saved_prompt(dir, &contents.entries[index])?
                .context("select an editable prompt")?
                .to_owned(),
        )
    } else {
        None
    };
    let earlier = &contents.entries[..index];
    ensure!(
        !contents.trimmed.iter().any(|gap| gap.from < prompt),
        "earlier history was trimmed"
    );
    ensure!(
        !earlier
            .iter()
            .any(|e| matches!(e.kind, EntryKind::User { guest: Some(_), .. })),
        "cannot reconstruct a shared conversation"
    );
    let (total, visible) = continuation::excerpt(earlier);
    let handoff = handoff::build(
        &visible,
        handoff::Scope::Full {
            first_prompt: None,
            first_guest: None,
        },
        &[agent],
        MAX_QUOTE - 2048,
    );
    let quote = match handoff {
        Some(h) => {
            ensure!(
                (command.edit || h.kept == total) && h.text.len() <= MAX_QUOTE,
                "earlier messages exceed the reconstruction limit"
            );
            if h.kept < total {
                format!("Earlier messages were trimmed to fit.\n{}", h.text)
            } else {
                h.text
            }
        }
        None if total == 0 && command.edit => String::new(),
        None if command.edit => "Earlier messages were too long to include.".into(),
        None if total == 0 => "Rewound before the first prompt. No earlier messages.".into(),
        None => anyhow::bail!("cannot reconstruct earlier messages"),
    };
    // An edit links back to the selected prompt even when the quote is empty.
    let through = match &draft {
        Some(_) => Some(prompt),
        None => visible.last().map(|entry| entry.id),
    };
    Ok(Launch {
        draft,
        fork: None,
        cwd: record.cwd.clone(),
        agent,
        quote,
        parent: through.map(|through| Parent {
            thread: record.thread.id,
            through,
        }),
    })
}

/// Read a stable prefix from the append-only transcript. No writer lock
/// is necessary here because the source and the checkout are never changed.
pub(crate) fn edit(
    dir: &Path,
    cwd: &Path,
    thread: ThreadId,
    prompt: EntryId,
) -> anyhow::Result<Launch> {
    let record = Record::read(&thread::record_path(dir, &thread))?;
    ensure!(
        record.thread.id == thread && record.cwd == cwd,
        "wrong thread or working directory"
    );
    let contents = history(dir, thread, prompt)?;
    before(
        dir,
        &contents,
        &record,
        &Command {
            thread,
            prompt,
            edit: true,
            files: false,
            apply: false,
        },
    )
}

fn source(dir: &Path, cwd: &Path, command: &Command) -> anyhow::Result<(thread::Lock, Launch)> {
    let id = command.thread;
    let lock = thread::Lock::acquire(dir, &id).context("stop the source chat before rewind")?;
    let record = Record::read(&thread::record_path(dir, &id))?;
    ensure!(
        record.thread.id == id && record.cwd == cwd,
        "wrong thread or working directory"
    );
    ensure!(
        continuation::read(dir, id)?.is_none(),
        "thread has a pending or completed move"
    );
    ensure!(
        !crate::session::durable::pending(dir, id)?,
        "review pending or uncertain prompts first"
    );
    let contents = history(dir, id, command.prompt)?;
    Ok((lock, before(dir, &contents, &record, command)?))
}

fn checkout_idle(cwd: &Path) -> anyhow::Result<()> {
    let dir = restore::restore_dir().context("cannot check local chats")?;
    let listing = restore::list(&dir, None);
    ensure!(
        listing.complete()
            && listing.total == listing.records.len()
            && !listing.records.iter().any(|(r, _)| r.cwd.starts_with(cwd)),
        "another chat or a pending restore may use this checkout"
    );
    Ok(())
}

/// Standalone ACP chats may have no daemon restore record. Keep existing
/// writers in this checkout out until the file operation completes.
fn other_threads(dir: &Path, cwd: &Path, source: ThreadId) -> anyhow::Result<Vec<thread::Lock>> {
    let mut locks = Vec::new();
    for (index, file) in std::fs::read_dir(dir)?.enumerate() {
        ensure!(
            index < 32_768,
            "too many thread files to verify this checkout"
        );
        let path = file?.path();
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<ThreadId>().ok())
        else {
            continue;
        };
        if id == source || path != thread::record_path(dir, &id) {
            continue;
        }
        let record = Record::read(&path)?;
        ensure!(record.thread.id == id, "thread identity changed");
        if record.cwd.starts_with(cwd) {
            ensure!(locks.len() < 128, "too many threads in this checkout");
            locks.push(
                thread::Lock::acquire(dir, &id).context("another chat is using this checkout")?,
            );
        }
    }
    Ok(locks)
}

fn confirm() -> anyhow::Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "rewind requires interactive confirmation"
    );
    let challenge = format!("rewind {}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    print!("Type {challenge} to confirm > ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().lock().take(64).read_line(&mut input)?;
    ensure!(input.trim() == challenge, "rewind cancelled");
    Ok(())
}

pub(crate) fn run(command: Command) -> anyhow::Result<()> {
    let dir = thread::threads_dir().context("no thread directory")?;
    let cwd = std::env::current_dir()?.canonicalize()?;
    let (_lock, launch) = source(&dir, &cwd, &command)?;
    let plan = if command.files {
        checkout_idle(&cwd)?;
        let key = TurnKey {
            chat: uuid::Uuid::parse_str(&command.thread.to_string())?.as_u128(),
            entry: command.prompt.0,
        };
        eprintln!("Checking the linked snapshots and working files…");
        Some(rewind::preview(
            cwd.to_str().context("non-UTF8 checkout")?,
            key,
        )?)
    } else {
        None
    };
    println!(
        "Before prompt {} in {} at {cwd:?}",
        command.prompt.0, command.thread
    );
    println!(
        "Fresh {} chat. Only your next message sends this quoted context.\nOriginal chat retained. No external actions undone or replayed.",
        launch.agent.display_name()
    );
    for line in launch.quote.lines() {
        println!("  {}", line.escape_debug());
    }
    if let Some(draft) = &launch.draft {
        println!("Unsent draft (reattach files separately)");
        for line in draft.lines() {
            println!("  {}", line.escape_debug());
        }
    }
    if let Some(plan) = &plan {
        println!(
            "Restore branch {:?} to checkpoint {}. Current files match backup {}. Stop all other writers first.",
            plan.branch(),
            plan.before(),
            plan.backup()
        );
        for line in plan.changes().lines() {
            println!("  {}", line.escape_debug());
        }
    } else {
        println!("Working files stay unchanged.");
    }
    if !command.apply {
        println!("Preview only. Repeat with --apply to confirm.");
        return Ok(());
    }
    confirm()?;
    let child = ThreadId::random();
    launch.write(&dir, child)?;
    if let Some(plan) = plan {
        eprintln!("Rechecking files and restoring the checkpoint…");
        let apply = || -> anyhow::Result<()> {
            checkout_idle(&cwd)?;
            let _others = other_threads(&dir, &cwd, command.thread)?;
            plan.restore()?;
            Ok(())
        };
        if let Err(error) = apply() {
            Launch::discard(&dir, child);
            return Err(error.context("rewind failed. Inspect files before retrying"));
        }
    }
    println!(
        "Start once from this folder with\nsheprd-acp --continuation {child} {}",
        launch.agent.name()
    );
    Ok(())
}

#[cfg(test)]
mod tests;
