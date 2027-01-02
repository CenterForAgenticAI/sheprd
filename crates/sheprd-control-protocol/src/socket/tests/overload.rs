use crate::{
    protocol::{
        Call,
        locks::{LockOp, LockProvenance},
    },
    socket::tests::*,
};

fn lock(op: LockOp) -> Request {
    Request::Lock(Call {
        caller: Caller {
            pane_id: Some("w_1:p1".into()),
            ..Caller::default()
        },
        op,
    })
}

#[test]
fn long_waits_leave_room_for_a_claim_and_its_release() {
    let address = address();
    let server = Server::bind(&address.path).unwrap();
    let start = |request: Request| {
        let path = address.path.clone();
        thread::spawn(move || call(&path, &request).unwrap())
    };
    let feedback = Request::Feedback(FeedbackRequest {
        pane_id: "w_1:p1".into(),
        daemon_socket: None,
        wait_seconds: 30,
        via: None,
    });
    let mut parked = Vec::new();
    for _ in 0..CONNECTIONS - 2 {
        let worker = start(feedback.clone());
        parked.push((worker, server.next().unwrap()));
    }
    // A refused request must never reach the UI, even after a slot frees up.
    let refused = start(feedback);
    assert!(matches!(
        refused.join().unwrap(),
        Response::Error {
            code: ErrorCode::Busy,
            ..
        }
    ));
    let claim = lock(LockOp::Claim {
        paths: vec!["/repo".into()],
        wait_seconds: 5,
        reason: None,
        provenance: LockProvenance::Manual,
    });
    let worker = start(claim.clone());
    let incoming = server.next().unwrap();
    assert_eq!(incoming.request, claim);
    parked.push((worker, incoming));
    let release = lock(LockOp::Release {
        paths: vec![],
        all: true,
        hook_only: false,
    });
    let worker = start(release.clone());
    let incoming = server.next().unwrap();
    assert_eq!(incoming.request, release);
    incoming.respond(Response::done("released"));
    assert_eq!(worker.join().unwrap(), Response::done("released"));
    for (worker, incoming) in parked {
        incoming.respond(Response::done("finished"));
        assert_eq!(worker.join().unwrap(), Response::done("finished"));
    }
    assert!(server.drain().next().is_none());
}

#[test]
fn unresolved_paths_cannot_take_the_last_release_slot() {
    let address = address();
    let server = Server::bind(&address.path).unwrap();
    let start = |op| {
        let path = address.path.clone();
        thread::spawn(move || call_once(&path, &lock(op)).unwrap())
    };
    let paths = || vec!["/repo".into()];
    let claim = |wait_seconds| LockOp::Claim {
        paths: paths(),
        wait_seconds,
        reason: None,
        provenance: LockProvenance::Manual,
    };
    let mut pending = Vec::new();
    for _ in 0..CONNECTIONS - 2 {
        let worker = start(claim(30));
        pending.push((worker, server.next().unwrap()));
    }
    // Hold a real zero-wait request at the UI while its paths are unresolved.
    let check = start(LockOp::Check { paths: paths() });
    pending.push((check, server.next().unwrap()));
    for op in [
        claim(30),
        claim(0),
        LockOp::Check { paths: paths() },
        LockOp::List {
            root: Some("/repo".into()),
            all: false,
            include_recent: false,
        },
        LockOp::Release {
            paths: paths(),
            all: false,
            hook_only: false,
        },
        LockOp::Unlock {
            paths: paths(),
            force: true,
        },
    ] {
        assert!(matches!(
            start(op).join().unwrap(),
            Response::Error {
                code: ErrorCode::Busy,
                ..
            }
        ));
    }
    let release = LockOp::Release {
        paths: vec![],
        all: true,
        hook_only: true,
    };
    let worker = start(release.clone());
    let incoming = server.next().unwrap();
    assert_eq!(incoming.request, lock(release));
    incoming.respond(Response::done("released"));
    assert_eq!(worker.join().unwrap(), Response::done("released"));
    for (worker, incoming) in pending {
        incoming.respond(Response::done("finished"));
        assert_eq!(worker.join().unwrap(), Response::done("finished"));
    }
}

