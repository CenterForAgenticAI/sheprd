//! The typed-model flow: text landing in the model field re-asks the service
//! which voices that model serves, and the voice the previous list supplied
//! does not survive the switch.

#![allow(clippy::unwrap_used)]

// No glob imports here: the parent module globs gpui's root, which re-exports
// a `test` attribute macro, and a glob would put that name in scope so the
// `#[test]` the `#[gpui::test]` expansion emits re-expands it forever.
use crate::settings_window::tests::skill_fixture;
use crate::voice::{Account, Provider, choices};
use gpui::TestAppContext;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[gpui::test]
fn typing_a_model_re_asks_which_voices_it_serves(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    // A stand-in server that answers every voice listing asked of it and
    // records the requests, so the test sees what the typed model asked.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let recorded = asked.clone();
    thread::spawn(move || {
        // Answer listings until the queries stop arriving, so a storm of
        // per-keystroke queries cannot spin the thread forever.
        let mut quiet_since = Instant::now();
        loop {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    quiet_since = Instant::now();
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        let mut byte = [0];
                        if socket.read_exact(&mut byte).is_err() {
                            break;
                        }
                        head.push(byte[0]);
                    }
                    recorded
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&head).into_owned());
                    let body = br#"{"data":["alloy"]}"#.to_vec();
                    let _ = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(&body);
                    let _ = socket.flush();
                }
                Err(_) => {
                    if quiet_since.elapsed() > Duration::from_secs(3) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
            }
        }
    });
    // The state a provider pick leaves: a service at an address of the user's
    // own, its curated list gone, and a voice chosen under the old model's
    // list still in the field.
    let address = format!("http://127.0.0.1:{port}/v1");
    view.update(cx, |view, cx| {
        view.voice.provider = Provider::Custom;
        view.voice.choices = choices(Provider::Custom);
        view.voice.address.update(cx, |field, cx| {
            field.set_text_at(&address, address.len(), cx);
        });
        view.voice.voice.update(cx, |field, cx| {
            field.set_text_at("alloy", "alloy".len(), cx);
        });
    });
    // Text landing in the model field emits the `Changed` typed keystrokes
    // emit; that is what re-asks the service.
    view.update(cx, |view, cx| {
        view.voice.model.update(cx, |field, cx| {
            field.set_text_at("tts-1", "tts-1".len(), cx);
        });
    });
    // Wait for the query to reach the stand-in server and its answer to land.
    for _ in 0..100 {
        cx.run_until_parked();
        let reached = asked
            .lock()
            .unwrap()
            .iter()
            .any(|q| q.contains("/audio/voices") && q.contains("model=tts-1"));
        let applied = view.read_with(cx, |view, _| view.voice.choices.len() == 1);
        if reached && applied {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let asked = asked.lock().unwrap();
    assert!(
        asked
            .iter()
            .any(|q| q.contains("/audio/voices") && q.contains("model=tts-1")),
        "the typed model never reached the server: {asked:?}"
    );
    // The voice the old list supplied is gone, and the voices this model
    // serves are what the picker now offers.
    view.read_with(cx, |view, cx| {
        assert!(view.voice.voice.read(cx).text().is_empty());
        assert_eq!(view.voice.choices.len(), 1);
        assert_eq!(view.voice.choices[0].voice_id, "alloy");
    });
}

/// Review (P1-1): a plain notification on the model field — a click, a
/// cursor move, the owner's quiet sync — must not re-ask which voices the
/// model serves or drop the voice the field holds. Only a change of the
/// model's own text may.
#[gpui::test]
fn a_plain_notification_keeps_the_chosen_voice(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    // A Custom account whose voice is already chosen and whose model field
    // is in sync with it.
    view.update(cx, |view, cx| {
        view.voice.provider = Provider::Custom;
        view.voice.choices = choices(Provider::Custom);
        view.voice.address.update(cx, |field, cx| {
            field.set_text_at("http://127.0.0.1:1/v1", "http://127.0.0.1:1/v1".len(), cx);
        });
        view.voice.voice.update(cx, |field, cx| {
            field.set_text_at("alloy", "alloy".len(), cx);
        });
        view.voice.model.update(cx, |field, cx| {
            field.set_text_quiet("tts-1", cx);
        });
    });
    let queries = view.read_with(cx, |view, _| view.voice.model_queries);
    // A notification without a text change.
    view.update(cx, |view, cx| {
        view.voice.model.update(cx, |_, cx| cx.notify())
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.voice.model_queries, queries, "a notify re-asked");
        assert_eq!(
            view.voice.voice.read(cx).text(),
            "alloy",
            "the chosen voice was dropped"
        );
    });
}

