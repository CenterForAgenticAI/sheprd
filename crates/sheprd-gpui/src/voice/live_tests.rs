//! Real speech requests, opt-in: each provider whose key is in
//! `SHEPRD_VOICE_LIVE_<PROVIDER>` (such as `SHEPRD_VOICE_LIVE_GEMINI`) is
//! asked for two sentences, decoded without playing, and timed. They bill
//! the account, so they run only with `--ignored`. A provider at an address
//! of the user's own also reads `SHEPRD_VOICE_LIVE_<PROVIDER>_ADDRESS`, and
//! is skipped while that is unset, as it is skipped without a key.
#![allow(clippy::unwrap_used, clippy::print_stderr)]
use super::{Account, Provider, http_agent_lenient, request_speech, stream};
use rodio::Source;
use std::time::{Duration, Instant};

#[test]
#[ignore = "bills the provider accounts named in SHEPRD_VOICE_LIVE_*"]
fn every_configured_provider_streams_speech() {
    let mut tried = 0;
    for provider in Provider::ALL {
        let name = format!("SHEPRD_VOICE_LIVE_{}", provider.name().to_uppercase());
        let Ok(key) = std::env::var(&name) else {
            continue;
        };
        // A service at an address the user names has nothing to ask until
        // one is named, so it is skipped like a provider with no key.
        let address = if provider.needs_address() {
            match std::env::var(format!("{name}_ADDRESS")) {
                Ok(address) => Some(address),
                Err(_) => continue,
            }
        } else {
            None
        };
        tried += 1;
        let account = Account {
            provider,
            voice: provider.default_voice().into(),
            key: secrecy::SecretString::from(key).into(),
            address,
            model: None,
        };
        let start = Instant::now();
        let audio = request_speech(&account, super::SAMPLE, &http_agent_lenient(60))
            .unwrap_or_else(|err| panic!("{}: {err}", provider.name()));
        let mut first = None;
        let mut seconds = 0.0;
        stream::decode(audio, |block| {
            first.get_or_insert_with(|| start.elapsed());
            let (rate, channels) = (block.sample_rate().get(), block.channels().get());
            seconds += block.count() as f64 / f64::from(rate) / f64::from(channels);
            true
        })
        .unwrap_or_else(|err| panic!("{}: {err}", provider.name()));
        let first = first.unwrap_or_else(|| panic!("{}: no audio", provider.name()));
        eprintln!(
            "{}: first audio after {first:?}, {seconds:.1} s of speech in {:?}",
            provider.name(),
            start.elapsed()
        );
        assert!(seconds > 1.0, "{}: only {seconds} s", provider.name());
        assert!(first < Duration::from_secs(10));
    }
    assert!(tried > 0, "set SHEPRD_VOICE_LIVE_<PROVIDER> to a key");
}
