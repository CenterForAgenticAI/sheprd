#![allow(clippy::unwrap_used)]

use crate::settings_window::{
    Section, SettingsWindow,
    pages::skills::{Computer, Inventory, Page, Pair, Status, sync::Skill},
    tests::skill_fixture,
};
use gpui::{TestAppContext, VisualTestContext, px, size};

fn host(target: Option<&str>, names: &[String]) -> Computer {
    let skills = names
        .iter()
        .map(|name| {
            (
                name.clone(),
                Skill {
                    digest: Some("a".repeat(64)),
                    paths: vec!["SKILL.md".into()],
                },
            )
        })
        .collect();
    Computer {
        label: target.unwrap_or("Here").to_owned(),
        target: target.map(String::from),
        scan: Some(Ok(Inventory {
            system: "Darwin".into(), // i18n: data
            arch: "arm64".into(),
            missing: vec![],
            skills,
        })),
    }
}

fn catalog() -> Page {
    let names: Vec<_> = (0..100).map(|i| format!("feature-{i:02}")).collect();
    let local = host(None, &names);
    let remote = host(Some("studio"), &names[..98]);
    Page {
        hosts: vec![local, remote],
        skill: names[0].clone(),
        names: names.into_iter().collect(),
        ..Page::default()
    }
}

#[test]
fn review_selects_only_missing_and_never_writes_local_or_offline_hosts() {
    let mut page = catalog();
    let remote = page.hosts[1].scan.as_mut().unwrap().as_mut().unwrap();
    remote.skills.get_mut("feature-00").unwrap().digest = Some("b".repeat(64));
    remote.skills.get_mut("feature-01").unwrap().digest = None;
    let change = |host, name: &str| {
        page.change(&Pair {
            host,
            name: name.into(),
        })
    };
    assert!(change(0, "feature-00").is_none());
    let different = change(1, "feature-00").unwrap();
    assert!(!different.selected);
    assert_eq!(different.before, Some("b".repeat(64)));
    assert_eq!(different.digest, "a".repeat(64));
    assert_eq!(different.target, "studio");
    assert!(change(1, "feature-01").is_none());
    assert!(change(1, "feature-02").is_none());
    assert!(change(1, "feature-99").unwrap().selected);
    page.hosts[1].scan = None;
    assert_eq!(page.status(1, "feature-99"), Status::Unavailable);
    assert!(
        page.change(&Pair {
            host: 1,
            name: "feature-99".into()
        })
        .is_none()
    );
}

#[test]
fn setup_is_separate_from_installed_files() {
    let name = "bloodshot-short";
    let names = [name.to_owned()];
    let mut page = Page {
        hosts: vec![host(None, &names), host(Some("studio"), &names)],
        ..Page::default()
    };
    assert_eq!(page.status(1, name), Status::Ready);
    page.hosts[1]
        .scan
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .missing
        .push("ffmpeg".into());
    assert_eq!(page.status(1, name), Status::Setup);
    assert!(
        page.change(&Pair {
            host: 1,
            name: name.into()
        })
        .is_none()
    );
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let point = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .center();
    cx.simulate_click(point, Default::default());
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
fn a_hundred_skills_support_filter_pivot_and_review_without_writing(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update_in(cx, |view, window, cx| {
        view.select_section(Section::Skills, window, cx)
    });
    cx.run_until_parked();
    view.update(cx, |view: &mut SettingsWindow, cx| {
        let filters = view.skills.search.take();
        view.skills = catalog();
        view.skills.search = filters;
        cx.notify();
    });
    cx.simulate_resize(size(px(1100.), px(740.)));
    draw(cx);
    click(cx, "skills-by-host");
    click(cx, "skills-item-1");
    view.read_with(cx, |v, _| {
        assert!(v.skills.by_host && v.skills.attention);
        assert_eq!(v.skills.host, 1);
        assert_eq!(v.skills.pairs().len(), v.skills.names.len());
    });
    assert!(cx.debug_bounds("skills-pair-2").is_none());
    click(cx, "skills-sync");
    click(cx, "skills-select-0");
    view.read_with(cx, |v, _| {
        assert_eq!(v.skills.review.iter().filter(|c| c.selected).count(), 1)
    });
    click(cx, "skills-cancel");
    let field = view.read_with(cx, |v, _| v.skills.search.as_ref().unwrap().right.clone());
    field.update(cx, |input, cx| input.set_text_at("feature-22", 10, cx));
    cx.run_until_parked();
    draw(cx);
    click(cx, "skills-pair-0");
    click(cx, "skills-cross");
    view.read_with(cx, |v, _| {
        assert!(!v.skills.by_host);
        assert_eq!(v.skills.skill, "feature-22");
        assert!(v.skills.review.is_empty());
    });
}

#[gpui::test]
fn skills_search_fields_follow_appearance_updates(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update_in(cx, |view, window, cx| {
        view.select_section(Section::Skills, window, cx)
    });
    cx.run_until_parked();
    let updated = crate::config::Theme::builtin("Catppuccin Latte").unwrap(); // i18n: data
    view.update(cx, |view: &mut SettingsWindow, cx| {
        assert_ne!(view.theme, updated);
        view.theme = updated.clone();
        view.refresh_control_appearance(cx);
    });
    view.read_with(cx, |view, cx| {
        let search = view.skills.search.as_ref().unwrap();
        assert_eq!(search.left.read(cx).theme(), &updated);
        assert_eq!(search.right.read(cx).theme(), &updated);
    });
}
