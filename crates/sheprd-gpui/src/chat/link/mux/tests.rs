use super::*;
use sheprd_chat_protocol::mux::MAX_STREAMS;
use std::{
    io::{Read, Write},
    sync::atomic::{AtomicUsize, Ordering},
};

const ID: &str = "0123456789abcdef0123456789abcdef";

fn endpoint() -> EndpointId {
    ID.parse().unwrap()
}

fn shell(script: &str) -> Command {
    let mut command = sheprd_client::new_command("/bin/sh");
    command.args(["-c", script]);
    command
}

/// A client multiplexer greeted by an echoing host over pipes.
fn echoing() -> Mux {
    let (client, host) = (Mux::client(), Mux::host(MAX_STREAMS));
    let (from_client, to_host) = std::io::pipe().unwrap();
    let (from_host, to_client) = std::io::pipe().unwrap();
    for (mux, reader, writer) in [
        (client.clone(), from_host, to_host),
        (host.clone(), from_client, to_client),
    ] {
        let receiver = mux.clone();
        thread::spawn(move || receiver.receive_loop(reader));
        thread::spawn(move || mux.send_loop(writer));
    }
    thread::spawn(move || {
        while let Some((_, stream)) = host.accept() {
            thread::spawn(move || {
                let _ = std::io::copy(&mut stream.clone(), &mut stream.clone());
                stream.close();
            });
        }
    });
    client.wait_hello(Duration::from_secs(5)).unwrap();
    client
}

fn expect_stream(opened: Opened) -> Stream {
    match opened {
        Opened::Stream(stream) => stream,
        other => panic!("expected multiplexed stream, got {other:?}"),
    }
}

#[test]
fn chats_on_one_host_share_one_multiplexer() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);
    let start = || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    };
    assert!(!registry.multiplexed("host"));
    let first = expect_stream(registry.open("host", &endpoint(), 0, start));
    // Its chats may now attach as many as it carries.
    assert!(registry.multiplexed("host"));
    let second = expect_stream(registry.open("host", &endpoint(), 0, start));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert_ne!(first.id(), second.id());
    second.clone().write_all(b"hi").unwrap();
    let mut back = [0; 2];
    second.clone().read_exact(&mut back).unwrap();
    assert_eq!(&back, b"hi");
    // Another host gets its own.
    expect_stream(registry.open("other", &endpoint(), 0, start));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

#[test]
fn a_host_that_refuses_falls_back_without_asking_again() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);
    let refuse = || {
        starts.fetch_add(1, Ordering::SeqCst);
        Err(Failed::Refused)
    };
    assert!(matches!(
        registry.open("old", &endpoint(), 0, refuse),
        Opened::Direct
    ));
    assert!(matches!(
        registry.open("old", &endpoint(), 0, refuse),
        Opened::Direct
    ));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert!(!registry.multiplexed("old"));
}

#[test]
fn an_ended_multiplexer_is_started_again() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);
    let start = || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    };
    let stream = expect_stream(registry.open("host", &endpoint(), 0, start));
    {
        let hosts = registry.hosts.lock().unwrap();
        let Slot::Up { mux, .. } = &*hosts["host"].lock().unwrap() else {
            panic!("no multiplexer");
        };
        mux.shutdown();
    }
    assert_eq!(stream.clone().read(&mut [0; 1]).unwrap(), 0);
    expect_stream(registry.open("host", &endpoint(), 0, start));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

#[test]
fn an_older_program_is_told_from_an_unreachable_host() {
    // An older `sheprd-acp` takes `multiplex` for an agent and exits 2.
    let refused = spawn(shell("echo 'unknown agent' >&2; exit 2"), ()).unwrap_err();
    assert!(matches!(refused, Failed::Refused));
    // Output that is no greeting, such as a login banner, is no multiplexer.
    let chatter = spawn(shell("echo welcome; exit 0"), ()).unwrap_err();
    assert!(matches!(chatter, Failed::Refused));
    // `ssh` itself failing says nothing about the host's program.
    let unreachable = spawn(shell("exit 255"), ()).unwrap_err();
    assert!(matches!(unreachable, Failed::Unreachable));
}

