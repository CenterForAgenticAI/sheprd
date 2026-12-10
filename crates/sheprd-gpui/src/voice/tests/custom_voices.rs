//! The Custom provider invents no voices: the listing of the user's own
//! server is the whole list.

use super::*;

#[test]
fn a_custom_provider_invents_no_voices_of_its_own() {
    // A server of the user's own defines which voices exist, so the
    // dialog offers none until Discover or the per-model refresh asks
    // the server; a fabricated default like "alloy" may not be served.
    assert!(choices(Provider::Custom).is_empty());
    // Named services keep the lists they curate.
    assert!(!choices(Provider::OpenAI).is_empty());
    assert!(!choices(Provider::Gemini).is_empty());
}
