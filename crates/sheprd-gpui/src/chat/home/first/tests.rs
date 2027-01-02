#![allow(clippy::unwrap_used)]

use super::*;
use crate::{endpoint::Endpoint, sidebar::layout_tests::fixture_window};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

fn folder(name: &str) -> Folder {
    Folder {
        path: PathBuf::from(format!("/home/me/code/{name}")),
        branch: Some("main".into()),
    }
}

/// A new install's window on its first frame, before any search answered.
fn open(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.acp_chats = true;
        FirstRun {
            stage: Some(Stage::Launch),
            writer: None,
            claimed: false,
        }
        .install(cx);
        view.begin_first_run(window, cx);
        view
    });
    draw(cx);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn told(view: &Entity<SheprdWindow>, report: Report, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.chats.home.screen.as_mut().unwrap().take(report);
        cx.notify();
    });
    draw(cx);
}

fn screen<T>(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
    read: impl FnOnce(&Screen) -> T,
) -> T {
    view.read_with(cx, |view, _| read(view.chats.home.screen.as_ref().unwrap()))
}

#[gpui::test]
fn the_first_frame_takes_typing_before_anything_is_found(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    assert!(cx.debug_bounds("first-composer").is_some());
    assert!(cx.debug_bounds("first-computer-0").is_some());
    assert!(cx.debug_bounds("sidebar").is_none());
    cx.simulate_input("Fix the login page");
    let text = view.read_with(cx, |view, cx| {
        let screen = view.chats.home.screen.as_ref().unwrap();
        screen.input.read(cx).text().to_owned()
    });
    assert_eq!(text, "Fix the login page");
}

#[gpui::test]
fn what_is_found_later_never_moves_the_composer_or_the_computers(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let places = |cx: &mut VisualTestContext| {
        ["first-composer", "first-computer-0"].map(|id| cx.debug_bounds(id).unwrap().origin)
    };
    let before = places(cx);
    told(&view, Report::Folders(vec![folder("shop")]), cx);
    told(&view, Report::SignedIn(Vec::new()), cx);
    told(&view, Report::FoldersDone, cx);
    assert_eq!(places(cx), before);
}

#[gpui::test]
fn a_folder_found_later_never_replaces_a_pick(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    told(&view, Report::Folders(vec![folder("shop")]), cx);
    assert_eq!(
        screen(&view, cx, |s| s.folder.clone()),
        Some(folder("shop"))
    );
    told(&view, Report::Folders(vec![folder("api")]), cx);
    assert_eq!(
        screen(&view, cx, |s| s.folder.clone()),
        Some(folder("shop"))
    );
    view.update(cx, |view, cx| view.pick_first_folder(folder("mine"), cx));
    told(&view, Report::Folders(vec![folder("web")]), cx);
    assert_eq!(
        screen(&view, cx, |s| s.folder.clone()),
        Some(folder("mine"))
    );
    assert_eq!(screen(&view, cx, |s| s.folders.len()), 4);
}

#[gpui::test]
fn a_prompt_sent_early_is_held_and_says_so(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_input("Fix it");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(screen(&view, cx, Screen::held));
    assert!(cx.debug_bounds("first-status").is_some());
    // An edit takes it back: nothing goes that was not sent.
    cx.simulate_input(", or");
    draw(cx);
    assert!(!screen(&view, cx, Screen::held));
    cx.simulate_keystrokes("enter");
    assert!(screen(&view, cx, Screen::held));
}