#[test]
fn a_greeting_host_multiplexes() {
    // A host's greeting by hand, then it waits for frames. The shell stays
    // to hold its stdout open: `exec cat >/dev/null` would close the only
    // writer, and the multiplexer would end on that end of file, racing
    // the check below.
    let hello = r"\001\000\000\000\000\020\000\000\000SHEPRDMX\001\000\000\000\100\000\000\000";
    let mux = spawn(shell(&format!("printf '{hello}'; cat >/dev/null")), ()).unwrap();
    assert!(!mux.is_ended());
    mux.shutdown();
}

#[test]
fn a_reconnected_host_gets_a_new_multiplexer() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);
    let start = || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    };
    let before = expect_stream(registry.open("host", &endpoint(), 0, start));
    // The target may name another machine now: new chats go there.
    let after = expect_stream(registry.open("host", &endpoint(), 1, start));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    // A chat attached before keeps its stream on the old one.
    before.clone().write_all(b"old").unwrap();
    let mut back = [0; 3];
    before.clone().read_exact(&mut back).unwrap();
    assert_eq!(&back, b"old");
    after.clone().write_all(b"new").unwrap();
    after.clone().read_exact(&mut back).unwrap();
    assert_eq!(&back, b"new");
    expect_stream(registry.open("host", &endpoint(), 1, start));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

#[test]
fn waiting_for_a_shared_login_does_not_fall_back_or_block_reconnect() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);
    let wait = || {
        starts.fetch_add(1, Ordering::SeqCst);
        Err(Failed::NoSharedLogin)
    };
    assert!(matches!(
        registry.open("relay", &endpoint(), 0, wait),
        Opened::WaitForShared
    ));
    // Concurrent chats share the wait instead of hammering start or dialing directly.
    assert!(matches!(
        registry.open("relay", &endpoint(), 0, wait),
        Opened::WaitForShared
    ));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert!(!registry.multiplexed("relay"));
    // Once the host reconnects, the multiplexer starts at once.
    expect_stream(registry.open("relay", &endpoint(), 1, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    }));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    assert!(registry.multiplexed("relay"));
}

#[test]
fn an_unreachable_multiplexer_retries_immediately_after_reconnect() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);
    assert!(matches!(
        registry.open("host", &endpoint(), 0, || {
            starts.fetch_add(1, Ordering::SeqCst);
            Err(Failed::Unreachable)
        }),
        Opened::Direct
    ));
    assert!(matches!(
        registry.open("host", &endpoint(), 0, || {
            starts.fetch_add(1, Ordering::SeqCst);
            Ok(echoing())
        }),
        Opened::Direct
    ));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    // A new connection generation clears the transient retry hold.
    expect_stream(registry.open("host", &endpoint(), 1, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    }));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

#[test]
fn open_report_distinguishes_failed_starts_from_backoff() {
    let registry = Registry::default();

    let first_unreachable =
        registry.open_detailed("unreachable", &endpoint(), Priority::High, 0, || {
            Err(Failed::Unreachable)
        });
    assert!(first_unreachable.started_mux);
    assert_eq!(first_unreachable.reason, "start_failed");
    let second_unreachable =
        registry.open_detailed("unreachable", &endpoint(), Priority::High, 0, || {
            Ok(echoing())
        });
    assert!(!second_unreachable.started_mux);
    assert_eq!(second_unreachable.reason, "direct_backoff");

    let first_refused = registry.open_detailed("old", &endpoint(), Priority::High, 0, || {
        Err(Failed::Refused)
    });
    assert!(first_refused.started_mux);
    assert_eq!(first_refused.reason, "start_refused");
    let second_refused =
        registry.open_detailed("old", &endpoint(), Priority::High, 0, || Ok(echoing()));
    assert!(!second_refused.started_mux);
    assert_eq!(second_refused.reason, "refused_backoff");

    let first_wait = registry.open_detailed("relay", &endpoint(), Priority::High, 0, || {
        Err(Failed::NoSharedLogin)
    });
    assert!(first_wait.started_mux);
    assert_eq!(first_wait.reason, "no_shared_login");
    let second_wait =
        registry.open_detailed("relay", &endpoint(), Priority::High, 0, || Ok(echoing()));
    assert!(!second_wait.started_mux);
    assert_eq!(second_wait.reason, "wait_for_shared");

    let ended = registry.open_detailed("ended", &endpoint(), Priority::High, 0, || {
        let mux = echoing();
        mux.shutdown();
        Ok(mux)
    });
    assert!(ended.started_mux);
    assert_eq!(ended.reason, "mux_ended");
}

