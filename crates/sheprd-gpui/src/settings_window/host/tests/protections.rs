//! What a host, a dropped connection, or a quit must not break.
use super::*;
use core::prelude::v1::test;

/// It could be a device that never ends, or a share that asks for a password.
#[gpui::test]
fn a_theme_file_a_host_names_is_never_opened_here(cx: &mut TestAppContext) {
    let host = Fake::default();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("theme");
    std::fs::write(&file, "background = #123456\nforeground = #ffffff\n").unwrap();
    let path = file.to_str().unwrap().to_owned();
    host.files().sheprd = Some(format!("theme = '{path}'\n"));
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    let choice = |name: &str| Choice {
        scope: Scope::App,
        name: name.into(),
    };
    let resolved = |name: &str, cx: &mut TestAppContext| {
        let task = handle
            .update(cx, |view, _, cx| {
                assert_eq!(view.config.theme, path);
                view.resolve_choice(&choice(name), cx)
            })
            .unwrap();
        cx.run_until_parked();
        block_on(task)
    };
    for name in [path.as_str(), "~/theme", r"\\server\share\theme"] {
        assert!(
            matches!(
                resolved(name, cx),
                Err(crate::Error::Settings(crate::config::Error::ThemeOnHost))
            ),
            "{name}"
        );
    }
    resolved("Catppuccin Mocha", cx).unwrap();
    // Picking it again is fine: the host can open its own file.
    handle
        .update(cx, |view, _, cx| view.save_host_theme(choice(&path), cx))
        .unwrap();
    cx.run_until_parked();
    handle
        .read_with(cx, |view, _| assert_eq!(view.error, None))
        .unwrap();
    // This computer's own theme may still be any file.
    let own = Config {
        theme: path.clone(),
        ..Config::default()
    };
    assert_eq!(own.theme_raw(false).unwrap().background, 0x123456);
    std::fs::write(&file, "#".repeat(2 * 1024 * 1024)).unwrap();
    own.theme_raw(false).unwrap_err();
}

