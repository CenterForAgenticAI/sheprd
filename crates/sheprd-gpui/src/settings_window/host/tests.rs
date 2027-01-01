use super::{mirror::HostIo, *};
use crate::{
    config::{Config, LayoutMode, preferences::Preference},
    control::protocol::{ErrorCode, Response, app::UiOp},
    herdr_settings::{Error, HostFile},
    settings_window::{SettingsWindowHandle, guidance, open, open_place, themes},
};
use core::prelude::v1::test;
use std::sync::{Mutex, PoisonError};

const SSH: &str = "ssh:0123456789abcdef0123456789abcdef";

#[derive(Default)]
struct Files {
    sheprd: Option<String>,
    herdr: Option<String>,
    unreachable: bool,
    linked_herdr: bool,
    writes: usize,
    /// Runs once, while the next write is on its way.
    during_write: Option<Box<dyn FnOnce() + Send>>,
}

/// A host whose files need no SSH, with the compare-and-swap of the real one.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Files>>);

impl Fake {
    fn files(&self) -> std::sync::MutexGuard<'_, Files> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sheprd(&self) -> String {
        self.files().sheprd.clone().unwrap_or_default()
    }

    fn io(&self) -> HostIo {
        let (reader, writer) = (self.clone(), self.clone());
        HostIo {
            read: Arc::new(move |file, _| {
                let files = reader.files();
                if files.unreachable {
                    return Err(Error::RemoteOutdated);
                }
                match file {
                    HostFile::Sheprd => Ok(files.sheprd.clone()),
                    HostFile::Herdr if files.linked_herdr => Err(Error::RemoteUnsafePath),
                    HostFile::Herdr => Ok(files.herdr.clone()),
                }
            }),
            write: Arc::new(move |file, expected, text, _| {
                let during = writer.files().during_write.take();
                if let Some(during) = during {
                    during();
                }
                let mut files = writer.files();
                if files.unreachable {
                    return Err(Error::RemoteOutdated);
                }
                let current = match file {
                    HostFile::Sheprd => &mut files.sheprd,
                    HostFile::Herdr => &mut files.herdr,
                };
                if current.as_deref() != expected {
                    return Err(Error::RemoteConflict);
                }
                *current = Some(text.to_owned());
                files.writes += 1;
                Ok(())
            }),
        }
    }

    fn mirror(&self) -> Mirror {
        Mirror::open(self.io(), Arc::default()).unwrap()
    }
}

fn load(mirror: &Mirror) -> Loaded {
    mirror.load(Theme::default()).unwrap()
}

#[test]
fn only_a_real_change_reaches_the_host() {
    let host = Fake::default();
    let mirror = host.mirror();
    load(&mirror);
    // Loading a host with no settings seeds the copy, never the host.
    assert_eq!(mirror.push().unwrap(), mirror::Sent::default());
    assert_eq!(host.files().sheprd, None);

    mirror
        .edit(|| Config::save_preference(Preference::SmoothScroll(false)))
        .unwrap();
    assert!(!load(&mirror).config.smooth_scroll);
    assert!(!mirror.push().unwrap().herdr);
    assert!(host.sheprd().contains("smooth_scroll = false"));
    mirror.push().unwrap();
    assert_eq!(host.files().writes, 1);
}

#[test]
fn herdrs_file_is_saved_apart_from_sheprds() {
    let host = Fake::default();
    host.files().herdr = Some("# mine\n[ui]\ncopy_on_select = true\n".into());
    let mirror = host.mirror();
    let shared = load(&mirror).shared.unwrap();
    mirror
        .edit(|| shared.save(crate::herdr_settings::Edit::CopyOnSelect(false)))
        .unwrap();
    assert!(mirror.push().unwrap().herdr);
    let herdr = host.files().herdr.clone().unwrap();
    assert!(herdr.contains("# mine") && herdr.contains("copy_on_select = false"));
    assert_eq!(host.files().sheprd, None);
}

