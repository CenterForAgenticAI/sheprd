//! Counts what only the app sees of a person's use, for the Usage screen's
//! You page: clicks, keystrokes, the ones that ran a binding, the commands
//! run, and how far the pointer moved inside Sheprd's windows. Only counts
//! are kept, never which keys or where. Counting is a few additions on the
//! UI thread; about once a minute, and when the app quits, what was counted
//! is added to [`Counts`] off it.

use gpui::{App, Pixels, Point, WindowId};
use sheprd_commands::Command;
use sheprd_traces::habits::counts::{Counts, Day};
use std::{
    cell::RefCell,
    mem,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// How often counts are saved.
const SAVE: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Pending {
    day: Day,
    /// Where the pointer was last seen, and in which window.
    pointer: Option<(WindowId, Point<Pixels>)>,
}

thread_local! {
    static PENDING: RefCell<Pending> = RefCell::default();
}

fn count(update: impl FnOnce(&mut Pending)) {
    PENDING.with(|pending| update(&mut pending.borrow_mut()));
}

pub(crate) fn click() {
    count(|pending| pending.day.clicks += 1);
}

/// The pointer moved to `position` in `window`. Moving between windows
/// starts over rather than counting the jump.
pub(crate) fn pointer(window: WindowId, position: Point<Pixels>) {
    count(|pending| {
        if let Some((last_window, last)) = pending.pointer
            && last_window == window
        {
            let (dx, dy) = (
                f64::from(f32::from(position.x - last.x)),
                f64::from(f32::from(position.y - last.y)),
            );
            pending.day.pointer += dx.hypot(dy);
        }
        pending.pointer = Some((window, position));
    });
}

/// A command ran, from a shortcut, a menu, or the palette.
pub(crate) fn command(command: Command) {
    count(|pending| {
        *pending
            .day
            .commands
            .entry(format!("{command:?}"))
            .or_default() += 1;
    });
}

/// What was counted since the last save.
pub(crate) fn pending() -> Day {
    PENDING.with(|pending| pending.borrow().day.clone())
}

fn take() -> Day {
    PENDING.with(|pending| mem::take(&mut pending.borrow_mut().day))
}

/// Starts counting keystrokes and saving, unless there is no state
/// directory to save to.
pub(crate) fn install(cx: &mut App) {
    let Some(path) = Counts::path() else {
        return;
    };
    cx.observe_keystrokes(|event, _, _| {
        count(|pending| {
            pending.day.keys += 1;
            pending.day.shortcuts += u64::from(event.action.is_some());
        });
    })
    .detach();
    let saving = path.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(SAVE).await;
            let day = take();
            if day.is_empty() {
                continue;
            }
            let path = saving.clone();
            cx.background_executor()
                .spawn(async move { save(&path, &day) })
                .await;
        }
    })
    .detach();
    cx.on_app_quit(move |cx| {
        let day = take();
        let path = path.clone();
        cx.background_executor()
            .spawn(async move { save(&path, &day) })
    })
    .detach();
}

/// Held across each read and write of the counts file, off the UI thread,
/// so a read sees the file and [`SAVED`] as of the same save.
static FILE: Mutex<()> = Mutex::new(());
/// Everything this app saved since it started, changed only while [`FILE`]
/// is held; drawing reads it without ever waiting on the disk.
static SAVED: Mutex<Option<Day>> = Mutex::new(None);

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn save(path: &Path, day: &Day) {
    let _file = lock(&FILE);
    let today = chrono::Local::now().date_naive().to_string();
    match Counts::add(path, &today, day) {
        Ok(()) => lock(&SAVED).get_or_insert_with(Day::default).add(day),
        Err(error) => tracing::warn!(%error, "could not save usage counts"),
    }
}

/// The saved counts, or none when they do not read, with what this app had
/// saved when they were read. Blocking: reads the file.
pub(crate) fn load(path: &Path) -> (Option<Counts>, Day) {
    let _file = lock(&FILE);
    let counts = Counts::load(path).ok();
    (counts, saved())
}

/// What this app saved since it started. Never waits on the file.
pub(crate) fn saved() -> Day {
    lock(&SAVED).clone().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{Command, WindowId, click, command, pointer, take};
    use gpui::{point, px};

    #[test]
    fn counts_pointer_travel_within_a_window_and_commands_by_name() {
        let _ = take();
        let (one, two) = (WindowId::from(1), WindowId::from(2));
        pointer(one, point(px(0.), px(0.)));
        pointer(one, point(px(3.), px(4.)));
        // Entering another window starts over rather than counting the jump.
        pointer(two, point(px(500.), px(500.)));
        pointer(two, point(px(500.), px(510.)));
        click();
        command(Command::NewWorktree);
        command(Command::NewWorktree);
        let day = take();
        assert!((day.pointer - 15.0).abs() < 1e-6);
        assert_eq!(day.clicks, 1);
        assert_eq!(day.commands.get("NewWorktree"), Some(&2));
        assert!(take().is_empty());
    }
}
