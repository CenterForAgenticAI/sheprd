use super::spinner;
use gpui::IntoElement as _;

#[gpui::test]
fn a_spinner_turns_without_rendering_its_chat(cx: &mut gpui::TestAppContext) {
    let draw = || spinner(15., 0xffffff).into_any_element();
    assert_eq!(crate::sidebar::layout_tests::mark_renders(draw, cx), 0);
}