#[test]
fn a_change_made_on_the_host_is_kept() {
    let host = Fake::default();
    host.files().sheprd = Some("smooth_scroll = true\n".into());
    let mirror = host.mirror();
    mirror
        .edit(|| Config::save_preference(Preference::AutoPull(true)))
        .unwrap();
    host.files().sheprd = Some("smooth_scroll = false\n".into());
    mirror.push().unwrap_err();
    mirror.recover().unwrap();
    assert_eq!(host.sheprd(), "smooth_scroll = false\n");
    assert!(!load(&mirror).config.smooth_scroll);
    // The next change is made to the host's version.
    mirror
        .edit(|| Config::save_preference(Preference::AutoPull(true)))
        .unwrap();
    mirror.push().unwrap();
    assert!(host.sheprd().contains("smooth_scroll = false"));
    assert!(host.sheprd().contains("auto_pull = true"));
}

#[test]
fn an_unreachable_host_puts_the_copy_back() {
    let host = Fake::default();
    host.files().sheprd = Some("smooth_scroll = true\n".into());
    let mirror = host.mirror();
    mirror
        .edit(|| Config::save_preference(Preference::SmoothScroll(false)))
        .unwrap();
    host.files().unreachable = true;
    mirror.push().unwrap_err();
    mirror.recover().unwrap();
    assert!(load(&mirror).config.smooth_scroll);
}

#[test]
fn an_error_in_a_hosts_file_never_names_the_copy() {
    let host = Fake::default();
    host.files().sheprd = Some("theme = 3\n".into());
    let mirror = host.mirror();
    let Err(error) = mirror.load(Theme::default()) else {
        panic!("a theme is a name");
    };
    let shown = mirror.on_host(error.localize());
    assert!(!shown.contains("sheprd-host-settings"), "{shown}");
    assert!(shown.contains("config-gpui.local.toml"), "{shown}");
}

#[test]
fn an_uneditable_herdr_file_leaves_sheprds_editable() {
    let host = Fake::default();
    host.files().linked_herdr = true;
    let mirror = host.mirror();
    let loaded = load(&mirror);
    assert!(loaded.shared.is_none() && loaded.error.is_some());
    mirror
        .edit(|| Config::save_preference(Preference::SmoothScroll(false)))
        .unwrap();
    mirror.push().unwrap();
    assert!(host.sheprd().contains("smooth_scroll = false"));
}

fn linux() -> Place {
    Place::Host(HostPlace {
        host: RemoteHost::Ssh("penso@box".into()),
        label: "linux".into(),
    })
}

/// A main window with an SSH host, and `host` answering for it.
fn main_window(host: &Fake, cx: &mut TestAppContext) -> Entity<SheprdWindow> {
    cx.update(|cx| cx.set_global(TestIo(host.io())));
    let main = cx.add_window(|window, cx| {
        let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
        view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
        view.endpoints.push(crate::endpoint::Endpoint::new(
            SSH.into(),
            "linux".into(),
            sheprd_client::ConnectTarget::Ssh {
                target: "penso@box".into(),
                session: "default".into(),
            },
            true,
        ));
        view
    });
    main.update(cx, |_, _, cx| cx.entity()).unwrap()
}

fn settings(cx: &mut TestAppContext) -> WindowHandle<SettingsWindow> {
    cx.run_until_parked();
    cx.update(|cx| cx.global::<SettingsWindowHandle>().window.unwrap())
}

fn open_linux(
    main: &Entity<SheprdWindow>,
    cx: &mut TestAppContext,
) -> WindowHandle<SettingsWindow> {
    cx.update(|cx| open_place(main.downgrade(), linux(), cx));
    settings(cx)
}

#[gpui::test]
fn a_hosts_settings_save_there_and_leave_this_app_alone(cx: &mut TestAppContext) {
    let host = Fake::default();
    host.files().sheprd = Some("theme = \"Catppuccin Latte\"\n".into());
    let main = main_window(&host, cx);
    let (config, theme) = main.read_with(cx, |view, _| (view.config.clone(), view.theme.clone()));
    let handle = open_linux(&main, cx);
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.config.theme, "Catppuccin Latte");
            assert_eq!(view.theme, theme);
            view.accept_theme_choice(
                Choice {
                    scope: Scope::App,
                    name: "Catppuccin Mocha".into(),
                },
                cx,
            );
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            view.accept_layout_choice(LayoutMode::Orca, cx)
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            view.save_preference(Preference::SmoothScroll(!config.smooth_scroll), cx)
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            view.set_spacing(
                crate::settings_window::pages::Spacing::Indent,
                Some(9.),
                true,
                cx,
            )
        })
        .unwrap();
    cx.run_until_parked();

    let saved = host.sheprd();
    for text in ["Catppuccin Mocha", "orca", "smooth_scroll", "indent = 9"] {
        assert!(saved.contains(text), "{text} in {saved}");
    }
    handle
        .read_with(cx, |view, _| {
            assert_eq!(view.error, None);
            assert_eq!(view.theme, theme);
            assert!(!view.sending() && !view.sidebar_dirty() && !view.theme_dirty());
        })
        .unwrap();
    main.read_with(cx, |view, cx| {
        assert_eq!(view.config.theme, config.theme);
        assert_eq!(view.config.layout.mode, config.layout.mode);
        assert_eq!(view.config.smooth_scroll, config.smooth_scroll);
        assert_eq!(
            view.config.sidebar_style.overrides.indent,
            config.sidebar_style.overrides.indent
        );
        assert_eq!(view.theme, theme);
        assert!(!themes::theme_pending(cx));
    });
}