/// Its name is all this computer has of it, and is kept.
#[gpui::test]
fn a_theme_only_the_host_has_stays_when_the_other_side_changes(cx: &mut TestAppContext) {
    let host = Fake::default();
    host.files().sheprd = Some("theme = 'Only There'\n".into());
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    let pair = "light:Catppuccin Latte,dark:Only There";
    handle
        .update(cx, |view, _, cx| {
            view.accept_theme_choice(
                Choice {
                    scope: Scope::App,
                    name: pair.into(),
                },
                cx,
            )
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .read_with(cx, |view, _| {
            assert_eq!(view.error, None);
            assert_eq!(view.config.theme, pair);
        })
        .unwrap();
    assert!(host.sheprd().contains(pair), "{}", host.sheprd());
    // For this computer a missing theme is still an error.
    let own = Config {
        theme: "Only There".into(),
        ..Config::default()
    };
    assert!(matches!(
        own.validate_theme(),
        Err(crate::Error::Settings(
            crate::config::Error::ThemeNotFound { .. }
        ))
    ));
}

/// Every row search offers for a host is on its page.
#[gpui::test]
fn search_lists_only_rows_a_host_has(cx: &mut TestAppContext) {
    use crate::settings_window::{catalog::CATALOG, search::RowBounds};
    let host = Fake::default();
    let main = main_window(&host, cx);
    let mut drawn = |place: Place| {
        cx.update(|cx| open_place(main.downgrade(), place, cx));
        let handle = settings(cx);
        let cx = &mut VisualTestContext::from_window(handle.into(), cx);
        cx.simulate_resize(size(px(960.), px(9000.)));
        let mut missing = Vec::new();
        for &section in Section::ALL.iter().filter(|section| section.for_hosts()) {
            handle
                .update(cx, |view, window, cx| {
                    view.select_section(section, window, cx)
                })
                .unwrap();
            cx.run_until_parked();
            cx.update(|window, cx| {
                cx.default_global::<RowBounds>().0.clear();
                crate::sidebar::layout_tests::full_draw(window, cx).clear(cx)
            });
            let rows = cx.update(|_, cx| {
                let rows = &cx.default_global::<RowBounds>().0;
                rows.keys().cloned().collect::<Vec<_>>()
            });
            handle
                .read_with(cx, |view, _| {
                    missing.extend(CATALOG.iter().filter_map(|entry| {
                        (entry.section == section
                            && view.lists(entry)
                            && !rows.iter().any(|row| row == entry.id))
                        .then_some(entry.id)
                    }))
                })
                .unwrap();
        }
        missing
    };
    let here = drawn(Place::Here);
    let there = drawn(linux());
    // Drawn once a computer reports Pi installed, which this one never does.
    let only: Vec<_> = there
        .iter()
        .filter(|id| !here.contains(id) && **id != "chat-pi-program")
        .collect();
    assert!(only.is_empty(), "{only:?}");
}

#[gpui::test]
fn a_page_takes_no_clicks_while_its_files_are_read_again(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    let smooth = Config::default().smooth_scroll;
    host.files().unreachable = true;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    handle
        .update(cx, |view, _, cx| {
            cx.observe_self(move |view, _| {
                if view.rereading() && view.push_failed() {
                    record
                        .lock()
                        .unwrap()
                        .push((view.config.smooth_scroll, view.error.is_some()));
                }
            })
            .detach();
            view.save_preference(Preference::SmoothScroll(!smooth), cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(
        seen.lock().unwrap().contains(&(smooth, true)),
        "what was not saved is put back before the host answers"
    );
    handle
        .update(cx, |view, _, cx| {
            assert!(!view.rereading());
            view.loading = true;
            view.error = None;
            assert_eq!(
                view.footer_text(),
                fl!("settings-host-loading", host = "linux")
            );
            cx.notify();
        })
        .unwrap();
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-host-rereading").is_some());
}

#[gpui::test]
fn quitting_waits_for_a_change_on_its_way(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let state = |cx: &mut TestAppContext| cx.update(|cx| cx.global::<SettingsWindowHandle>().quit);
    let change = |handle: WindowHandle<SettingsWindow>, cx: &mut TestAppContext| {
        handle
            .update(cx, |view, _, cx| {
                let smooth = view.config.smooth_scroll;
                view.save_preference(Preference::SmoothScroll(!smooth), cx)
            })
            .unwrap();
    };
    let handle = open_linux(&main, cx);
    assert!(!cx.update(hold_quit), "nothing to send");

    // One that cannot be saved keeps the app, showing why.
    host.files().unreachable = true;
    change(handle, cx);
    assert!(cx.update(hold_quit));
    handle
        .read_with(cx, |view, _| {
            assert_eq!(
                view.footer_text(),
                fl!("settings-host-quitting", host = "linux")
            )
        })
        .unwrap();
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(60));
    cx.run_until_parked();
    assert_eq!(state(cx), Quit::Idle);
    handle
        .read_with(cx, |view, _| assert!(view.error.is_some()))
        .unwrap();
    assert!(!cx.update(hold_quit), "nothing is left to send");
    host.files().unreachable = false;

    // Asked again, it leaves at once, however often the platform checks.
    change(handle, cx);
    assert!(cx.update(hold_quit));
    assert!(!cx.update(hold_quit) && !cx.update(hold_quit));
    assert_eq!(state(cx), Quit::Leaving);
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(60));
    cx.run_until_parked();
    assert_eq!(state(cx), Quit::Idle);

    // Otherwise the window closes once the host has it.
    let handle = open_linux(&main, cx);
    let writes = host.files().writes;
    change(handle, cx);
    assert!(cx.update(hold_quit));
    cx.run_until_parked();
    assert_eq!(host.files().writes, writes + 1);
    assert!(handle.read_with(cx, |_, _| ()).is_err());
}

#[test]
fn copies_a_crash_left_are_deleted_but_not_one_in_use() {
    let temp = tempfile::tempdir().unwrap();
    let folder = |name: &str| {
        let path = temp.path().join(name);
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("lock"), "").unwrap();
        path
    };
    let left = folder("sheprd-host-settings-left");
    let used = folder("sheprd-host-settings-used");
    let other = folder("other");
    let lock = std::fs::File::open(used.join("lock")).unwrap();
    lock.try_lock().unwrap();
    sweep(temp.path()).unwrap();
    assert!(!left.exists() && used.exists() && other.exists());
    drop(lock);
    sweep(temp.path()).unwrap();
    assert!(!used.exists());

    // One just made has no lock to find until it is held.
    let new = temp.path().join("sheprd-host-settings-new");
    std::fs::create_dir(&new).unwrap();
    std::fs::write(new.join("lock.new"), "").unwrap();
    sweep(temp.path()).unwrap();
    assert!(new.exists());

    // An open window's copy is locked, also while others are swept beside it.
    let temp = std::env::temp_dir();
    let stop = Arc::new(AtomicBool::new(false));
    let sweeper = std::thread::spawn({
        let (temp, stop) = (temp.clone(), stop.clone());
        move || {
            while !stop.load(Ordering::Acquire) {
                let _ = sweep(&temp);
            }
        }
    });
    for _ in 0..200 {
        load(&Fake::default().mirror());
    }
    stop.store(true, Ordering::Release);
    sweeper.join().unwrap();
    let mirror = Fake::default().mirror();
    sweep(&std::env::temp_dir()).unwrap();
    load(&mirror);
    mirror
        .edit(|| Config::save_preference(Preference::SmoothScroll(false)))
        .unwrap();
}

/// What only this computer knows is not offered to a host.
#[gpui::test]
fn a_host_colours_only_the_hosts_it_names(cx: &mut TestAppContext) {
    let host = Fake::default();
    host.files().sheprd = Some("[sidebar.hosts]\nnas = \"#ff0000\"\n".into());
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    handle
        .read_with(cx, |view, cx| {
            assert_eq!(view.host_rows(cx), [("nas".into(), Some(0xff0000), "")]);
        })
        .unwrap();
}