#[test]
fn bursts_fit_one_event_per_connection_but_drain_in_bounded_fifo_batches() {
    let (queue, requests) = mpsc::sync_channel(QUEUE);
    let server = Server {
        path: PathBuf::new(),
        requests,
    };
    let mut answers = Vec::new();
    for index in 0..CONNECTIONS {
        let (incoming, answer) = Incoming::relayed(open(&format!("https://a.test/{index}")));
        queue.try_send(Event::Request(incoming)).unwrap();
        answers.push(answer);
    }
    let (_address, stream, _client) = pair();
    let waiting = AtomicUsize::new(0);
    assert!(matches!(
        dispatch(
            &lock(LockOp::Claim {
                paths: vec!["/repo".into()],
                wait_seconds: 5,
                reason: None,
                provenance: LockProvenance::Manual,
            }),
            &queue,
            &stream,
            &waiting
        ),
        Response::Error {
            code: ErrorCode::Busy,
            ..
        }
    ));
    assert_eq!(waiting.load(Ordering::Relaxed), 0);
    let mut count = 0;
    while count < CONNECTIONS {
        let batch: Vec<_> = server.drain().collect();
        assert_eq!(batch.len(), EVENTS_PER_TICK.min(CONNECTIONS - count));
        for event in batch {
            let Event::Request(incoming) = event else {
                panic!("expected request")
            };
            assert_eq!(incoming.request, open(&format!("https://a.test/{count}")));
            incoming.respond(Response::done("ok"));
            assert_eq!(answers[count].poll(), Some(Response::done("ok")));
            count += 1;
        }
    }
    assert!(server.drain().next().is_none());
}

#[test]
fn silent_peer_is_a_transport_timeout_not_a_busy_reply() {
    let address = address();
    let listener = transport::Listener::bind(&address.path).unwrap();
    let client = transport::connect(&address.path, IO_TIMEOUT, Duration::from_millis(20)).unwrap();
    let _silent = listener.accept().unwrap();
    let error = exchange(&client, &open("https://a.test/")).unwrap_err();
    assert!(
        matches!(&error, crate::Error::Io(source) if source.kind() == std::io::ErrorKind::TimedOut)
    );
    assert!(error.to_string().contains("outcome unknown"));
}

#[cfg(unix)]
#[test]
fn a_connection_refusal_can_arrive_before_the_client_writes() {
    let (_address, server, client) = pair();
    refuse(&server);
    drop(server);
    assert!(matches!(
        exchange(&client, &open("https://a.test/")),
        Ok(Response::Error {
            code: ErrorCode::Busy,
            ..
        })
    ));

    let (_address, server, client) = pair();
    drop(server);
    assert!(matches!(
        exchange(&client, &open("https://a.test/")),
        Err(crate::Error::Io(error)) if error.kind() == std::io::ErrorKind::BrokenPipe
    ));
}

#[test]
fn expired_queued_request_is_dead_even_if_the_worker_has_not_run() {
    let (incoming, answer) = Incoming::relayed(lock(LockOp::Release {
        paths: vec![],
        all: true,
        hook_only: false,
    }));
    let received = incoming.received_at();
    incoming.reply.lock().unwrap().deadline = Some(received);
    assert!(!incoming.is_live());
    let response = Response::done("late");
    assert_eq!(incoming.try_respond(response.clone()), Err(response));
    assert!(answer.poll().is_none());
}

#[test]
fn short_lock_commands_recover_after_a_full_queue_drains() {
    for op in [
        LockOp::Check {
            paths: vec!["/repo".into()],
        },
        LockOp::List {
            root: None,
            all: true,
            include_recent: true,
        },
        LockOp::Release {
            paths: vec![],
            all: true,
            hook_only: true,
        },
    ] {
        let address = address();
        let listener = transport::Listener::bind(&address.path).unwrap();
        let (queue, events) = mpsc::sync_channel(1);
        let (earlier, _answer) = Incoming::relayed(open("https://a.test/"));
        queue.try_send(Event::Request(earlier)).unwrap();
        let request = lock(op);
        let client = thread::spawn({
            let path = address.path.clone();
            let request = request.clone();
            move || call(&path, &request)
        });
        // Serve the first request against a genuinely full queue, then
        // free the slot before handling the client's next connection.
        let mut first = listener.accept().unwrap();
        first.prepare(IO_TIMEOUT).unwrap();
        serve(&first, &queue, &AtomicUsize::new(0));
        drop(first);
        assert!(matches!(events.try_recv(), Ok(Event::Request(_))));
        let worker = thread::spawn(move || {
            let mut second = listener.accept().unwrap();
            second.prepare(IO_TIMEOUT).unwrap();
            serve(&second, &queue, &AtomicUsize::new(0));
        });
        let Event::Request(incoming) = events.recv_timeout(IO_TIMEOUT).unwrap() else {
            panic!("expected lock request");
        };
        assert_eq!(incoming.request, request);
        incoming.respond(Response::done("ok"));
        assert_eq!(client.join().unwrap().unwrap(), Response::done("ok"));
        worker.join().unwrap();
    }
}