#[gpui::test]
fn the_picker_switches_places_after_saving(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    handle
        .update(cx, |view, window, cx| {
            let places = view.places(cx);
            assert_eq!(places.len(), 2);
            assert!(places[1].same(&linux()));
            view.select_section(Section::Sidebar, window, cx);
            view.save_preference(Preference::SmoothScroll(false), cx);
            view.open_places(vec![(Place::Here, true)], window, cx);
            view.pick_place(0, window, cx);
            assert!(
                view.next
                    .as_ref()
                    .is_some_and(|next| next.place == Place::Here),
                "its tab is marked at once"
            );
            assert!(view.place().same(&linux()), "it saves first");
        })
        .unwrap();
    cx.run_until_parked();
    assert!(host.sheprd().contains("smooth_scroll = false"));
    handle
        .read_with(cx, |view, _| {
            assert_eq!(view.place(), Place::Here);
            assert_eq!(view.section, Section::Sidebar);
        })
        .unwrap();
    // The sidebar's menu switches the open window back.
    assert_eq!(open_linux(&main, cx), handle);
    handle
        .read_with(cx, |view, _| assert!(view.place().same(&linux())))
        .unwrap();
    // Settings opened as usual is this computer's.
    cx.update(|cx| open(main.downgrade(), cx));
    settings(cx)
        .read_with(cx, |view, _| assert_eq!(view.place(), Place::Here))
        .unwrap();
}

