//! Coming from the classic window: what the first launch in this one brings
//! along, and the way back when the person's own copy of the layout cannot
//! be drawn.

use crate::embed::Startup;
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    time::{Duration, Instant},
};

/// Moonframe's option that loads the layout, says what is wrong, and exits.
pub(super) const CHECK: &str = "--check";
/// How long a check may hold up a launch. One that takes longer settles
/// nothing, and the window opens as it would have without it.
const CHECK_WAIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(10);

/// Where Moonframe finds this window's place (`moonframe::placement`), by its
/// own rule for the state folder.
fn window_file(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let state = var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local/state")))?;
    Some(state.join(super::NAME).join("window.json"))
}

/// Opens the first Luau window where the classic one was. The tabs, the
/// sidebar's width and what is folded in it are already the same files.
pub(super) fn carry_window(startup: &Startup) {
    let Some(file) = window_file(|name| std::env::var_os(name)) else {
        return;
    };
    match startup.carry_window(&file) {
        Ok(true) => tracing::info!("The window opens where the classic one was"),
        Ok(false) => {}
        Err(error) => tracing::warn!(%error, "Cannot carry the window's place over"),
    }
}

/// The person's own copies of the layout leave nothing to draw.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BrokenLayout {
    /// The folder that holds the copies.
    pub(crate) folder: PathBuf,
    /// The first line of what Moonframe says is wrong.
    pub(crate) problem: String,
}

impl std::fmt::Display for BrokenLayout {
    /// For a launch from a terminal; the window says it too.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // i18n: data
        write!(
            f,
            "The window's layout in {} cannot be drawn: {}\nOpening the classic window, as `sheprd --classic` does. `sheprd --check` says what is wrong.",
            self.folder.display(),
            self.problem
        )
    }
}

impl crate::SheprdWindow {
    /// Says, in the classic window opened instead, why it is not the other.
    pub(crate) fn note_broken_layout(
        &mut self,
        broken: &BrokenLayout,
        cx: &mut gpui::Context<Self>,
    ) {
        tracing::warn!(problem = %broken.problem, "The window's layout cannot be drawn");
        let notice = crate::i18n::fl!(
            "window-broken-layout-notice",
            folder = broken.folder.display().to_string()
        );
        self.show_flash(crate::window::Flash::hint(notice).sticky(), cx);
    }
}

/// Whether the person's own copies keep the window from being drawn at all.
/// Moonframe shows the shipped file while a copy does not load, and a broken
/// mod costs only its own place, but a shell that loads and then fails to
/// draw leaves an empty window, and the app behind it never starts.
///
/// Only the shell and what it is built from can do that, so without a copy of
/// those this looks at two paths and starts nothing.
pub(crate) fn broken_layout() -> Option<BrokenLayout> {
    let folder = user_folder(|name| std::env::var_os(name))?;
    if !shell_changed(&folder) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let mut command = sheprd_client::new_command(exe);
    command.arg(CHECK);
    let errors = match command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(|child| finish(child, CHECK_WAIT))
    {
        Ok(errors) => errors?,
        Err(error) => {
            tracing::warn!(%error, "Cannot check the window's layout");
            return None;
        }
    };
    shell_problem(&errors).map(|problem| BrokenLayout { folder, problem })
}

/// The folder Moonframe reads the person's copies from, by its own rule.
fn user_folder(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let config = var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join(super::NAME))
}

fn shell_changed(folder: &Path) -> bool {
    folder.join("main.luau").is_file() || folder.join("components").is_dir()
}

/// What `child` wrote to stderr, or `None` when it ran past `wait` and was
/// stopped.
fn finish(mut child: Child, wait: Duration) -> std::io::Result<Option<String>> {
    // Read beside it: a check with much to say must not wait for a reader.
    let reader = child.stderr.take().map(|mut errors| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = std::io::Read::read_to_end(&mut errors, &mut text);
            String::from_utf8_lossy(&text).into_owned()
        })
    });
    let deadline = Instant::now() + wait;
    while child.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            tracing::warn!("The layout's check took too long; opening the window anyway");
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(POLL);
    }
    Ok(reader.and_then(|reader| reader.join().ok()))
}

/// The shell's problem in a check's `errors`, unless the shipped shell is
/// drawn in its place.
fn shell_problem(errors: &str) -> Option<String> {
    let start = errors
        .lines()
        .position(|line| line.starts_with("shell: "))?;
    let mut lines = errors.lines().skip(start);
    let problem = lines.next()?.strip_prefix("shell: ")?;
    // The note follows the traceback, which a tab or the next module ends.
    let rest = lines.take_while(|line| {
        line.is_empty() || line.starts_with(char::is_whitespace) || line.starts_with("stack ")
    });
    let shown_instead = std::iter::once(problem)
        .chain(rest)
        .any(|line| line.ends_with(" until it loads)"));
    (!shown_instead).then(|| problem.to_owned())
}

/// Whether an app launched with `args` takes a check for the window.
pub(crate) fn is_check(args: &[OsString]) -> bool {
    args.first().is_some_and(|first| first == OsStr::new(CHECK))
}

#[cfg(test)]
mod tests;
