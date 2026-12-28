//! How a session's QUIC windows follow what crosses it: larger for a
//! distant peer, and never at its connection's other sessions' expense.

use super::{
    quic::{
        connect_with, listen_request, quic_accept, quic_dial, quic_listen, quic_message, status,
    },
    *,
};
use crate::{
    RouteId,
    quic::{BASE, EXTRA, Need, SESSION, Way, Window, client_transport},
    wire::{Message, Status},
};
use futures_util::FutureExt as _;
use quinn::{Connection, SendStream, VarInt};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::{net::UdpSocket, time::Instant};

/// Half the round trip [`far`] adds.
const DELAY: Duration = Duration::from_millis(30);

/// How much more than the small window is under way only once a session
/// outgrew it, headers and what is sent again included.
const GAIN: f64 = 1.5;

/// How long a session has to get there.
const PATIENCE: Duration = Duration::from_secs(30);

/// The bytes on their way in one direction.
#[derive(Default)]
struct Crossing {
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Crossing {
    fn left(&self, bytes: usize) {
        let now = self.now.fetch_add(bytes, Ordering::Relaxed) + bytes;
        self.most.fetch_max(now, Ordering::Relaxed);
    }

    fn arrived(&self, bytes: usize) {
        self.now.fetch_sub(bytes, Ordering::Relaxed);
    }
}

/// An address that leads to `relay`, a long way off: every datagram takes
/// [`DELAY`] each way. With it, what crosses toward the relay and back.
async fn far(relay: SocketAddr) -> (SocketAddr, [Arc<Crossing>; 2]) {
    let front = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let address = front.local_addr().unwrap();
    let crossings: [Arc<Crossing>; 2] = [Arc::default(), Arc::default()];
    let [there, here] = crossings.clone();
    tokio::spawn(async move {
        let mut lanes: HashMap<SocketAddr, tokio::sync::mpsc::UnboundedSender<_>> = HashMap::new();
        let mut datagram = vec![0; 65_536];
        while let Ok((length, client)) = front.recv_from(&mut datagram).await {
            let sent = (Instant::now() + DELAY, datagram[..length].to_vec());
            there.left(length);
            if let Some(lane) = lanes.get(&client) {
                let _ = lane.send(sent);
                continue;
            }
            let back = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let lane = later(Arc::clone(&back), relay, Arc::clone(&there));
            let answers = later(Arc::clone(&front), client, Arc::clone(&here));
            let here = Arc::clone(&here);
            tokio::spawn(async move {
                let mut datagram = vec![0; 65_536];
                while let Ok(length) = back.recv(&mut datagram).await {
                    here.left(length);
                    let _ = answers.send((Instant::now() + DELAY, datagram[..length].to_vec()));
                }
            });
            let _ = lane.send(sent);
            lanes.insert(client, lane);
        }
    });
    (address, crossings)
}

/// Sends what it is given to `to`, each at its time.
fn later(
    socket: Arc<UdpSocket>,
    to: SocketAddr,
    crossing: Arc<Crossing>,
) -> tokio::sync::mpsc::UnboundedSender<(Instant, Vec<u8>)> {
    let (lane, mut due) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    tokio::spawn(async move {
        while let Some((at, datagram)) = due.recv().await {
            tokio::time::sleep_until(at).await;
            crossing.arrived(datagram.len());
            let _ = socket.send_to(&datagram, to).await;
        }
    });
    lane
}

/// Writes until the relay takes no more for a while.
async fn fill(send: &mut SendStream) -> usize {
    let chunk = vec![7; 16 * 1024];
    let mut written = 0;
    while let Ok(wrote) = tokio::time::timeout(Duration::from_millis(700), send.write(&chunk)).await
    {
        written += wrote.unwrap();
    }
    written
}

/// A phone that takes hardly any bytes it has not read.
async fn small_phone(relay: &Relay) -> Connection {
    let mut transport = client_transport();
    transport
        .stream_receive_window(VarInt::from_u32(16 * 1024))
        .receive_window(VarInt::from_u32(16 * 1024));
    connect_with(relay.quic, relay.pin, transport)
        .await
        .unwrap()
}

/// Whether a distant phone, uploading or downloading, was given a larger
/// window within [`PATIENCE`], and had more under way than the small one
/// allows.
///
/// Windows only shows the first. Its timers wake [`later`] up to 16 ms late,
/// so datagrams come in bursts that overflow its sockets, and what is lost
/// holds a sender back however large its window is.
async fn outgrows(seed: u8, uploads: bool) -> bool {
    let relay = start_both(&options(Limits {
        session_bandwidth: 0,
        total_bandwidth: 0,
        ..Limits::default()
    }))
    .await;
    let key = signing_key(seed);
    let route = RouteId::of(key.verifying_key());
    let (listener, ..) = &quic_listen(&relay, &key).await;
    let (address, [there, here]) = far(relay.quic).await;
    let crossing = if uploads { there } else { here };
    let phone = connect_with(address, relay.pin, client_transport())
        .await
        .unwrap();
    let ((dialed, to_computer, from_computer), (to_phone, from_phone)) =
        tokio::join!(quic_dial(&phone, route), quic_accept(listener));
    assert_eq!(dialed, Status::Ok);
    let (mut send, mut recv, _open) = if uploads {
        (to_computer, from_phone, (to_phone, from_computer))
    } else {
        (to_phone, from_computer, (to_computer, from_phone))
    };
    let charged = || relay.hub.census().buffered_bytes;
    let small = charged();
    let writer = tokio::spawn(async move {
        let chunk = vec![1; 64 * 1024];
        while send.write_all(&chunk).await.is_ok() {}
    });
    let mut buffer = vec![0; 256 * 1024];
    let opened = Instant::now();
    let (mut widened, mut gain) = (false, 0.);
    while !(widened && (cfg!(windows) || gain > GAIN)) && opened.elapsed() < PATIENCE {
        recv.read(&mut buffer).await.unwrap().unwrap();
        widened |= charged() >= small + u64::from(EXTRA);
        gain = crossing.most.load(Ordering::Relaxed) as f64 / f64::from(BASE + SESSION);
    }
    println!(
        "uploads: {uploads}, widened: {widened}, gain {gain:.1} in {:?}",
        opened.elapsed()
    );
    writer.abort();
    widened && (cfg!(windows) || gain > GAIN)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_distant_session_outgrows_the_small_window() {
    // One at a time: together they compete for the processor, not the windows.
    assert!(outgrows(61, true).await, "uploading");
    assert!(outgrows(63, false).await, "downloading");
}

/// A computer listening that takes hardly any bytes it has not read.
async fn connect_small(
    relay: &Relay,
    key: &SigningKey,
) -> (Connection, SendStream, quinn::RecvStream) {
    let connection = small_phone(relay).await;
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    let request = listen_request(&connection, key, b"");
    send.write_all(&request.encode().unwrap()).await.unwrap();
    assert_eq!(status(&mut recv).await, Status::Ok);
    let message = Message::DialKeys(vec![public(&phone())]);
    assert_eq!(
        quic_message(&mut send, &mut recv, message).await,
        Status::Ok
    );
    (connection, send, recv)
}

/// A computer with one phone that stopped reading and one that did not.
///
/// `trickle` has the stopped one still read a little.
async fn stalled(max_buffer: u64, trickle: bool) -> (usize, bool) {
    let relay = start_both(&options(Limits {
        max_buffer,
        session_bandwidth: 0,
        ..Limits::default()
    }))
    .await;
    let key = signing_key(62);
    let route = RouteId::of(key.verifying_key());
    let (listener, mut control, mut answers) = quic_listen(&relay, &key).await;
    let phones = [small_phone(&relay).await, small_phone(&relay).await];
    let (dial, mut asleep) = tokio::join!(quic_dial(&phones[0], route), quic_accept(&listener));
    assert_eq!(dial.0, Status::Ok);
    let (awake, mut to_awake) = tokio::join!(quic_dial(&phones[1], route), quic_accept(&listener));
    let (dialed, _send, mut reading) = awake;
    assert_eq!(dialed, Status::Ok);

    let written = fill(&mut asleep.0).await;
    let (_status, _sleeper, mut sip) = dial;
    let sipping = tokio::spawn(async move {
        let mut little = [0; 1024];
        while trickle && matches!(sip.read(&mut little).await, Ok(Some(_))) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        std::future::pending::<()>().await;
        drop(sip);
    });
    tokio::time::sleep(Duration::from_secs(5)).await;
    let ended = matches!(asleep.0.write(&[7]).now_or_never(), Some(Err(_)));

    // The other session and the control stream still work.
    let payload = vec![9; 2 * 1024 * 1024];
    let mut received = vec![0; payload.len()];
    tokio::time::timeout(Duration::from_secs(10), async {
        let (sent, read) = tokio::join!(
            to_awake.0.write_all(&payload),
            reading.read_exact(&mut received)
        );
        sent.unwrap();
        read.unwrap();
        let message = Message::DialKeys(vec![public(&phone())]);
        let status = quic_message(&mut control, &mut answers, message).await;
        assert_eq!(status, Status::Ok);
    })
    .await
    .expect("a stalled session blocked its neighbours");
    assert_eq!(received, payload);
    sipping.abort();
    (written, ended)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_session_gets_room_rather_than_block_its_neighbours() {
    let (written, ended) = stalled(Limits::default().max_buffer, false).await;
    assert!(written > SESSION as usize, "{written}");
    assert!(!ended);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_session_ends_when_the_relay_has_no_room_for_it() {
    // Three connections and two sessions, and less than one stretch.
    let max = u64::from(3 * 2 * BASE + 4 * 2 * SESSION + EXTRA / 2);
    let ((_, asleep), (_, trickling)) = tokio::join!(stalled(max, false), stalled(max, true));
    assert!(asleep);
    assert!(trickling);
}

#[tokio::test]
async fn speed_takes_only_spare_budget_and_gives_it_back() {
    let relay = start_both(&options(Limits::default())).await;
    let connection = connect_with(relay.quic, relay.pin, client_transport())
        .await
        .unwrap();
    let address = "203.0.113.9".parse().unwrap();
    let share = Limits::default().max_buffer / 16;
    let mut session = Window::new(connection, address).widen(&relay.hub).unwrap();
    let others = relay.hub.reserve_buffer(address, share / 2).unwrap();
    // Half its share is taken: no more for speed, but some to make room.
    assert!(!session.stretch(Way::Receive, Need::Speed));
    assert!(session.stretch(Way::Receive, Need::Room));
    drop(others);
    assert!(session.stretch(Way::Send, Need::Speed));
    assert!(
        relay
            .hub
            .reserve_buffer(address, share - 2 * u64::from(EXTRA))
            .is_none()
    );
    drop(session);
    assert!(relay.hub.reserve_buffer(address, share).is_some());
}

/// What `address` holds of its share of the buffer budget.
fn charged(relay: &Relay, address: std::net::IpAddr) -> u64 {
    let share = Limits::default().max_buffer / 16;
    let unit = u64::from(SESSION);
    let free = (0..=share / unit)
        .rev()
        .find(|units| relay.hub.reserve_buffer(address, units * unit).is_some());
    share - free.unwrap() * unit
}

#[tokio::test]
async fn window_left_behind_is_charged_while_a_session_could_use_it() {
    let relay = start_both(&options(Limits::default())).await;
    let connection = connect_with(relay.quic, relay.pin, client_transport())
        .await
        .unwrap();
    let address = "203.0.113.10".parse().unwrap();
    let (session, extra) = (2 * u64::from(SESSION), u64::from(EXTRA));
    let window = Window::new(connection, address);

    // One after another takes over the same window, however many there are.
    for _ in 0..100 {
        drop(window.widen(&relay.hub).unwrap());
    }
    assert_eq!(charged(&relay, address), 0);
    let stays = window.widen(&relay.hub).unwrap();
    assert_eq!(charged(&relay, address), session);

    // What a stretched one leaves, the other could fill with one stream.
    let mut stretched = window.widen(&relay.hub).unwrap();
    assert!(stretched.stretch(Way::Receive, Need::Speed));
    assert_eq!(charged(&relay, address), 2 * session + extra);
    let before = std::time::Instant::now();
    drop(stretched);
    assert_eq!(charged(&relay, address), session + extra);

    // It is taken back a little at a time, as the peer sends as much more;
    // bytes from before settle nothing.
    stays.read(0, before);
    stays.read(extra, before);
    assert_eq!(charged(&relay, address), session + extra);
    for _ in 0..4 {
        stays.read(SESSION.into(), std::time::Instant::now());
    }
    assert_eq!(charged(&relay, address), session);
    drop(stays);
    assert_eq!(charged(&relay, address), 0);
}

#[tokio::test]
async fn window_left_behind_is_charged_to_any_open_stream() {
    let relay = start_both(&options(Limits::default())).await;
    let connection = connect_with(relay.quic, relay.pin, client_transport())
        .await
        .unwrap();
    let address = "203.0.113.11".parse().unwrap();
    let window = Window::new(connection, address);
    let sessions: Vec<_> = (0..10).map(|_| window.widen(&relay.hub).unwrap()).collect();
    drop(sessions);
    assert_eq!(charged(&relay, address), 0);

    // A request, or a listener's own stream, could fill one stream's worth.
    let opened = window.open(&relay.hub).unwrap();
    assert_eq!(charged(&relay, address), u64::from(SESSION + EXTRA));
    drop(opened);
    assert_eq!(charged(&relay, address), 0);

    // It is refused when the budget has no room for that.
    let share = Limits::default().max_buffer / 16;
    let others = relay
        .hub
        .reserve_buffer(address, share - u64::from(EXTRA))
        .unwrap();
    assert!(window.open(&relay.hub).is_none());
    drop(others);
    assert_eq!(charged(&relay, address), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn dials_that_came_to_nothing_leave_a_stream_no_more_room() {
    // Three connections and one session's two ends, and less than a stretch.
    let relay = start_both(&options(Limits {
        max_buffer: u64::from(2 * 2 * BASE + 2 * 2 * SESSION + EXTRA / 2),
        ..Limits::default()
    }))
    .await;
    let key = signing_key(65);
    let route = RouteId::of(key.verifying_key());
    let nobody = RouteId::of(signing_key(66).verifying_key());
    let listener = connect_small(&relay, &key).await;
    let phone = connect_with(relay.quic, relay.pin, client_transport())
        .await
        .unwrap();
    for _ in 0..10 {
        assert_eq!(quic_dial(&phone, nobody).await.0, Status::Offline);
    }
    let ((dialed, mut send, _recv), _unread) =
        tokio::join!(quic_dial(&phone, route), quic_accept(&listener.0));
    assert_eq!(dialed, Status::Ok);
    let written = fill(&mut send).await;
    // Its receive and send windows in the relay, and what the computer took.
    let most = 2 * (BASE + SESSION) as usize + 128 * 1024;
    assert!(written <= most, "{written} of {most}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_the_relay_itself_slows_is_not_ended() {
    // Slower than a stuck session may be, with no room to stretch.
    let relay = start_both(&options(Limits {
        max_buffer: u64::from(2 * 2 * BASE + 2 * 2 * SESSION + EXTRA / 2),
        max_frame: 4 * 1024,
        session_bandwidth: 16 * 1024,
        ..Limits::default()
    }))
    .await;
    let key = signing_key(64);
    let route = RouteId::of(key.verifying_key());
    let (listener, ..) = &quic_listen(&relay, &key).await;
    let phone = connect_with(relay.quic, relay.pin, client_transport())
        .await
        .unwrap();
    let ((dialed, _send, mut recv), (mut to_phone, _from)) =
        tokio::join!(quic_dial(&phone, route), quic_accept(listener));
    assert_eq!(dialed, Status::Ok);
    let writer = tokio::spawn(async move {
        let chunk = vec![1; 16 * 1024];
        while to_phone.write_all(&chunk).await.is_ok() {}
    });
    let mut buffer = vec![0; 16 * 1024];
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(6) {
        recv.read(&mut buffer).await.unwrap().expect("ended");
    }
    writer.abort();
}