#[gpui::test]
fn a_prompt_with_no_folder_to_run_in_asks_for_one(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_input("Fix it");
    told(&view, Report::FoldersDone, cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(!screen(&view, cx, Screen::held));
    assert_eq!(screen(&view, cx, |s| s.menu), Some(Menu::Folders));
}

#[gpui::test]
fn a_terminal_instead_brings_the_window_back_for_good(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let link = cx.debug_bounds("first-terminal").unwrap();
    cx.simulate_click(link.center(), Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("first-screen").is_none());
    view.read_with(cx, |view, cx| {
        assert!(!view.zen_layout());
        assert_eq!(cx.global::<FirstRun>().stage, Some(Stage::Done));
    });
}

#[gpui::test]
fn chat_history_stays_visible_after_the_first_prompt(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.traces.enabled = true;
            assert!(view.first_prompt_answered(Ok(Agent::Opencode), window, cx));
            assert!(view.first_chat_alone());
            view.open_saved_chats(window, cx);
            view.poll_first_run(window, cx);
            view.poll_traces(cx);
            assert!(view.activity_bar_shown());
            assert_eq!(cx.global::<FirstRun>().stage, Some(Stage::Done));
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-resume-history-page").is_some());
}

#[gpui::test]
fn the_sidebar_stays_away_until_there_is_a_second_task(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.first_prompt_answered(Ok(Agent::Opencode), window, cx));
            assert_eq!(
                Remembered::landing(cx),
                Landing::Chat(Agent::Opencode),
                "the next task offers the same agent"
            );
            assert!(!view.first_screen_open() && view.first_chat_alone());
            assert!(!view.sidebar_visible && !view.activity_bar_shown());
            view.poll_first_run(window, cx);
            assert!(view.first_chat_alone());
            view.poll_first_run(window, cx);
            assert!(view.first_chat_alone());
            view.chats.home.alone.as_mut().unwrap().forget_one();
            view.poll_first_run(window, cx);
            assert!(view.sidebar_visible && !view.first_chat_alone());
            view.poll_first_run(window, cx);
            assert_eq!(cx.global::<FirstRun>().stage, Some(Stage::Done));
        });
    });
    // It says what it is for, once.
    draw(cx);
    let done = cx.debug_bounds("sidebar-card-done").unwrap();
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    assert!(cx.debug_bounds("sidebar-card").unwrap().right() <= sidebar.right());
    cx.simulate_click(done.center(), Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("sidebar-card").is_none());
}

/// A first chat being started for "Fix it", with the workspace made for it.
fn starting(view: &mut SheprdWindow) {
    let screen = view.chats.home.screen.as_mut().unwrap();
    let computer = screen.computer.clone();
    screen.made = Some(Made {
        computer: computer.clone(),
        folder: "/home/me/code/shop".into(),
        workspace: "made".into(),
    });
    view.chats
        .home
        .jobs
        .push(crate::chat::home::launch::Job::first(
            computer.id,
            computer.target,
            Agent::Claude,
            "Fix it".into(),
            "made".into(),
            sheprd_chat_protocol::EndpointId::random(),
        ));
}

#[gpui::test]
fn leaving_calls_off_a_chat_that_has_no_prompt_yet(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_input("Fix it");
    view.update(cx, |view, _| starting(view));
    // What is typed over a prompt on its way would go nowhere.
    cx.simulate_input(" now");
    let text = view.read_with(cx, |view, cx| {
        let screen = view.chats.home.screen.as_ref().unwrap();
        screen.input.read(cx).text().to_owned()
    });
    assert_eq!(text, "Fix it");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.leave_first_screen(window, cx);
            assert!(view.chats.home.jobs.is_empty());
            // One that was past calling back does not take the window.
            assert!(!view.first_prompt_answered(Ok(Agent::Claude), window, cx));
            assert!(!view.first_chat_alone());
            assert_eq!(cx.global::<FirstRun>().stage, Some(Stage::Done));
        });
    });
}

#[gpui::test]
fn a_computer_with_nothing_open_offers_its_home_folder(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |view, cx| {
        let mut endpoint = Endpoint::new(
            "ssh:box".into(),
            "box".into(),
            ConnectTarget::Ssh {
                target: "box".into(),
                session: "default".into(),
            },
            true,
        );
        endpoint.never_connect();
        view.endpoints.push(endpoint);
        view.pick_first_computer("ssh:box", cx);
        let folder = |view: &SheprdWindow| view.chats.home.screen.as_ref().unwrap().folder.clone();
        assert_eq!(folder(view), None, "it has not answered yet");
        view.chats.agents.record("ssh:box", vec![Agent::Claude]);
        view.settle_first_folder();
        assert_eq!(folder(view).unwrap().path, Path::new(HOME));
    });
}

#[gpui::test]
fn a_failed_start_keeps_the_prompt(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_input("Fix it");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(!view.first_prompt_answered(Err("No room".into()), window, cx));
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("first-error").is_some());
    let text = view.read_with(cx, |view, cx| {
        let screen = view.chats.home.screen.as_ref().unwrap();
        screen.input.read(cx).text().to_owned()
    });
    assert_eq!(text, "Fix it");
}

#[test]
fn only_an_install_that_saved_nothing_is_new() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(FirstRun::at(dir.path()).stage, Some(Stage::Launch));
    std::fs::write(dir.path().join("browser-tabs.json"), "{}").unwrap();
    assert_eq!(FirstRun::at(dir.path()).stage, None);
    let path = dir.path().join(FILE);
    for stage in [Stage::Launch, Stage::Chat, Stage::Done] {
        state_file::replace(&path, &stage).unwrap();
        assert_eq!(FirstRun::at(dir.path()).stage, Some(stage));
    }
    std::fs::write(&path, "torn").unwrap();
    assert_eq!(FirstRun::at(dir.path()).stage, None);
}

