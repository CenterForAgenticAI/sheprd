//! Local pages get `sheprd` and `SheprdKit`; `herdr` and `HerdrKit`, their
//! names before the rename, must stay the same objects so pages written for
//! them keep working.

use super::*;

const BRIDGES: [(&str, &str); 2] = [
    ("bridge.js", include_str!("../../bridge.js")),
    (
        "loopback/bridge.js",
        include_str!("../../loopback/bridge.js"),
    ),
];

#[test]
fn each_bridge_defines_both_names_as_one_object() {
    for (name, script) in BRIDGES {
        for global in ["sheprd", "herdr"] {
            let defined =
                format!("Object.defineProperty(window, \"{global}\", {{ value: bridge }});");
            assert!(script.contains(&defined), "{name}: {global}");
            assert!(
                script.contains(&format!("window.{global}")),
                "{name}: guard on {global}"
            );
        }
    }
}

#[test]
fn the_kit_answers_to_both_names() {
    for line in [
        "window.SheprdKit = kit;",
        "window.HerdrKit = kit;",
        "inSheprd: inSheprd,",
        "inHerdr: inSheprd,",
        "var bridge = window.sheprd || window.herdr;",
    ] {
        assert!(KIT_JS.contains(line), "{line}");
    }
}