/// Review (P2-4): a voice reply that left under one account must not land
/// after the account changed — here, a provider switch while the query is
/// still in flight.
#[gpui::test]
fn a_reply_from_a_provider_no_longer_chosen_is_discarded(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    // A stand-in server that records the query and then holds the answer a
    // second, so it can only land after the switch below.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let asked = Arc::new(Mutex::new(false));
    let recorded = asked.clone();
    thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        let mut byte = [0];
                        if socket.read_exact(&mut byte).is_err() {
                            break;
                        }
                        head.push(byte[0]);
                    }
                    *recorded.lock().unwrap() = true;
                    thread::sleep(Duration::from_secs(1));
                    let body = br#"{"data":["alloy"]}"#.to_vec();
                    let _ = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(&body);
                    let _ = socket.flush();
                    return;
                }
                Err(_) => thread::sleep(Duration::from_millis(20)),
            }
        }
    });
    let address = format!("http://127.0.0.1:{port}/v1");
    view.update(cx, |view, cx| {
        view.voice.provider = Provider::Custom;
        view.voice.choices = choices(Provider::Custom);
        view.voice.address.update(cx, |field, cx| {
            field.set_text_at(&address, address.len(), cx);
        });
        // Typing the model starts the voice query.
        view.voice.model.update(cx, |field, cx| {
            field.set_text_at("tts-1", "tts-1".len(), cx);
        });
    });
    // Wait for the query to reach the stand-in server before switching.
    for _ in 0..100 {
        cx.run_until_parked();
        if *asked.lock().unwrap() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(*asked.lock().unwrap(), "the query never reached the server");
    // The user picks another provider while the held answer is in flight.
    view.update(cx, |view, cx| view.select_provider(Provider::OpenAI, cx));
    // Let the answer arrive and be processed, however long that takes.
    thread::sleep(Duration::from_millis(1500));
    cx.run_until_parked();
    // The answer from the account no longer chosen did not land: the picker
    // still offers the new provider's own voices, and it is free.
    let expected: Vec<String> = choices(Provider::OpenAI)
        .iter()
        .map(|choice| choice.voice_id.clone())
        .collect();
    view.read_with(cx, |view, _| {
        let landed: Vec<String> = view
            .voice
            .choices
            .iter()
            .map(|choice| choice.voice_id.clone())
            .collect();
        assert_eq!(landed, expected, "the old account's reply landed");
        assert!(!view.voice.refreshing_voices, "the picker stayed disabled");
    });
}

/// Review (P2, re-review): restoring a saved Custom account fills the address
/// and then immediately asks the saved server which voices its model serves.
/// GPUI queues a field's `Changed` until the outermost update returns, so the
/// restore has to be quiet: a queued `Changed` would bump the account epoch
/// after the query captured it, and the saved server's own answer would be
/// discarded, leaving the picker empty.
#[gpui::test]
fn a_restored_custom_account_keeps_the_answer_to_its_own_query(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    // A stand-in server that answers the voice query with two voices.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            if socket.read_exact(&mut byte).is_err() {
                break;
            }
            head.push(byte[0]);
        }
        let body = br#"{"data":["alloy","echo"]}"#.to_vec();
        let _ = write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = socket.write_all(&body);
        let _ = socket.flush();
    });
    let url = format!("http://{address}/v1");
    view.update(cx, |view, cx| {
        // Restored through the one update a chooser click performs, exactly
        // as opening the page with a saved account does.
        view.voice.saved = Some(Account {
            provider: Provider::Custom,
            voice: "alloy".to_owned(),
            key: secrecy::SecretString::from("").into(),
            address: Some(url.clone()),
            model: Some("tts-1".to_owned()),
        });
        view.select_provider(Provider::Custom, cx);
    });
    // Let the query reach the stand-in server and its answer be processed.
    for _ in 0..100 {
        cx.run_until_parked();
        thread::sleep(Duration::from_millis(20));
        if view.read_with(cx, |view, _| {
            view.voice.choices.len() == 2 && !view.voice.refreshing_voices
        }) {
            break;
        }
    }
    server.join().unwrap();
    let landed: Vec<String> = view.read_with(cx, |view, _| {
        view.voice
            .choices
            .iter()
            .map(|choice| choice.voice_id.clone())
            .collect()
    });
    assert_eq!(
        landed,
        vec!["alloy".to_owned(), "echo".to_owned()],
        "the saved server's answer was discarded"
    );
}
