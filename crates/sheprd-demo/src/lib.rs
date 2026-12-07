#![doc = include_str!("../README.md")]
// Clients reach a demo core over Unix sockets only, so on Windows nothing
// serves yet (`Error::Unsupported`) and the serving code goes unused there.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]

pub mod beads;
mod chat;
pub mod github;
pub mod journal;
pub mod repos;
mod scenario;
mod script;
mod server;
pub mod spec;
pub mod traces;
mod world;

// Every test drives a Unix socket.
#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

pub use journal::{Effect, Entry, Journal};
pub use scenario::{Preset, Resolved, Scene};
pub use spec::{
    AgentSpec, AgentState, ClockMode, HostSpec, LaunchOptions, ProjectSpec, ScenarioFile,
    ServerStats,
};

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Why a demo core could not start or serve.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Frame(#[from] sheprd_core_client::frame::Error),
    #[error(transparent)]
    Spaces(#[from] sheprd_session::spaces::Error),
    #[error("the client's hello was unreadable")]
    Hello,
    #[error("the demo scenario is inconsistent")]
    Scenario,
    #[error("could not read demo scenario file: {0}")]
    ScenarioFile(String),
    #[error("the demo core is not available on this platform yet")]
    Unsupported,
}

/// What a demo host is called, what it shows, and where its made-up
/// projects live.
#[derive(Clone, Debug)]
pub struct Host {
    /// Its display name, as the core's hello gives it.
    pub name: String,
    /// The projects, terminals, and agents it opens with.
    pub scene: Scene,
    /// The folder its projects are made in; they stay empty.
    pub projects: PathBuf,
    /// Where its chats listen, as `sheprd_chat_protocol::endpoint_dir`
    /// names the folder; `None` leaves its agents without chats.
    pub chats: Option<PathBuf>,
}

/// A demo core; dropping it stops its clock. Its listener and connections
/// end with the process, as the demo profile does.
pub struct Server {
    alive: Arc<AtomicBool>,
    journal: Journal,
    world: server::Shared,
}

impl Server {
    /// Builds `host`'s opening scene and starts its clock. Its effects go to
    /// `journal`. Clients reach it through [`Self::listen`] or
    /// [`Self::connect`].
    pub fn new(host: &Host, journal: Journal) -> Result<Self, Error> {
        Self::new_with_options(host, journal, &LaunchOptions::default())
    }

    /// Builds `host`'s opening scene with full [`LaunchOptions`] (seed,
    /// streaming rate, and auto vs. manual clock).
    pub fn new_with_options(
        host: &Host,
        journal: Journal,
        options: &LaunchOptions,
    ) -> Result<Self, Error> {
        spec::validate_safe_name(&host.name)?;
        for project in host.scene.projects() {
            spec::validate_safe_name(&project)?;
            repos::init_demo_repo(&host.projects.join(&project), &project)?;
        }
        let mut world = world::World::new(&host.name, journal.clone());
        scenario::populate(
            &mut world,
            &host.scene,
            &host.projects,
            host.chats.as_deref(),
            options.seed,
        )?;
        world.set_words_per_tick(options.words_per_tick());
        let world = Arc::new(Mutex::new(world));
        let alive = Arc::new(AtomicBool::new(true));
        if options.clock == ClockMode::Auto {
            let clock = (Arc::clone(&world), Arc::clone(&alive));
            std::thread::Builder::new()
                .name("demo-core-clock".into())
                .spawn(move || server::clock(&clock.0, &clock.1))?;
        }
        Ok(Self {
            alive,
            journal,
            world,
        })
    }

    /// Advances the simulation by `steps` ticks (used by `--clock manual` and
    /// `sheprd demo tick`). Returns the total tick count on this server.
    pub fn tick(&self, steps: u32) -> u64 {
        let mut world = server::lock(&self.world);
        for _ in 0..steps.max(1) {
            world.tick();
        }
        world.stats().ticks
    }

    /// Forces agents matching `target` (terminal address, agent app name, or
    /// `"all"`) into `state`, emitting status and title events. Returns how
    /// many agents matched.
    pub fn set_agent_state(&self, target: &str, state: AgentState) -> usize {
        server::lock(&self.world).set_agent_state(target, state)
    }

    /// Snapshot of this demo server's runtime metrics.
    pub fn stats(&self) -> ServerStats {
        server::lock(&self.world).stats()
    }

    /// [`Self::new`], then serving on the Unix socket `socket`.
    pub fn start(host: &Host, socket: &Path, journal: Journal) -> Result<Self, Error> {
        let server = Self::new(host, journal)?;
        server.listen(socket)?;
        Ok(server)
    }

    /// Serves on the Unix socket `socket`, replacing a stale socket file
    /// left there.
    pub fn listen(&self, socket: &Path) -> Result<(), Error> {
        listen(&self.world, socket)
    }

    /// A new client connection: one end of a socket pair whose other end
    /// this core serves, for a host no socket names.
    #[cfg(unix)]
    pub fn connect(&self) -> Result<std::os::unix::net::UnixStream, Error> {
        let (client, served) = std::os::unix::net::UnixStream::pair()?;
        let writer = served.try_clone()?;
        let world = Arc::clone(&self.world);
        std::thread::Builder::new()
            .name("demo-core-conn".into())
            .spawn(move || server::serve(&world, served, writer))?;
        Ok(client)
    }

    /// The record of what requests would have done.
    pub fn journal(&self) -> &Journal {
        &self.journal
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
    }
}

#[cfg(unix)]
fn listen(world: &server::Shared, socket: &Path) -> Result<(), Error> {
    use std::os::unix::net::UnixListener;
    if let Some(parent) = socket.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Only a socket the demo left before is replaced; a file of any other
    // kind is not this module's to remove.
    if std::fs::symlink_metadata(socket)
        .is_ok_and(|meta| std::os::unix::fs::FileTypeExt::is_socket(&meta.file_type()))
    {
        std::fs::remove_file(socket)?;
    }
    let listener = UnixListener::bind(socket)?;
    let world = Arc::clone(world);
    std::thread::Builder::new()
        .name("demo-core-listener".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let Ok(writer) = stream.try_clone() else {
                    continue;
                };
                let world = Arc::clone(&world);
                let spawned = std::thread::Builder::new()
                    .name("demo-core-conn".into())
                    .spawn(move || server::serve(&world, stream, writer));
                if let Err(error) = spawned {
                    tracing::warn!(%error, "Could not serve a demo core client");
                }
            }
        })?;
    Ok(())
}

#[cfg(not(unix))]
fn listen(_world: &server::Shared, _socket: &Path) -> Result<(), Error> {
    Err(Error::Unsupported)
}
