//! Record only an active non-human driver's desktop. This never acquires,
//! renews or shields a lease, and never holds a machine gate over capture.

use super::{ActiveLease, Backend, BrokerEngine, LeaseId, parse_name};
use crate::{
    Result,
    recordings::{
        FILE_NAME,
        writer::{Movie, Writer},
    },
};
use sha2::{Digest, Sha256};
use sheprd_machine_broker_client::protocol::OwnerKind;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 15);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Turn {
    lease: LeaseId,
    agent: String,
    generation: u64,
    epoch: u64,
    #[cfg(target_os = "macos")]
    offline: bool,
}

impl Turn {
    fn new(lease: &ActiveLease, epoch: u64) -> Self {
        Self {
            lease: lease.id.clone(),
            agent: lease.owner.display_name(),
            generation: lease.guest.generation,
            epoch,
            #[cfg(target_os = "macos")]
            offline: lease.network == super::NetworkPolicy::Offline,
        }
    }
}

type Inbox = Option<Receiver<Result<Option<Vec<u8>>>>>;
type Workers = HashMap<String, thread::JoinHandle<()>>;

struct Clip {
    turn: Turn,
    movie: Option<Movie>,
    last: Option<[u8; 32]>,
    inbox: Inbox,
    problem: Option<String>,
}

impl Clip {
    fn new(turn: Turn) -> Self {
        Self {
            turn,
            movie: None,
            last: None,
            inbox: None,
            problem: None,
        }
    }
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct Source {
    session: Option<sheprd_machine_screen::rfb::Session>,
    latest: Arc<std::sync::Mutex<Option<sheprd_machine_screen::rfb::Frame>>>,
}

#[cfg(target_os = "linux")]
impl Drop for Source {
    fn drop(&mut self) {
        if let Some(session) = &self.session {
            session.close();
        }
    }
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct Source {
    since: Option<String>,
    poll_after: Option<Instant>,
}

impl<B: Backend> BrokerEngine<B> {
    pub(super) fn recording_turn(&self, machine: &str) -> Option<Turn> {
        let state = self.lock_state();
        let lease = state.drivers.get(machine)?;
        (state.settings.record_agents
            && lease.owner.kind != OwnerKind::Human
            && lease.paused_for_human.is_none()
            && lease.expires_at > Instant::now())
        .then(|| Turn::new(lease, state.recording_epoch))
    }

