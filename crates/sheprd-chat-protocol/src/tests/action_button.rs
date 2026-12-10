use crate::action_button::{ActionButton, MAX_LABEL_CHARS, button_line};

#[test]
fn a_button_line_holds_its_label_and_link() {
    assert_eq!(
        button_line("::button[Install with OTA](https://x.test/ota?a=1)"),
        Some(ActionButton {
            label: "Install with OTA",
            url: "https://x.test/ota?a=1",
        })
    );
    assert_eq!(
        button_line("   ::button[ Open ]( sheprd://chat/p1 )  "),
        Some(ActionButton {
            label: "Open",
            url: "sheprd://chat/p1",
        })
    );
}

#[test]
fn anything_else_is_not_one() {
    let long = format!(
        "::button[{}](https://x.test)",
        "a".repeat(MAX_LABEL_CHARS + 1)
    );
    for line in [
        "::button",
        "::button[]()",
        "::button[Open]()",
        "::button[](https://x.test)",
        "::button[Open](https://x.test) and more",
        "::button[Open](https://x.test/a b)",
        "::button[Op]en](https://x.test)",
        "    ::button[Open](https://x.test)",
        "\t::button[Open](https://x.test)",
        "Tap ::button[Open](https://x.test)",
        long.as_str(),
    ] {
        assert_eq!(button_line(line), None, "{line:?}");
    }
}

#[test]
fn a_reader_without_buttons_shows_a_link() {
    let button = button_line("::button[Open](https://x.test)").unwrap();
    assert_eq!(button.markdown(), "[Open](https://x.test)");
}
