use crate::context::{Context, Facts, Prompts, Told};
use sheprd_chat_protocol::{Device, Origin, Via};

fn origin(device: Device, suggests: bool) -> Origin {
    let mut origin = Origin::new(device, Via::Relay);
    origin.suggests = suggests;
    origin
}

#[test]
fn a_client_that_shows_suggestions_asks_for_a_next_line_with_each_message() {
    let mut context = Context::new(Prompts::default(), Facts::default(), Told::default());
    let first = context
        .before_prompt(Some(origin(Device::PhoneApp, true)), "one")
        .unwrap();
    assert!(first.contains("`::next Commit and open a PR`"), "{first}");
    let again = context
        .before_prompt(Some(origin(Device::PhoneApp, true)), "two")
        .unwrap();
    assert!(again.contains("::next"), "{again}");
    // Before a spoken message's own advice, which stays last.
    let mut spoken = origin(Device::PhoneApp, true);
    spoken.spoken = true;
    let spoken = context.before_prompt(Some(spoken), "three").unwrap();
    assert!(spoken.find("::next") < spoken.find("said this message aloud"));
}

#[test]
fn a_client_that_does_not_show_them_is_not_asked() {
    let mut context = Context::new(Prompts::default(), Facts::default(), Told::default());
    for device in [Device::PhoneApp, Device::PhoneWeb, Device::Desktop] {
        let note = context
            .before_prompt(Some(origin(device, false)), "one")
            .unwrap();
        assert!(!note.contains("::next"), "{device:?}: {note}");
    }
    assert!(
        context
            .before_prompt(None, "two")
            .is_none_or(|note| !note.contains("::next"))
    );
}
