//! The socket a demo core listens on, and each client's connection: the
//! plain hello line, then framed JSON-RPC on channel 0 and streams on the
//! channels its calls open. One writer thread per connection keeps frames
//! in the order they were queued, so a stream's answer always comes before
//! its first bytes.

use crate::world::{self, Caller, Outbox, World};
use serde_json::{Value, json};
use sheprd_core_client::{
    Method,
    frame::{Decoder, Frame, Kind},
    hello::GENERATION,
};
use std::{
    io::{Read, Write},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, sync_channel},
    },
    time::Duration,
};

/// The herdr-core version a demo core says it is: the oldest the client
/// takes, so the client never expects a method this one lacks.
const VERSION: &str = sheprd_core_client::hello::MIN_VERSION;
/// Frames queued for one connection before new ones are dropped.
const OUTBOX: usize = 4096;
/// The longest hello line read.
const MAX_HELLO: usize = 64 << 10;
/// How often the clock moves every program along.
pub(crate) const TICK: Duration = Duration::from_millis(500);
/// Ticks between heartbeats on the event streams.
const HEARTBEAT_TICKS: u32 = 10;

pub(crate) type Shared = Arc<Mutex<World>>;

pub(crate) fn lock(world: &Shared) -> MutexGuard<'_, World> {
    world.lock().unwrap_or_else(PoisonError::into_inner)
}

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

/// Runs the clock until `alive` turns false.
pub(crate) fn clock(world: &Shared, alive: &std::sync::atomic::AtomicBool) {
    let mut ticks = 0u32;
    while alive.load(Ordering::Acquire) {
        std::thread::sleep(TICK);
        let mut world = lock(world);
        world.tick();
        ticks = ticks.wrapping_add(1);
        if ticks.is_multiple_of(HEARTBEAT_TICKS) {
            world.heartbeat();
        }
    }
}

/// Serves one client until it hangs up.
pub(crate) fn serve<S>(world: &Shared, mut stream: S, writer: impl Write + Send + 'static)
where
    S: Read,
{
    let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    if let Err(error) = run(world, conn, &mut stream, writer) {
        tracing::debug!(%error, conn, "Demo core connection ended");
    }
    lock(world).hung_up(conn);
}

fn run<S: Read>(
    world: &Shared,
    conn: u64,
    stream: &mut S,
    mut writer: impl Write + Send + 'static,
) -> Result<(), crate::Error> {
    let (hello, rest) = read_hello(stream)?;
    let (id, name) = {
        let world = lock(world);
        (world.id.clone(), world.host.clone())
    };
    let methods: Vec<&str> = Method::ALL.iter().map(|method| method.as_str()).collect();
    let reply = json!({"jsonrpc": "2.0", "id": hello["id"], "result": {
        "core": {"id": id, "name": name},
        "features": [],
        "framed": true,
        "generation": GENERATION,
        "methods": methods,
        "version": VERSION,
    }});
    let mut line = serde_json::to_vec(&reply)?;
    line.push(b'\n');
    writer.write_all(&line)?;
    writer.flush()?;

    let (out, queue) = sync_channel::<Vec<u8>>(OUTBOX);
    std::thread::Builder::new()
        .name("demo-core-writer".into())
        .spawn(move || write_all(&queue, writer))?;

    let mut decoder = Decoder::default();
    decoder.push(&rest);
    let mut next_channel = 1u32;
    let mut buffer = vec![0; 64 << 10];
    loop {
        while let Some(frame) = decoder.next_frame()? {
            dispatch(world, conn, &out, &mut next_channel, frame)?;
        }
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        decoder.push(&buffer[..read]);
    }
}

fn write_all(queue: &Receiver<Vec<u8>>, mut writer: impl Write) {
    while let Ok(frame) = queue.recv() {
        if writer.write_all(&frame).is_err() {
            return;
        }
        // Write what else is waiting before flushing once.
        while let Ok(frame) = queue.try_recv() {
            if writer.write_all(&frame).is_err() {
                return;
            }
        }
        if writer.flush().is_err() {
            return;
        }
    }
}

fn dispatch(
    world: &Shared,
    conn: u64,
    out: &Outbox,
    next_channel: &mut u32,
    frame: Frame,
) -> Result<(), crate::Error> {
    match (frame.channel, frame.kind) {
        (0, Kind::Data) => request(world, conn, out, next_channel, &frame.payload),
        (0, _) | (_, Kind::Focus | Kind::Facts) => Ok(()),
        (channel, Kind::Credit) => {
            if let [b0, b1, b2, b3] = frame.payload[..] {
                let bytes = u32::from_le_bytes([b0, b1, b2, b3]);
                lock(world).credit(conn, channel, bytes);
            }
            Ok(())
        }
        (channel, Kind::Data) => {
            lock(world).typed(conn, channel, &frame.payload);
            Ok(())
        }
        (channel, Kind::Resize) => {
            if let [c0, c1, r0, r1] = frame.payload[..] {
                let (cols, rows) = (u16::from_le_bytes([c0, c1]), u16::from_le_bytes([r0, r1]));
                lock(world).resized(conn, channel, cols, rows);
            }
            Ok(())
        }
        (channel, Kind::Close) => {
            lock(world).closed(conn, channel);
            Ok(())
        }
    }
}

fn request(
    world: &Shared,
    conn: u64,
    out: &Outbox,
    next_channel: &mut u32,
    payload: &[u8],
) -> Result<(), crate::Error> {
    let message: Value = serde_json::from_slice(payload)?;
    let Some(id) = message.get("id").cloned() else {
        return Ok(());
    };
    let method = message["method"].as_str().unwrap_or_default();
    let mut world = lock(world);
    let mut caller = Caller {
        conn,
        out,
        next_channel,
    };
    let answer = match world.call(&mut caller, method, &message["params"]) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(refusal) => json!({"jsonrpc": "2.0", "id": id, "error": refusal.to_value()}),
    };
    let opened = answer["result"]["channel"]
        .as_u64()
        .and_then(|channel| u32::try_from(channel).ok());
    world::send(out, 0, Kind::Data, &serde_json::to_vec(&answer)?);
    if let Some(channel) = opened {
        world.first_paint(conn, channel);
    }
    Ok(())
}

/// The hello line, and any bytes read past it.
fn read_hello(stream: &mut impl Read) -> Result<(Value, Vec<u8>), crate::Error> {
    let mut buffer = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        if let Some(end) = buffer.iter().position(|byte| *byte == b'\n') {
            let rest = buffer.split_off(end + 1);
            return Ok((serde_json::from_slice(&buffer)?, rest));
        }
        if buffer.len() > MAX_HELLO {
            return Err(crate::Error::Hello);
        }
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Err(crate::Error::Hello);
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}
