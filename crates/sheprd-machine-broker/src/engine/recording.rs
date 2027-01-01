//! Sample only an active non-human driver's desktop. This never acquires,
//! renews or shields a lease, and never holds a machine gate over capture.

use super::{ActiveLease, Backend, BrokerEngine, LeaseId, parse_name, random_hex};
use crate::{
    Result,
    recordings::{FILE_NAME, writer::Writer},
};
use sha2::{Digest, Sha256};
use sheprd_machine_broker_client::protocol::OwnerKind;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const INTERVAL: Duration = Duration::from_secs(1);

#[derive(PartialEq, Eq)]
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

struct Clip {
    turn: Turn,
    id: String,
    last: Option<[u8; 32]>,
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
        writer: &mut Writer,
        stop: &AtomicBool,
        capture: impl FnOnce(&Turn) -> Result<Option<Vec<u8>>>,
    ) -> Result<()> {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        if self.recording_turn(machine).as_ref() != Some(&clip.turn) {
            return Ok(());
        }
        let Some(jpeg) = capture(&clip.turn)? else {
            return Ok(());
        };
        // A takeover and hand-back can restore the very same lease id.
        if stop.load(Ordering::Acquire) || self.recording_turn(machine).as_ref() != Some(&clip.turn)
        {
            return Ok(());
        }
        let digest = Sha256::digest(&jpeg).into();
        if clip.last == Some(digest) {
            return Ok(());
        }
        writer.save(
            &clip.id,
            machine,
            &clip.turn.agent,
            at.as_millis() as u64,
            &jpeg,
        )?;
        clip.last = Some(digest);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn capture(&self, machine: &str, turn: &Turn) -> Result<Option<Vec<u8>>> {
        let name = parse_name(machine)?;
        crate::mcp::recording_frame(|request| {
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
        })
        .map(Some)
    }

    // A QEMU guest can have just one serial connection. Never contend with
    // commands for it. A fresh read-only RFB connection also isolates turns.
    #[cfg(target_os = "linux")]
    fn capture(&self, machine: &str, _: &Turn) -> Result<Option<Vec<u8>>> {
        use image::{RgbImage, codecs::jpeg::JpegEncoder};
        use sheprd_machine_host::{backend::kvm::process::display_socket, store};
        use sheprd_machine_screen::{StreamSpec, rfb::Session};
        let name = parse_name(machine)?;
        let socket = display_socket(&name, &store::folder(&name)?);
        if !socket.exists() {
            return Ok(None);
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let session = Session::start(
            socket,
            move |frame| {
                let _ = tx.try_send(frame);
            },
            || {},
        )?;
        session.mark_drawn();
        let result = rx.recv_timeout(INTERVAL);
        session.close();
        let frame = result.map_err(|_| crate::Error::MachineNotRunning(machine.into()))?;
        let (width, height) = (u32::from(frame.width), u32::from(frame.height));
        let spec = StreamSpec::new(1280, 75, 1);
        let (w, h) = spec.scaled_dimensions(width, height);
        let pixels = RgbImage::from_fn(w, h, |x, y| {
            let offset = ((y * height / h * width + x * width / w) * 4) as usize;
            let pixel = &frame.bgra[offset..];
            image::Rgb([pixel[2], pixel[1], pixel[0]])
        });
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, spec.quality)
            .encode_image(&pixels)
            .map_err(std::io::Error::other)?;
        Ok(Some(jpeg))
    }
}