#[test]
fn prewarm_starts_mux_once_and_subsequent_open_reuses_it() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);
    assert!(registry.needs_warm("host", 0));
    assert!(registry.warm_with("host", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    }));
    assert!(registry.multiplexed("host"));
    assert!(!registry.needs_warm("host", 0));
    // Re-warming the same generation is a no-op.
    assert!(registry.warm_with("host", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    }));
    assert_eq!(starts.load(Ordering::SeqCst), 1);

    // Opening a chat stream reuses the pre-warmed mux without restarting it.
    let report = registry.open_detailed("host", &endpoint(), Priority::High, 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    });
    assert!(!report.started_mux);
    assert_eq!(report.reason, "opened");
    assert_eq!(starts.load(Ordering::SeqCst), 1);

    // A new SSH generation needs warming again.
    assert!(registry.needs_warm("host", 1));
}

#[test]
fn prewarm_respects_backoff_refusal_relay_wait_and_deduplication() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);

    // Relay host with no shared login enters Wait backoff.
    assert!(!registry.warm_with("relay", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Err(Failed::NoSharedLogin)
    }));
    assert!(!registry.needs_warm("relay", 0));
    assert!(!registry.try_begin_warm("relay", 0));
    // New generation clears the Wait hold.
    assert!(registry.needs_warm("relay", 1));

    // Refused host enters Direct backoff and marks refused.
    assert!(!registry.warm_with("old", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Err(Failed::Refused)
    }));
    assert!(registry.refused("old"));
    assert!(!registry.needs_warm("old", 0));
    assert!(!registry.needs_warm("old", 1));

    // Deduplication prevents concurrent background warm threads for the same host+gen.
    assert!(registry.try_begin_warm("fresh", 0));
    assert!(!registry.try_begin_warm("fresh", 0));
    registry.finish_warm("fresh", 0);
    assert!(registry.try_begin_warm("fresh", 0));
    registry.finish_warm("fresh", 0);
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

#[test]
fn prewarm_does_not_respawn_a_mux_that_greets_and_exits_in_same_generation() {
    let registry = Registry::default();
    let starts = AtomicUsize::new(0);

    // Case 1: mux greets and is already ended when warm_with stores it.
    assert!(!registry.warm_with("flaky-immediate", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        let mux = echoing();
        mux.shutdown();
        Ok(mux)
    }));
    assert!(!registry.multiplexed("flaky-immediate"));
    assert!(!registry.needs_warm("flaky-immediate", 0));
    assert!(!registry.warm_with("flaky-immediate", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    }));
    assert_eq!(starts.load(Ordering::SeqCst), 1);

    // Case 2: mux greets cleanly, then exits shortly afterwards (hostile/broken remote).
    assert!(registry.warm_with("flaky-later", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    }));
    {
        let hosts = registry.hosts.lock().unwrap();
        let Slot::Up { mux, .. } = &*hosts["flaky-later"].lock().unwrap() else {
            panic!("expected Slot::Up");
        };
        mux.shutdown();
    }
    // Poll loop must not respawn prewarm in the same generation.
    assert!(!registry.needs_warm("flaky-later", 0));
    assert!(!registry.warm_with("flaky-later", 0, || {
        starts.fetch_add(1, Ordering::SeqCst);
        Ok(echoing())
    }));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    // A new SSH connection generation is allowed to prewarm again.
    assert!(registry.needs_warm("flaky-later", 1));
}
