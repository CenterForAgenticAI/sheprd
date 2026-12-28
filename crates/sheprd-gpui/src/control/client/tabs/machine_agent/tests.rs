#![allow(clippy::unwrap_used)]
use super::*;

fn info(accessibility: bool, screen_recording: bool) -> MachineAgentInfo {
    MachineAgentInfo {
        version: 1,
        width: 2560,
        height: 1600,
        scale: 2,
        accessibility,
        screen_recording,
        capabilities: None,
    }
}

#[test]
fn the_report_names_the_screen_in_the_unit_clicks_take() {
    let text = describe("vm", &info(true, true));
    assert!(text.contains("answers in vm"), "{text}");
    assert!(text.contains("2560x1600 pixels (2x)"), "{text}");
}

#[test]
fn the_report_says_which_permission_is_missing() {
    let text = describe("vm", &info(true, false));
    assert!(
        text.contains("Accessibility (click, type, key): allowed"),
        "{text}"
    );
    assert!(
        text.contains("Screen Recording (screenshot): not allowed yet"),
        "{text}"
    );
}

#[test]
fn piped_text_is_typed_as_it_is() {
    for text in ["--flag", "-", " hello\n", "é"] {
        assert_eq!(read_text(text.as_bytes()).unwrap(), text);
    }
    let most = "é".repeat(MAX_MACHINE_TYPE_CHARS);
    assert_eq!(read_text(most.as_bytes()).unwrap(), most);
}

#[test]
fn piped_text_is_refused_without_repeating_it() {
    let long = "s".repeat(MAX_MACHINE_TYPE_CHARS + 1);
    let longer = "é".repeat(MAX_MACHINE_TYPE_CHARS * 3);
    for (input, why) in [
        (&b""[..], "is empty"),
        (&b"secret\xff"[..], "is not UTF-8"),
        (long.as_bytes(), "at most 4096 characters"),
        (longer.as_bytes(), "at most 4096 characters"),
    ] {
        let error = read_text(input).unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
        assert!(
            !error.contains("secret") && !error.contains("ss"),
            "{error}"
        );
    }
}