pub(crate) fn start<B: Backend + 'static>(engine: &Arc<BrokerEngine<B>>, stop: Arc<AtomicBool>) {
    let Some(path) = engine
        .lock_state()
        .settings_path
        .as_ref()
        .map(|p| p.with_file_name(FILE_NAME))
    else {
        return;
    };
    let weak = Arc::downgrade(engine);
    let result = thread::Builder::new()
        .name("vm-recordings".into())
        .spawn(move || {
            let mut clips = HashMap::<String, Clip>::new();
            let mut writer = None;
            while !stop.load(Ordering::Acquire) {
                let started = Instant::now();
                let Some(engine) = weak.upgrade() else { break };
                let problem = engine.sample_all(&path, &mut clips, &mut writer, &stop);
                {
                    let mut state = engine.lock_state();
                    if state.settings.record_agents {
                        state.recording_problem = problem;
                    }
                }
                drop(engine);
                thread::sleep(INTERVAL.saturating_sub(started.elapsed()));
            }
        });
    if let Err(error) = result {
        tracing::warn!(%error, "Cannot start machine recordings");
        engine.lock_state().recording_problem =
            Some("Could not start the recorder. Restart the broker to retry.".into());
    }
}

impl<B: Backend> BrokerEngine<B> {
    fn sample_all(
        &self,
        path: &std::path::Path,
        clips: &mut HashMap<String, Clip>,
        writer: &mut Option<Writer>,
        stop: &AtomicBool,
    ) -> Option<String> {
        let names: Vec<String> = {
            let state = self.lock_state();
            if state.settings.record_agents {
                state.drivers.keys().cloned().collect()
            } else {
                Vec::new()
            }
        };
        clips.retain(|machine, _| names.contains(machine));
        let mut problem = None;
        for machine in names {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let Some(turn) = self.recording_turn(&machine) else {
                clips.remove(&machine);
                continue;
            };
            if clips.get(&machine).is_none_or(|clip| clip.turn != turn) {
                let Ok(id) = random_hex(16) else {
                    return Some("Could not start a recording.".into());
                };
                clips.insert(
                    machine.clone(),
                    Clip {
                        turn,
                        id,
                        last: None,
                    },
                );
            }
            let Some(clip) = clips.get_mut(&machine) else {
                continue;
            };
            let db = match writer {
                Some(db) => db,
                None => match Writer::new(path) {
                    Ok(db) => writer.insert(db),
                    Err(_) => {
                        return Some(
                            "Could not open recordings. Check disk space and permissions.".into(),
                        );
                    }
                },
            };
            if let Err(error) = self.record_sample(&machine, clip, db, stop, |turn| {
                self.capture(&machine, turn)
            }) {
                if matches!(error, crate::Error::History(_)) {
                    return Some(
                        "Could not save recordings. Check disk space and permissions.".into(),
                    );
                }
                if self.backend.list_machines().is_ok_and(|machines| {
                    machines.iter().any(|m| {
                        m.name == machine && !m.sandbox && m.state == super::MachineState::Running
                    })
                }) {
                    problem = Some(format!(
                        "Could not record the screen of {machine}. Retrying…"
                    ));
                }
            }
        }
        if clips.is_empty() {
            *writer = None;
        }
        problem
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
    fn recording_skips_duplicates_and_drops_the_frame_in_flight_at_takeover() -> Result<()> {
        let dir = crate::test_dir::private_dir();
        let path = dir.path().join(FILE_NAME);
        let mut writer = Writer::new(&path)?;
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
        let mut clip = Clip {
            turn,
            id: random_hex(16)?,
            last: None,
        };
        let stop = AtomicBool::new(false);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&image::RgbImage::new(4, 3))
            .map_err(std::io::Error::other)?;
        for _ in 0..2 {
            engine.record_sample("dev", &mut clip, &mut writer, &stop, |_| {
                Ok(Some(jpeg.clone()))
            })?;
        }
        engine.record_sample("dev", &mut clip, &mut writer, &stop, |_| {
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
        let sessions = recordings::list(&path)?;
        assert_eq!(sessions.len(), 1);
        assert_eq!((&sessions[0].agent[..], sessions[0].frames), ("Codex", 1));
        let index = recordings::positions(&path, &clip.id)?;
        assert_eq!(recordings::frame(&path, &clip.id, index[0].id)?, jpeg);
        Ok(())
    }
}
