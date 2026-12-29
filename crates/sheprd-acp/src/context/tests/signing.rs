use crate::context::{Context, Facts, Prompts, Told};
use sheprd_chat_protocol::{Device, Origin, Via};

const GUIDE: &str = "How commits are signed here.\n";

fn context(signing: Option<&str>) -> Context {
    Context::new(Prompts::default(), Facts::default(), Told::default())
        .with_signing(signing.map(Into::into))
}

#[test]
fn the_signing_note_is_sent_with_the_place_and_only_where_something_signs() {
    let phone = Origin::new(Device::PhoneApp, Via::Relay);
    let mut signed = context(Some(GUIDE));
    let first = signed.before_prompt(Some(phone.clone()), "one").unwrap();
    assert!(first.contains(GUIDE.trim()), "{first}");
    // It corrects what the place says of hardware keys, so it comes after.
    assert!(first.find(GUIDE.trim()) > first.find("hardware key"));
    // Said once, not before every message.
    let second = signed.before_prompt(Some(phone.clone()), "two");
    assert!(!second.unwrap_or_default().contains(GUIDE.trim()));

    let without = context(None).before_prompt(Some(phone), "one").unwrap();
    assert!(!without.contains(GUIDE.trim()));
}
