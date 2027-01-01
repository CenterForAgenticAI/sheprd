//! Moving a sleeping chat onto the Sheprd build installed since it started.
//!
//! An update replaces this program's file while the chats started from it run
//! on. Once such a chat sleeps, with its agent stopped and nothing under way
//! ([`crate::session`]'s `handover`), it writes what it holds to a private
//! file and becomes the new program in place: the same process, terminal and
//! endpoint. The new program shows the conversation with the agent still
//! asleep, and clients reconnect as after any lost connection.
//!
//! A new program that cannot read the file continues the agent's session, as
//! a restored chat does. Only released builds move, so rebuilding a working
//! copy never restarts the chats started from it.

use std::{
    ffi::OsString,
    fs::Metadata,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

use anyhow::Context as _;
use sheprd_chat_protocol::{ENDPOINT_ENV, EndpointId, MAX_FRAME_SIZE, thread::ThreadId};

use crate::{
    cli::{AgentChoice, Options},
    session::Handover,
};

/// Names the file a chat left for the program that takes it over.
pub(crate) const HANDOVER_ENV: &str = "SHEPRD_CHAT_HANDOVER";
/// How often the program's file is looked at.
const LOOK: Duration = Duration::from_secs(60);
/// How often once a new one waits for the chat to sleep.
const WAITING: Duration = Duration::from_secs(15);
/// How long a new file stays as it is before it counts as installed: an
/// update replaces other programs beside it too.
const SETTLED: Duration = Duration::from_secs(30);
/// How long the new program may take to say its version.
const ANSWER: Duration = Duration::from_secs(5);
/// How long a lock the chat held a moment ago may still seem taken: a child
/// being started holds a copy of every open file until it runs its program.
const LOCKS: Duration = Duration::from_secs(2);

/// What tells one installed file from another.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Stamp {
    file: (u64, u64),
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok().filter(Metadata::is_file)?;
        #[cfg(unix)]
        let file = {
            use std::os::unix::fs::MetadataExt as _;
            (meta.dev(), meta.ino())
        };
        #[cfg(not(unix))]
        let file = (0, 0);
        Some(Self {
            file,
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

/// The program this chat runs, and what is installed in its place.
#[derive(Debug)]
struct Program {
    path: PathBuf,
    started: Stamp,
    /// The file found in its place, and since when.
    found: Option<(Stamp, Instant)>,
    /// The found file that answered, or did not, as a program that runs.
    tried: Option<(Stamp, bool)>,
    next: Instant,
}

impl Program {
    /// This program, when it is a released build that can become another.
    fn running() -> Option<Self> {
        if !cfg!(unix) || option_env!("HERDR_RELEASE_VERSION").is_none() {
            return None;
        }
        Self::at(std::env::current_exe().ok()?, Instant::now())
    }

    fn at(path: PathBuf, now: Instant) -> Option<Self> {
        Some(Self {
            started: Stamp::of(&path)?,
            path,
            found: None,
            tried: None,
            next: now + LOOK,
        })
    }

    /// Whether another program that `runs` is installed in this one's place.
    fn replaced_with(&mut self, now: Instant, runs: impl FnOnce(&Path) -> bool) -> bool {
        if now < self.next {
            return matches!(self.tried, Some((_, true)));
        }
        self.next = now + LOOK;
        let Some(stamp) = Stamp::of(&self.path).filter(|stamp| *stamp != self.started) else {
            self.found = None;
            self.tried = None;
            return false;
        };
        self.next = now + WAITING;
        let since = match &self.found {
            Some((found, since)) if *found == stamp => *since,
            _ => {
                self.found = Some((stamp, now));
                self.tried = None;
                return false;
            }
        };
        if now.saturating_duration_since(since) < SETTLED {
            return false;
        }
        let ready = match &self.tried {
            Some((_, ready)) => *ready,
            None => {
                let ready = runs(&self.path);
                self.tried = Some((stamp, ready));
                ready
            }
        };
        if !ready {
            self.next = now + LOOK;
        }
        ready
    }
}

/// A chat that can move to an update, looking for one. Only this has a
/// deadline, and only a look moves it on: a chat that cannot move has none to
/// wait for, which would be due forever and keep its session thread spinning.
#[derive(Debug)]
pub(crate) struct Watch {
    program: Program,
    launch: Launch,
}

impl Watch {
    /// `None` for a build that does not move, or a chat without a `launch`.
    pub(crate) fn start(launch: Option<Launch>) -> Option<Self> {
        Self::of(Program::running(), launch)
    }

    fn of(program: Option<Program>, launch: Option<Launch>) -> Option<Self> {
        let (program, launch) = program.zip(launch)?;
        Some(Self { program, launch })
    }

    /// When to call [`Self::replaced`] next.
    pub(crate) fn deadline(&self) -> Instant {
        self.program.next
    }

    /// Whether another program that runs is installed in this one's place.
    pub(crate) fn replaced(&mut self, now: Instant) -> bool {
        self.program.replaced_with(now, answers)
    }

    /// Writes `handover` for the program installed.
    pub(crate) fn prepare(&self, handover: &Handover) -> anyhow::Result<Successor> {
        let dir = dir().context("no chat state directory")?;
        self.launch.prepare_in(&dir, &self.program.path, handover)
    }
}

/// Whether `path` runs and says it is this program: a file for another
/// machine, or one missing a library, must not take a chat over.
fn answers(path: &Path) -> bool {
    let Ok(mut child) = sheprd_client::new_command(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = Instant::now() + ANSWER;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut said = String::new();
                let read = child.stdout.take().is_some_and(|out| {
                    use std::io::Read as _;
                    out.take(256).read_to_string(&mut said).is_ok()
                });
                return status.success() && read && said.starts_with("sheprd-acp ");
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// How a chat is started again by the program that takes it over.
#[derive(Clone, Debug)]
pub(crate) struct Launch {
    cwd: PathBuf,
    endpoint: EndpointId,
    gateway: bool,
    thread: ThreadId,
}

impl Launch {
    /// `None` for a chat a command line cannot start again as it was: one
    /// with no view or endpoint, or given servers, arguments, or a name.
    pub(crate) fn of(
        options: &Options,
        adapter: bool,
        cwd: &Path,
        endpoint: Option<&EndpointId>,
        thread: Option<ThreadId>,
    ) -> Option<Self> {
        let plain = matches!(&options.agent, AgentChoice::Builtin { args, .. } if args.is_empty())
            && !adapter
            && !options.headless
            && options.mcp_servers.is_empty()
            && options.name.is_none()
            && options.pi_program.is_none()
            && options.find_file.is_none();
        plain.then_some(())?;
        Some(Self {
            cwd: cwd.to_owned(),
            endpoint: endpoint?.clone(),
            gateway: options.gateway,
            thread: thread?,
        })
    }

    /// Writes `handover` to `dir` for the program at `program`.
    fn prepare_in(
        &self,
        dir: &Path,
        program: &Path,
        handover: &Handover,
    ) -> anyhow::Result<Successor> {
        let file = dir.join(format!("{}.json", self.endpoint));
        let bytes = serde_json::to_vec(handover)?;
        anyhow::ensure!(bytes.len() <= MAX_FRAME_SIZE, "the conversation is too big");
        sheprd_chat_protocol::restore::write_private(dir, &file, &bytes)?;
        let mut args: Vec<OsString> = vec![
            "--resume".into(),
            handover.session().into(),
            "--thread".into(),
            self.thread.to_string().into(),
        ];
        if !self.gateway {
            args.push("--no-gateway".into());
        }
        args.push(handover.agent().name().into());
        Ok(Successor {
            args,
            cwd: self.cwd.clone(),
            endpoint: self.endpoint.clone(),
            file,
            program: program.to_owned(),
        })
    }
}

/// The program about to take this chat over.
#[derive(Debug)]
pub(crate) struct Successor {
    args: Vec<OsString>,
    cwd: PathBuf,
    endpoint: EndpointId,
    file: PathBuf,
    program: PathBuf,
}

impl Successor {
    fn command(&self, program: &Path) -> Command {
        let mut command = sheprd_client::new_command(program);
        command
            .args(&self.args)
            .current_dir(&self.cwd)
            .env(ENDPOINT_ENV, self.endpoint.as_str())
            .env(HANDOVER_ENV, &self.file)
            // The first launch claimed it; a second claim would be refused.
            .env_remove(sheprd_core_client::chat_recovery::GENERATION_ENV);
        command
    }

    /// Becomes the new program. Returns only when no program could start.
    pub(crate) fn become_it(self) -> anyhow::Error {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            let error = self.command(&self.program).exec();
            // The file was fine a moment ago. On Linux the program running
            // now can still be started, though its file is gone.
            #[cfg(target_os = "linux")]
            let _ = self.command(Path::new("/proc/self/exe")).exec();
            anyhow::Error::new(error).context("could not start the updated chat program")
        }
        #[cfg(not(unix))]
        anyhow::anyhow!(
            "a chat cannot be handed over to {} here",
            self.command(&self.program).get_program().display()
        )
    }
}

fn dir() -> Option<PathBuf> {
    Some(sheprd_chat_protocol::restore::restore_dir()?.with_file_name("handover"))
}

/// What the chat this process ran until now left for it, read once. `None`
/// for any other launch, and for a file this build cannot use: the agent's
/// session is then continued the usual way.
pub(crate) fn arriving(options: &Options) -> Option<Handover> {
    let file = PathBuf::from(std::env::var_os(HANDOVER_ENV)?);
    // The variable outlives the file in this process's environment.
    if file.parent() != dir().as_deref() || !file.exists() {
        return None;
    }
    let handover = take(&file);
    if let Err(error) = &handover {
        eprintln!("sheprd-acp: could not take the chat over as it was: {error:#}");
    }
    handover.ok().filter(|handover| {
        options.load.as_deref() == Some(handover.session())
            && matches!(&options.agent, AgentChoice::Builtin { agent, .. } if *agent == handover.agent())
    })
}

fn take(file: &Path) -> anyhow::Result<Handover> {
    use std::io::Read as _;
    let opened = std::fs::File::open(file);
    // It holds the conversation, so it goes whether or not it reads.
    let _ = std::fs::remove_file(file);
    let mut bytes = Vec::new();
    opened?
        .take(MAX_FRAME_SIZE as u64 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= MAX_FRAME_SIZE, "the conversation is too big");
    let handover: Handover = serde_json::from_slice(&bytes)?;
    handover.check()?;
    Ok(handover)
}

/// Runs `take`, which locks something this chat held before it was handed
/// over, until it succeeds or [`LOCKS`] passed.
pub(crate) fn patiently<T, E>(
    handed: bool,
    mut take: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let deadline = Instant::now() + LOCKS;
    loop {
        match take() {
            Err(_) if handed && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