    fn record_sample(
        &self,
        machine: &str,
        clip: &mut Clip,
        writer: &Writer,
        stop: &AtomicBool,
        capture: impl FnOnce(&Turn, &mut Inbox) -> Result<Option<Vec<u8>>>,
    ) -> Result<()> {
        let at = Instant::now();
        if self.recording_turn(machine).as_ref() != Some(&clip.turn) {
            return Ok(());
        }
        // Start a new segment even on a static desktop. Request a fresh
        // keyframe so the next movie never starts with a delta or a gap.
        if clip.movie.as_ref().is_some_and(|movie| movie.elapsed(at)) {
            writer.finish(&mut clip.movie, at)?;
            clip.inbox = None;
            clip.last = None;
        }
        let Some(jpeg) = capture(&clip.turn, &mut clip.inbox)? else {
            return Ok(());
        };
        // A takeover and hand-back can restore the very same lease id.
        if stop.load(Ordering::Acquire) || self.recording_turn(machine).as_ref() != Some(&clip.turn)
        {
            return Ok(());
        }
        clip.problem = None;
        let digest = Sha256::digest(&jpeg).into();
        if clip.last == Some(digest) {
            return Ok(());
        }
        writer.save(&mut clip.movie, machine, &clip.turn.agent, at, &jpeg)?;
        clip.last = Some(digest);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn capture(&self, machine: &str, turn: &Turn, source: &mut Source) -> Result<Option<Vec<u8>>> {
        if source.poll_after.is_some_and(|t| t > Instant::now()) {
            return Ok(None);
        }
        let name = parse_name(machine)?;
        let jpeg = crate::mcp::recording_frame(&mut source.since, |request| {
            if self.recording_turn(machine).as_ref() != Some(turn) {
                return Err(crate::Error::LeaseExpired);
            }
            if turn.offline {
                self.backend.with_offline_socket(&name, &|socket| {
                    self.exchange_offline(
                        &turn.lease,
                        turn.generation,
                        super::Clock::Real,
                        &name,
                        socket,
                        request,
                    )
                })
            } else {
                self.backend.agent_request(&name, request)
            }
        })?;
        source.poll_after = (jpeg.is_empty() || source.since.is_none())
            .then(|| Instant::now() + Duration::from_millis(250));
        Ok((!jpeg.is_empty()).then_some(jpeg))
    }

    // Keep a separate read-only RFB connection for exactly one agent turn.
    // QEMU sends incremental updates. Never queue a backlog of full frames.
    #[cfg(target_os = "linux")]
    fn capture(&self, machine: &str, _: &Turn, source: &mut Source) -> Result<Option<Vec<u8>>> {
        use image::{RgbImage, codecs::jpeg::JpegEncoder};
        use sheprd_machine_host::{backend::kvm::process::display_socket, store};
        use sheprd_machine_screen::rfb::Session;
        if source.session.as_ref().is_some_and(Session::has_ended) {
            *source = Source::default();
            return Err(crate::Error::MachineNotRunning(machine.into()));
        }
        let session = match &source.session {
            Some(session) => session,
            None => {
                let name = parse_name(machine)?;
                let socket = display_socket(&name, &store::folder(&name)?);
                if !socket.exists() {
                    return Ok(None);
                }
                let latest = Arc::clone(&source.latest);
                source.session.insert(Session::start(
                    socket,
                    move |frame| {
                        if let Ok(mut slot) = latest.lock() {
                            *slot = Some(frame);
                        }
                    },
                    || {},
                )?)
            }
        };
        session.mark_drawn();
        let Some(frame) = source.latest.lock().ok().and_then(|mut slot| slot.take()) else {
            return Ok(None);
        };
        let (width, height) = (u32::from(frame.width), u32::from(frame.height));
        let scale = (1920. / f64::from(width))
            .min(1080. / f64::from(height))
            .min(1.);
        let w = ((f64::from(width) * scale).round() as u32).max(1);
        let h = ((f64::from(height) * scale).round() as u32).max(1);
        let pixels = RgbImage::from_fn(w, h, |x, y| {
            let offset = ((y * height / h * width + x * width / w) * 4) as usize;
            let pixel = &frame.bgra[offset..];
            image::Rgb([pixel[2], pixel[1], pixel[0]])
        });
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 75)
            .encode_image(&pixels)
            .map_err(std::io::Error::other)?;
        Ok(Some(jpeg))
    }
}

pub(crate) fn start<B: Backend + 'static>(
    engine: &Arc<BrokerEngine<B>>,
    stop: Arc<AtomicBool>,
) -> Option<thread::JoinHandle<()>> {
    let path = engine
        .lock_state()
        .settings_path
        .as_ref()?
        .with_file_name(FILE_NAME);
    let weak = Arc::downgrade(engine);
    let result = thread::Builder::new()
        .name("vm-recordings".into())
        .spawn(move || {
            let mut clips = HashMap::<String, Clip>::new();
            let mut workers = Workers::new();
            let mut writer = None;
            let mut check_existing = true;
            while !stop.load(Ordering::Acquire) {
                let started = Instant::now();
                let Some(engine) = weak.upgrade() else { break };
                let (names, limit) = {
                    let state = engine.lock_state();
                    let names = if state.settings.record_agents {
                        state.drivers.keys().cloned().collect::<Vec<_>>()
                    } else {
                        Vec::new()
                    };
                    (names, u64::from(state.settings.recording_limit_mib()) << 20)
                };
                if writer.is_none() && (!names.is_empty() || (check_existing && path.exists())) {
                    match Writer::new(&path, limit) {
                        Ok(w) => writer = Some(w),
                        Err(error) => {
                            tracing::warn!(%error,"Cannot open VM recordings");
                            engine.lock_state().recording_problem = Some(
                                "Cannot open recordings. Check disk space and permissions.".into(),
                            );
                            thread::sleep(Duration::from_secs(1));
                            continue;
                        }
                    }
                }
                check_existing = false;
                if let Some(db) = &mut writer {
                    let problem = match db.set_limit(limit).and_then(|()| {
                        engine.sample_all(names, &mut clips, &mut workers, db, &stop)
                    }) {
                        Ok(problem) => problem,
                        Err(error) => {
                            tracing::warn!(%error,"Cannot save VM recording");
                            Some(
                                "Could not save recordings. Check disk space and permissions."
                                    .into(),
                            )
                        }
                    };
                    engine.lock_state().recording_problem = problem;
                }
                drop(engine);
                let interval = if clips.is_empty() {
                    Duration::from_millis(250)
                } else {
                    INTERVAL
                };
                thread::sleep(interval.saturating_sub(started.elapsed()));
            }
            if let Some(db) = writer {
                for clip in clips.values_mut() {
                    if let Err(error) = db.finish(&mut clip.movie, Instant::now()) {
                        tracing::warn!(%error,"Cannot finish VM recording");
                    }
                }
            }
        });
    match result {
        Ok(handle) => Some(handle),
        Err(error) => {
            tracing::warn!(%error,"Cannot start machine recordings");
            engine.lock_state().recording_problem =
                Some("Could not start the recorder. Restart the broker to retry.".into());
            None
        }
    }
}

impl<B: Backend + 'static> BrokerEngine<B> {
    // One producer per machine. A blocked guest request must never delay a
    // different machine's capture, takeover, or final MP4 index write. Keep
    // the handle until it exits, even when the lease is immediately restored.
    fn next_frame(
        self: &Arc<Self>,
        machine: &str,
        turn: &Turn,
        inbox: &mut Inbox,
        workers: &mut Workers,
    ) -> Result<Option<Vec<u8>>> {
        if let Some(rx) = inbox {
            match rx.try_recv() {
                Ok(reply) => return reply,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => *inbox = None,
            }
        }
        if workers.contains_key(machine) {
            return Ok(None);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let name = machine.to_owned();
        let turn = turn.clone();
        let weak = Arc::downgrade(self);
        let handle = thread::Builder::new()
            .name("vm-video-capture".into())
            .spawn(move || {
                let mut source = Source::default();
                while let Some(engine) = weak.upgrade() {
                    if engine.recording_turn(&name).as_ref() != Some(&turn) {
                        break;
                    }
                    let started = Instant::now();
                    let mut reply = engine.capture(&name, &turn, &mut source);
                    let delay = if reply.is_err() {
                        // Offline or headless machines have no desktop to record.
                        if engine.backend.list_machines().is_ok_and(|machines| {
                            !machines.iter().any(|m| {
                                m.name == name
                                    && !m.sandbox
                                    && m.state == super::MachineState::Running
                            })
                        }) {
                            reply = Ok(None);
                        }
                        source = Source::default();
                        Duration::from_secs(1)
                    } else {
                        INTERVAL
                    };
                    drop(engine);
                    if tx.send(reply).is_err() {
                        break;
                    }
                    thread::sleep(delay.saturating_sub(started.elapsed()));
                }
            })?;
        workers.insert(machine.to_owned(), handle);
        *inbox = Some(rx);
        Ok(None)
    }

    fn sample_all(
        self: &Arc<Self>,
        names: Vec<String>,
        clips: &mut HashMap<String, Clip>,
        workers: &mut Workers,
        writer: &Writer,
        stop: &AtomicBool,
    ) -> Result<Option<String>> {
        workers.retain(|_, worker| !worker.is_finished());
        let ended: Vec<_> = clips
            .iter()
            .filter(|(name, clip)| self.recording_turn(name).as_ref() != Some(&clip.turn))
            .map(|(name, _)| name.clone())
            .collect();
        for name in ended {
            if let Some(mut clip) = clips.remove(&name) {
                writer.finish(&mut clip.movie, Instant::now())?;
            }
        }
        for machine in names {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let Some(turn) = self.recording_turn(&machine) else {
                continue;
            };
            let clip = clips
                .entry(machine.clone())
                .or_insert_with(|| Clip::new(turn));
            if let Err(error) = self.record_sample(&machine, clip, writer, stop, |turn, inbox| {
                self.next_frame(&machine, turn, inbox, workers)
            }) {
                // Each request failure backs off in its own worker. A failed
                // write requires a fresh keyframe when storage recovers.
                clip.problem = Some(
                    if matches!(error, crate::Error::History(_) | crate::Error::Io(_)) {
                        clip.inbox = None;
                        clip.last = None;
                        "Could not save recordings. Check disk space and permissions.".into()
                    } else {
                        format!("Could not record the screen of {machine}. Retrying…")
                    },
                );
            }
        }
        Ok(clips.values().find_map(|clip| clip.problem.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::tests::FakeBackend, recordings};
    use sheprd_machine_broker_client::protocol::{
        ClaimTarget, LeasePolicy, MachineState, Owner, Request, SettingsChange,
    };

    #[test]
    fn recording_a_busy_machine_does_not_wait_for_a_slow_guest() -> Result<()> {
        let dir = crate::test_dir::private_dir();
        let writer = Writer::new(&dir.path().join(FILE_NAME), 256 << 20)?;
        let engine = Arc::new(BrokerEngine::new(
            FakeBackend::default()
                .with_machine("slow", MachineState::Running)
                .with_machine("fast", MachineState::Running),
        ));
        engine.handle(Request::UpdateSettings {
            owner: Owner::new("person", "Person", OwnerKind::Human)?,
            change: SettingsChange::RecordAgents { enabled: true },
        })?;
        let mut clips = HashMap::new();
        let mut producers = Vec::new();
        for machine in ["slow", "fast"] {
            engine.handle(Request::Claim {
                owner: Owner::new(machine, "Agent", OwnerKind::Agent)?,
                target: ClaimTarget::Machine {
                    name: machine.into(),
                },
                policy: LeasePolicy::default(),
            })?;
            let mut clip = Clip::new(
                engine
                    .recording_turn(machine)
                    .ok_or(crate::Error::LeaseExpired)?,
            );
            let (tx, rx) = mpsc::sync_channel(1);
            clip.inbox = Some(rx);
            clips.insert(machine.to_owned(), clip);
            producers.push(tx);
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&image::RgbImage::new(4, 3))
            .map_err(std::io::Error::other)?;
        producers[1]
            .send(Ok(Some(jpeg)))
            .map_err(std::io::Error::other)?;
        let mut workers = Workers::new();
        engine.sample_all(
            vec!["slow".into(), "fast".into()],
            &mut clips,
            &mut workers,
            &writer,
            &AtomicBool::new(false),
        )?;
        assert!(clips["slow"].movie.is_none());
        assert!(clips["fast"].movie.is_some());
        assert!(workers.is_empty());
        Ok(())
    }

    #[test]
    fn recording_skips_duplicates_and_drops_the_frame_in_flight_at_takeover() -> Result<()> {
        let dir = crate::test_dir::private_dir();
        let path = dir.path().join(FILE_NAME);
        let writer = Writer::new(&path, 256 << 20)?;
        let engine =
            BrokerEngine::new(FakeBackend::default().with_machine("dev", MachineState::Running));
        let owner = Owner::new("person", "Person", OwnerKind::Human)?;
        engine.handle(Request::UpdateSettings {
            owner: owner.clone(),
            change: SettingsChange::RecordAgents { enabled: true },
        })?;
        engine.handle(Request::Claim {
            owner: Owner::new("agent", "Codex", OwnerKind::Agent)?,
            target: ClaimTarget::Machine { name: "dev".into() },
            policy: LeasePolicy::default(),
        })?;
        let turn = engine
            .recording_turn("dev")
            .ok_or(crate::Error::LeaseExpired)?;
        let mut clip = Clip::new(turn);
        let stop = AtomicBool::new(false);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&image::RgbImage::new(4, 3))
            .map_err(std::io::Error::other)?;
        for _ in 0..2 {
            engine.record_sample("dev", &mut clip, &writer, &stop, |_, _| {
                Ok(Some(jpeg.clone()))
            })?;
        }
        engine.record_sample("dev", &mut clip, &writer, &stop, |_, _| {
            engine.handle(Request::TakeOver {
                machine: "dev".into(),
                owner,
                ttl_seconds: None,
                keep_machine: false,
                keep_driver: true,
            })?;
            // This reply must be discarded even before parsing.
            Ok(Some(vec![0]))
        })?;
        assert!(recordings::list(&path)?.is_empty());
        let mut clips = HashMap::from([("dev".into(), clip)]);
        Arc::new(engine).sample_all(
            vec!["dev".into()],
            &mut clips,
            &mut Workers::new(),
            &writer,
            &stop,
        )?;
        assert!(clips.is_empty());
        let sessions = recordings::list(&path)?;
        assert_eq!(sessions.len(), 1);
        assert_eq!((&sessions[0].agent[..], sessions[0].frames), ("Codex", 1));
        let index = recordings::positions(&path, &sessions[0].id)?;
        assert_eq!(recordings::frame(&path, &sessions[0].id, index[0])?, jpeg);
        Ok(())
    }
}