#[test]
fn the_agent_is_one_both_installed_and_signed_in() {
    let first = |ready: &[Agent]| ready.first().copied();
    let (claude, codex) = (Agent::Claude, Agent::Codex);
    assert_eq!(choose(None, None, None, first), Choice::Looking);
    assert_eq!(
        choose(None, None, Some(&[codex]), first),
        Choice::Agent(codex)
    );
    assert_eq!(
        choose(None, Some(&[claude, codex]), Some(&[codex]), first),
        Choice::Agent(codex)
    );
    assert_eq!(
        choose(None, Some(&[claude]), Some(&[]), first),
        Choice::None(vec![claude])
    );
    assert_eq!(
        choose(Some(claude), Some(&[codex]), Some(&[codex]), first),
        Choice::Agent(claude)
    );
}

#[gpui::test]
fn stages_are_saved_in_the_order_they_came(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        FirstRun::at(dir.path()).install(cx);
        for stage in [Stage::Launch, Stage::Chat, Stage::Done] {
            FirstRun::record(stage, cx);
        }
        cx.global_mut::<FirstRun>().writer.take().unwrap().finish();
    });
    let kept = FirstRun::at(dir.path());
    assert_eq!(kept.stage, Some(Stage::Done));
    assert!(kept.writer.is_none(), "nothing is left to save");
}

#[gpui::test]
fn sign_ins_are_looked_at_until_an_installed_agent_has_one(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let awaits = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.first_awaits_sign_in(view.chats.home.screen.as_ref().unwrap())
        })
    };
    view.update(cx, |view, _| {
        let local = view.endpoints[0].id.clone();
        view.chats.agents.record(&local, vec![Agent::Claude]);
    });
    // Codex left credentials behind but is not installed.
    told(&view, Report::SignedIn(vec![Agent::Codex]), cx);
    assert!(awaits(cx));
    told(
        &view,
        Report::SignedIn(vec![Agent::Codex, Agent::Claude]),
        cx,
    );
    assert!(!awaits(cx));
    // Another one signed in from the menu's list is to show there.
    view.update(cx, |view, _| {
        view.chats.home.screen.as_mut().unwrap().menu = Some(Menu::Agents);
    });
    assert!(awaits(cx));
}

#[gpui::test]
fn a_phone_can_be_paired_from_the_first_frame(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let phone = cx.debug_bounds("first-phone").unwrap();
    told(&view, Report::SignedIn(vec![Agent::Claude]), cx);
    assert_eq!(cx.debug_bounds("first-phone"), Some(phone));
    assert!(!cx.update(|_, cx| crate::remote::dialog::is_open(cx)));
    cx.simulate_click(phone.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.update(|_, cx| crate::remote::dialog::is_open(cx)));
}

#[gpui::test]
fn a_computer_is_added_nearby_or_over_ssh(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    // Add Device is not offered on a fixture's own socket.
    view.update(cx, |view, _| {
        view.endpoints[0].connection.target = ConnectTarget::Local;
    });
    let add = cx.debug_bounds("first-add-card").unwrap();
    cx.simulate_click(add.center(), Modifiers::default());
    draw(cx);
    // Nothing looks for a computer until a way is picked.
    view.read_with(cx, |view, _| assert!(!view.adds_nearby()));
    assert!(cx.debug_bounds("first-add-ssh").is_some());
    let nearby = cx.debug_bounds("first-add-nearby").unwrap();
    cx.simulate_click(nearby.center(), Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(view.adds_nearby());
        let screen = view.chats.home.screen.as_ref().unwrap();
        assert!(screen.menu.is_none() && screen.adding.is_some());
    });
}

/// Without an agent there is more to show: it fits above the lines at the
/// page's end in any window, and never moves the composer in a usual one.
#[gpui::test]
fn agents_to_install_never_run_into_the_last_lines(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_resize(gpui::size(gpui::px(1300.), gpui::px(860.)));
    draw(cx);
    let composer = cx.debug_bounds("first-composer").unwrap();
    view.update(cx, |view, _| {
        let local = view.endpoints[0].id.clone();
        view.chats.agents.record(&local, Vec::new());
    });
    told(&view, Report::SignedIn(Vec::new()), cx);
    assert_eq!(cx.debug_bounds("first-composer"), Some(composer));
    for height in [860., 480.] {
        cx.simulate_resize(gpui::size(gpui::px(1300.), gpui::px(height)));
        draw(cx);
        let agents = cx.debug_bounds("first-no-agent").unwrap();
        let phone = cx.debug_bounds("first-phone").unwrap();
        assert!(
            agents.bottom() < phone.top(),
            "{height}: {agents:?} {phone:?}"
        );
    }
}
