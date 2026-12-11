//! The larger elements in an agent's component: they draw in each look, and
//! a table's rows, a select, a slider, tabs, and a field reach its `update`.

use super::{
    luau::{composer, said, until},
    overlay::{attach_with, open},
    *,
};
use gpui::{Modifiers, TestAppContext, VisualTestContext, px};
use sheprd_client::ConnectTarget;

const KIT: &str = r##"```sheprd-luau
local ui = require("@herdr/ui")
return herdr.mod {
  init = function() return { tab = "List", how = "Merge", count = 2, note = "", picked = false } end,
  update = function(state, msg)
    if msg == "row" then state.picked = not state.picked
    elseif msg == "go" then
      return state, { herdr.send(table.concat({ state.tab, state.how, state.count,
        state.note, tostring(state.picked) }, "/")) }
    else state[msg.id] = msg.value end
    return state
  end,
  view = function(state)
    return ui.card { title = "Ready", icon = "pull-request", look = "LOOK",
      ui.row { ui.metric { value = 2, label = "ready", tone = "success" } },
      ui.table { columns = { "PR", { title = "CI", align = "end" } },
        rows = { { "#1", ui.badge { text = "ok", tone = "success" }, msg = "row", selected = state.picked } } },
      ui.chart { points = { { label = "a", value = 1 }, { label = "b", value = 3 } }, unit = "min" },
      ui.chart { kind = "column", points = { { label = "a", value = 0 } } },
      ui.chart { kind = "line", points = { { label = "a", value = 1 }, { label = "b", value = 3 } } },
      ui.diagram { source = "graph LR\n a --> b" },
      ui.code { text = "cargo test" },
      ui.tabs { id = "tab", value = state.tab, options = { "List", "Flow" } },
      ui.slider { id = "count", min = 1, max = 5, value = state.count },
      footer = {
        ui.input { id = "note", value = state.note, placeholder = "Note" },
        ui.select { id = "how", value = state.how, options = { "Merge", "Squash" } },
        ui.button { id = "kit-go", label = "Go", msg = "go", filled = true, tone = "accent" },
      },
    }
  end,
}
```"##;

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn every_look_draws_the_whole_kit(cx: &mut TestAppContext) {
    for (look, card) in [
        ("quiet", "kit-card-quiet"),
        ("card", "kit-card-card"),
        ("tiles", "kit-card-tiles"),
        ("instrument", "kit-card-instrument"),
    ] {
        let mut cx = cx.clone();
        let (view, _peer, cx) = open(&mut cx, ConnectTarget::Local);
        let program = Program::new();
        let _stream = attach_with(&view, &program, said(&KIT.replace("LOOK", look)), cx);
        until(&view, &program, cx, |cx| cx.debug_bounds(card).is_some());
        let frame = cx.debug_bounds(card).unwrap();
        for part in [
            "kit-table",
            "kit-code",
            "kit-chart",
            "kit-input-note",
            "kit-go",
        ] {
            let bounds = cx.debug_bounds(part).expect(part);
            assert!(bounds.size.width > px(20.), "{look}: {part} {bounds:?}");
            assert!(
                bounds.left() >= frame.left() && bounds.right() <= frame.right() + px(0.5),
                "{look}: {part} {bounds:?} in {frame:?}"
            );
        }
        #[cfg(feature = "diagram")]
        assert!(cx.debug_bounds("kit-diagram").is_some(), "{look}");
    }
}

#[gpui::test]
fn controls_carry_their_values_to_update(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, said(&KIT.replace("LOOK", "card")), cx);
    until(&view, &program, cx, |cx| {
        cx.debug_bounds("kit-go").is_some()
    });
    click("kit-tab-tab-1", cx);
    click("kit-slider-count-more", cx);
    click("kit-select-how", cx);
    assert!(cx.debug_bounds("kit-option-how-1").is_some());
    click("kit-option-how-1", cx);
    assert!(cx.debug_bounds("kit-option-how-1").is_none());
    click("kit-input-note", cx);
    cx.simulate_input("soon");
    cx.run_until_parked();
    // Typing goes to the field, not to the message box.
    assert_eq!(composer(&view, cx), "");
    click("kit-go", cx);
    until(&view, &program, cx, |cx| !composer(&view, cx).is_empty());
    assert_eq!(
        composer(&view, cx),
        "The component sent a result: \"Flow/Squash/3/soon/false\""
    );
}