#[gpui::test]
fn a_failed_save_says_so_and_shows_what_the_host_has(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    host.files().unreachable = true;
    handle
        .update(cx, |view, window, cx| {
            let smooth = view.config.smooth_scroll;
            view.save_preference(Preference::SmoothScroll(!smooth), cx);
            view.close(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    // Still open, or the failure would go unseen.
    handle
        .read_with(cx, |view, _| {
            assert_eq!(view.config.smooth_scroll, Config::default().smooth_scroll);
            assert!(
                view.error
                    .as_ref()
                    .is_some_and(|error| error.contains("linux"))
            );
            assert!(view.closing.is_none());
        })
        .unwrap();
    assert_eq!(host.files().writes, 0);
}

#[gpui::test]
fn a_change_made_elsewhere_is_shown_and_explained(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    host.files().sheprd = Some("auto_pull = true\n".into());
    handle
        .update(cx, |view, _, cx| {
            view.save_preference(Preference::SmoothScroll(false), cx)
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .read_with(cx, |view, _| {
            assert!(view.config.auto_pull && view.config.smooth_scroll);
            let error = view.error.clone().unwrap_or_default();
            assert!(error.contains("had changed"), "{error}");
        })
        .unwrap();
    assert_eq!(host.sheprd(), "auto_pull = true\n");
}

#[gpui::test]
fn a_host_that_cannot_be_read_offers_another_try(cx: &mut TestAppContext) {
    let host = Fake::default();
    host.files().unreachable = true;
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    cx.simulate_resize(size(px(960.), px(900.)));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let retry = cx.debug_bounds("settings-host-retry").unwrap();
    handle
        .update(cx, |view, _, cx| {
            view.save_preference(Preference::SmoothScroll(false), cx);
            assert!(!view.saving, "nothing was read to change");
        })
        .unwrap();
    host.files().unreachable = false;
    cx.simulate_click(retry.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-host-retry").is_none());
}

#[gpui::test]
fn every_page_a_host_has_draws_and_leaves_out_this_computers_rows(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    cx.simulate_resize(size(px(960.), px(5000.)));
    for &section in Section::ALL.iter().filter(|section| section.for_hosts()) {
        handle
            .update(cx, |view, window, cx| {
                view.select_section(section, window, cx);
                assert_eq!(view.section, section);
            })
            .unwrap();
        cx.run_until_parked();
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        for id in HERE_ONLY {
            assert!(cx.debug_bounds(id).is_none(), "{id}");
        }
        assert!(cx.debug_bounds("settings-place-tabs").is_some());
    }
    assert!(cx.debug_bounds("settings-section-providers").is_none());
    handle
        .read_with(cx, |view, _| {
            for entry in crate::settings_window::catalog::CATALOG {
                assert!(
                    !(view.lists(entry) && HERE_ONLY.contains(&entry.id)),
                    "{}",
                    entry.id
                );
            }
        })
        .unwrap();
}

#[gpui::test]
fn the_cli_opens_a_hosts_settings(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let run = |page: Option<&str>, host: &str, cx: &mut TestAppContext| {
        let answer = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = answer.clone();
        let op = UiOp::Settings {
            page: page.map(str::to_owned),
            host: Some(host.to_owned()),
        };
        cx.update(|cx| {
            guidance::apply(
                main.downgrade(),
                op,
                move |response| drop(slot.replace(Some(response))),
                cx,
            )
        });
        // Switching an open window is looked at again a moment later.
        for _ in 0..3 {
            cx.run_until_parked();
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(50));
        }
        cx.run_until_parked();
        answer.take().unwrap()
    };
    assert!(matches!(
        run(Some("sidebar"), "Linux", cx),
        Response::Done { .. }
    ));
    // An open window switches, both ways.
    assert!(matches!(
        run(Some("fonts"), "local", cx),
        Response::Done { .. }
    ));
    assert!(matches!(
        run(Some("sidebar"), "linux", cx),
        Response::Done { .. }
    ));
    assert!(matches!(
        run(Some("providers"), SSH, cx),
        Response::Error {
            code: ErrorCode::Unsupported,
            ..
        }
    ));
    assert!(matches!(
        run(None, "nowhere", cx),
        Response::Error {
            code: ErrorCode::NotFound,
            ..
        }
    ));
    settings(cx)
        .read_with(cx, |view, _| {
            assert!(view.place().same(&linux()));
            assert_eq!(view.section, Section::Sidebar);
        })
        .unwrap();
    // A script never connects to a host the person paused.
    main.update(cx, |view, _| view.endpoints[1].enabled = false);
    assert!(matches!(
        run(None, "linux", cx),
        Response::Error {
            code: ErrorCode::Unsupported,
            ..
        }
    ));
}

#[test]
fn a_change_made_while_another_is_sent_does_not_wait_for_it() {
    let host = Fake::default();
    let mirror = Arc::new(host.mirror());
    mirror
        .edit(|| Config::save_preference(Preference::SmoothScroll(false)))
        .unwrap();
    let (finished, second) = std::sync::mpsc::channel();
    let copy = mirror.clone();
    host.files().during_write = Some(Box::new(move || {
        let worker = std::thread::spawn(move || {
            copy.edit(|| Config::save_preference(Preference::AutoPull(true)))
                .unwrap();
            finished.send(load(&copy).config.auto_pull).unwrap();
        });
        // Bounded, so a save that waits for the push fails instead of hanging.
        let saved = second.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(saved, Ok(true));
        worker.join().unwrap();
    }));
    mirror.push().unwrap();
    assert!(!host.sheprd().contains("auto_pull"));
    mirror.push().unwrap();
    assert!(host.sheprd().contains("smooth_scroll = false"));
    assert!(host.sheprd().contains("auto_pull = true"));
}

#[gpui::test]
fn a_failed_send_waits_for_a_running_save_then_drops_both(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    host.files().sheprd = Some("auto_pull = true\n".into());
    handle
        .update(cx, |view, _, cx| {
            view.save_preference(Preference::SmoothScroll(false), cx);
            assert!(view.saving);
            // As when an earlier push fails while this save still runs.
            view.pushed(Err(Error::RemoteOutdated.into()), cx);
            assert!(view.push_failed() && !view.loading);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .read_with(cx, |view, _| {
            assert!(view.config.auto_pull && view.config.smooth_scroll);
            assert!(view.error.is_some(), "the save must not hide why");
            assert!(!view.push_failed() && !view.busy());
        })
        .unwrap();
    assert_eq!(host.sheprd(), "auto_pull = true\n");
}

/// Adds a host after the others.
fn add_host(main: &Entity<SheprdWindow>, name: &str, cx: &mut TestAppContext) {
    main.update(cx, |view, cx| {
        view.endpoints.push(crate::endpoint::Endpoint::new(
            format!("ssh:{name}"),
            name.into(),
            sheprd_client::ConnectTarget::Ssh {
                target: format!("penso@{name}"),
                session: "default".into(),
            },
            true,
        ));
        cx.notify();
    });
}

fn label(view: &SettingsWindow) -> String {
    place_name(&view.place()).to_string()
}

#[gpui::test]
fn the_list_opens_the_host_it_listed(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    add_host(&main, "second", cx);
    add_host(&main, "third", cx);
    cx.update(|cx| open(main.downgrade(), cx));
    let handle = settings(cx);
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    // Too narrow for any tab but the shown one.
    cx.simulate_resize(size(px(260.), px(700.)));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-place-tab-0").is_some());
    assert!(cx.debug_bounds("settings-place-tab-1").is_none());
    let more = cx.debug_bounds("settings-place-control").unwrap();
    cx.simulate_click(more.center(), Modifiers::default());
    // The host above it goes while the list is open.
    main.update(cx, |view, cx| {
        view.endpoints.retain(|endpoint| endpoint.id != SSH);
        cx.notify();
    });
    cx.run_until_parked();
    handle
        .update(cx, |view, window, cx| {
            assert_eq!(view.places_listed.len(), 3);
            view.pick_place(1, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .read_with(cx, |view, _| assert_eq!(label(view), "second"))
        .unwrap();
}

#[gpui::test]
fn a_click_on_a_tab_shows_that_host(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    add_host(&main, "second", cx);
    cx.update(|cx| open(main.downgrade(), cx));
    let handle = settings(cx);
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    cx.simulate_resize(size(px(960.), px(700.)));
    for (index, name) in [(2, "second"), (1, "linux")] {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        assert!(cx.debug_bounds("settings-place-control").is_none());
        let tab = ["", "settings-place-tab-1", "settings-place-tab-2"][index];
        let bounds = cx.debug_bounds(tab).unwrap();
        assert!(bounds.bottom() <= cx.debug_bounds("settings-body").unwrap().top());
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
        handle
            .read_with(cx, |view, _| assert_eq!(label(view), name))
            .unwrap();
    }
}

#[gpui::test]
fn no_tabs_without_a_host_to_pick(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    main.update(cx, |view, _| view.endpoints.truncate(1));
    cx.update(|cx| open(main.downgrade(), cx));
    let handle = settings(cx);
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-place-tabs").is_none());
}

/// On Windows this computer's Herdr file is read-only, but a host's is not.
#[gpui::test]
fn a_hosts_herdr_settings_are_editable_from_every_platform(cx: &mut TestAppContext) {
    let host = Fake::default();
    host.files().herdr = Some("# mine\n".into());
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.shared_gate(), None);
            assert!(view.controls_shared_ready() && view.can_edit(Scope::Herdr));
            view.save_shared(crate::herdr_settings::Edit::CopyOnSelect(false), cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| {
            assert_eq!(view.error, None);
            view.accept_theme_choice(
                Choice {
                    scope: Scope::Herdr,
                    name: "nord".into(),
                },
                cx,
            );
        })
        .unwrap();
    cx.run_until_parked();
    let saved = host.files().herdr.clone().unwrap();
    for text in ["# mine", "copy_on_select = false", "nord"] {
        assert!(saved.contains(text), "{text} in {saved}");
    }
}

#[gpui::test]
fn the_list_closes_when_every_tab_fits_again(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    add_host(&main, "second", cx);
    cx.update(|cx| open(main.downgrade(), cx));
    let handle = settings(cx);
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    let draw = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(size(px(width), px(700.)));
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        cx.run_until_parked();
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    };
    draw(260., cx);
    let more = cx.debug_bounds("settings-place-control").unwrap();
    cx.simulate_click(more.center(), Modifiers::default());
    draw(260., cx);
    assert!(cx.debug_bounds("settings-place-control-list").is_some());
    draw(960., cx);
    assert!(cx.debug_bounds("settings-place-control").is_none());
    draw(260., cx);
    assert!(cx.debug_bounds("settings-place-control").is_some());
    assert!(cx.debug_bounds("settings-place-control-list").is_none());
    handle
        .update(cx, |view, window, _| {
            assert!(view.dropdown.is_none());
            assert!(view.focus.is_focused(window), "keys still reach Settings");
        })
        .unwrap();
}

#[cfg(unix)]
#[gpui::test]
fn a_tab_shows_a_host_online_through_herdr_2_alone(cx: &mut TestAppContext) {
    let host = Fake::default();
    let main = main_window(&host, cx);
    let handle = open_linux(&main, cx);
    let connected = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        handle
            .read_with(cx, |view, _| {
                view.places_seen.get(1).is_some_and(|seen| seen.1)
            })
            .unwrap()
    };
    assert!(!connected(cx));
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    main.update(cx, |view, cx| {
        let core = crate::core_terminals::Host::of(&crate::browser::scope(&view.endpoints[1]));
        view.connect_idle_core_for_test(&core, dir.path());
        cx.notify();
    });
    assert!(connected(cx));
}

#[gpui::test]
fn switching_tabs_keeps_the_search_and_filter(cx: &mut TestAppContext) {
    use crate::settings_window::{catalog::CATALOG, search::Filter};
    let host = Fake::default();
    host.files().sheprd = Some("auto_pull = true\n".into());
    let main = main_window(&host, cx);
    add_host(&main, "second", cx);
    cx.update(|cx| open(main.downgrade(), cx));
    let handle = settings(cx);
    let cx = &mut VisualTestContext::from_window(handle.into(), cx);
    cx.simulate_resize(size(px(960.), px(700.)));
    handle
        .update(cx, |view, _, cx| {
            view.nav_search
                .update(cx, |input, cx| input.set_text_at("pull", 4, cx));
        })
        .unwrap();
    cx.run_until_parked();
    // Immediate tab switch keeps the query and recomputes visible results for the host.
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let linux_tab = cx.debug_bounds("settings-place-tab-1").unwrap();
    cx.simulate_click(linux_tab.center(), Modifiers::default());
    cx.run_until_parked();
    handle
        .read_with(cx, |view, cx| {
            assert_eq!(label(view), "linux");
            assert_eq!(view.nav_search.read(cx).text(), "pull");
            assert_eq!(view.search_filter, Filter::All);
            assert!(view.showing_search());
            assert!(
                view.visible_results()
                    .iter()
                    .any(|&i| CATALOG[i].id == "general-auto-pull")
            );
            assert!(
                view.visible_results()
                    .iter()
                    .all(|&i| CATALOG[i].section.for_hosts())
            );
        })
        .unwrap();
    // Switching while a save is still in flight keeps both the query and Modified filter.
    handle
        .update(cx, |view, _, cx| {
            view.set_search_filter(Filter::Modified, cx);
            assert!(
                view.visible_results()
                    .iter()
                    .any(|&i| CATALOG[i].id == "general-auto-pull")
            );
            view.save_preference(Preference::AutoPull(false), cx);
        })
        .unwrap();
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let second_tab = cx.debug_bounds("settings-place-tab-2").unwrap();
    cx.simulate_click(second_tab.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(host.sheprd().contains("auto_pull = false"));
    handle
        .read_with(cx, |view, cx| {
            assert_eq!(label(view), "second");
            assert_eq!(view.nav_search.read(cx).text(), "pull");
            assert_eq!(view.search_filter, Filter::Modified);
            assert!(view.showing_search());
        })
        .unwrap();
    // Jumping to a this-computer-only section clears search so the requested page shows.
    handle
        .update(cx, |view, window, cx| {
            view.select_section(Section::Providers, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .read_with(cx, |view, cx| {
            assert_eq!(view.place(), Place::Here);
            assert_eq!(view.section, Section::Providers);
            assert!(!view.showing_search());
            assert!(view.nav_search.read(cx).text().is_empty());
            assert_eq!(view.search_filter, Filter::All);
        })
        .unwrap();
}

mod protections;
