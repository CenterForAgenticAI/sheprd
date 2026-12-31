#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn dot_and_mermaid_draw_in_both_palettes_with_their_own_fills() {
    let dot = r##"digraph { rankdir=LR; a [label="● Gateway", fillcolor="#2e7d4f"]; a -> b }"##;
    let drawn = draw("dot", dot).unwrap();
    for svg in [&drawn.light, &drawn.dark] {
        assert!(svg.starts_with("<svg ") && svg.ends_with("</svg>"));
        assert!(svg.contains("● Gateway") && svg.contains("#2e7d4f"));
    }
    assert_ne!(drawn.light, drawn.dark);
    assert!(draw("mermaid", "graph LR\n  a --> b").is_some());
}

#[test]
fn labels_stay_text() {
    let drawn = draw("dot", r#"digraph { a [label="<script>x</script>"] }"#).unwrap();
    assert!(!drawn.light.contains("<script"));
}

#[test]
fn what_is_not_a_drawable_diagram_stays_code() {
    assert!(draw("rust", "fn main() {}").is_none());
    assert!(draw("dot", "digraph {").is_none());
    assert!(draw("dot", "digraph {}").is_none());
    assert!(draw("dot", &" ".repeat(MAX_SOURCE + 1)).is_none());
    let many: String = (0..=MAX_NODES).map(|n| format!("n{n};")).collect();
    assert!(draw("dot", &format!("digraph {{ {many} }}")).is_none());
}

#[test]
fn labels_keep_their_own_spacing_and_text() {
    let drawn = draw("dot", r#"digraph { a [label="x textLength=\"9\" y"] }"#).unwrap();
    assert!(!drawn.light.contains(" textLength=\""));
    assert!(
        drawn.light.contains("textLength=&quot;9&quot; y</text>"),
        "{}",
        drawn.light
    );
}

#[test]
fn notes_and_tones_are_drawn_in_the_palettes_colors() {
    let notes = draw(
        "mermaid",
        "sequenceDiagram\n  A->>B: hi\n  Note over A: seen",
    )
    .unwrap();
    assert!(notes.light.contains("#fde68a") && notes.light.contains("#fcdb58"));
    assert!(notes.dark.contains("#6b5a17") && notes.dark.contains("#41370e"));
    let tones = draw(
        "mermaid",
        "graph LR\n  classDef danger stroke:#dc2626\n  a:::danger --> b",
    )
    .unwrap();
    assert!(tones.light.contains("#fae1e1") && tones.light.contains("#dc2626"));
    assert!(tones.dark.contains("#3b282a") && tones.dark.contains("#f87171"));
}
