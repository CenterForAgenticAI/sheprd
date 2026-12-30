//! Settings > Roles: adding, editing, resetting, and deleting a role in the
//! folder that keeps them.
use super::*;
use crate::roles::Store;
use gpui::{px, size};
use sheprd_chat_protocol::{RoleColor, RoleIcon};

fn page<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
) -> (Entity<SettingsWindow>, &'a mut VisualTestContext) {
    let dir = dir.to_owned();
    cx.update(|cx| Store::install_at(dir, cx));
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update_in(cx, |view, window, cx| {
        view.select_section(Section::Roles, window, cx);
    });
    cx.simulate_resize(size(px(1100.), px(2400.)));
    draw(cx);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let point = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"))
        .center();
    cx.simulate_click(point, Default::default());
    cx.run_until_parked();
    draw(cx);
}

fn write(view: &Entity<SettingsWindow>, cx: &mut VisualTestContext, name: &str, text: &str) {
    let (title, instructions) = view.read_with(cx, |view, _| view.role_fields()).unwrap();
    title.update(cx, |input, cx| input.set_text_at(name, name.len(), cx));
    instructions.update(cx, |input, cx| input.set_text_at(text, text.len(), cx));
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
fn a_role_can_be_added_with_a_badge_of_its_own_and_deleted(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (view, cx) = page(cx, dir.path());
    click(cx, "roles-add-button");
    // Nothing to save yet.
    click(cx, "role-save");
    assert!(cx.debug_bounds("role-form").is_some());
    write(&view, cx, "Doc writer", "Write docs.");
    click(cx, "role-icon-pencil");
    click(cx, "role-color-pink");
    click(cx, "role-save");
    assert!(cx.debug_bounds("role-form").is_none());
    let kept = cx.update(|_, cx| Store::current(cx).get("doc-writer").cloned());
    let brief = kept.unwrap().brief;
    assert_eq!(brief.instructions, "Write docs.");
    assert_eq!(brief.role.icon, RoleIcon::Pencil);
    assert_eq!(brief.role.color, RoleColor::Pink);
    assert!(dir.path().join("doc-writer.md").is_file());
    click(cx, "role-delete-doc-writer");
    assert!(cx.debug_bounds("role-doc-writer").is_none());
    assert!(!dir.path().join("doc-writer.md").exists());
}

#[gpui::test]
fn a_built_in_role_can_be_edited_and_reset_but_not_deleted(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (view, cx) = page(cx, dir.path());
    assert!(cx.debug_bounds("role-reset-reviewer").is_none());
    assert!(cx.debug_bounds("role-delete-reviewer").is_none());
    click(cx, "role-edit-reviewer");
    write(&view, cx, "Reviewer", "Only look at tests.");
    click(cx, "role-save");
    let text = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let roles = Store::current(cx);
            roles.get("reviewer").unwrap().brief.instructions.clone()
        })
    };
    assert_eq!(text(cx), "Only look at tests.");
    click(cx, "role-reset-reviewer");
    assert_ne!(text(cx), "Only look at tests.");
    assert!(cx.debug_bounds("role-reset-reviewer").is_none());
}

#[gpui::test]
fn a_name_that_cannot_be_used_says_so_and_is_not_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (view, cx) = page(cx, dir.path());
    click(cx, "roles-add-button");
    write(&view, cx, "<role>", "Write docs.");
    assert!(cx.debug_bounds("role-invalid").is_some());
    click(cx, "role-save");
    assert!(cx.debug_bounds("role-form").is_some());
}

#[gpui::test]
fn the_page_offers_to_turn_roles_on_and_lists_them_while_off(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (_view, cx) = page(cx, dir.path());
    assert!(
        cx.debug_bounds("general-feature-agent_roles-toggle")
            .is_some()
    );
    assert!(cx.debug_bounds("role-edit-reviewer").is_some());
}

#[gpui::test]
fn invalid_role_options_redraw_the_form_until_corrected(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (view, cx) = page(cx, dir.path());
    click(cx, "role-edit-reviewer");
    let [model, modes] = view.read_with(cx, |view, _| view.role_options()).unwrap();
    for (field, invalid) in [
        (model, "m".repeat(201)),
        (modes, "a,b,c,d,e,f,g,h,i".into()),
    ] {
        for (text, error) in [(invalid.as_str(), true), ("", false)] {
            field.update(cx, |input, cx| input.set_text_at(text, text.len(), cx));
            cx.run_until_parked();
            draw(cx);
            assert_eq!(cx.debug_bounds("role-invalid").is_some(), error);
        }
    }
}

#[gpui::test]
fn a_role_save_takes_the_editor_until_the_write_finishes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (view, cx) = page(cx, dir.path());
    click(cx, "role-edit-reviewer");
    write(&view, cx, "Reviewer", "Review the diff.");
    view.update_in(cx, |view, window, cx| {
        view.save_role(window, cx);
        assert!(view.role_fields().is_none());
        // A second event from the old frame has no form left to save.
        view.save_role(window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("role-saving").is_none());
    assert!(cx.debug_bounds("role-edit-reviewer").is_some());
    click(cx, "role-edit-reviewer");
    assert!(cx.debug_bounds("role-form").is_some());
}
