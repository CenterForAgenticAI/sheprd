//! A machine's live screen on Linux, straight from the QEMU that runs it, and
//! the person's mouse and keyboard on their way back.
//!
//! QEMU's socket knows nothing of leases, so input passes the same
//! [`Gate`] as on a Mac: it reaches the guest only while the broker says that
//! this app holds the person's lease.

use super::{
    HumanLeases,
    gate::{Answer, Gate, checker},
    status_line,
};
use sheprd_machine_broker_client::protocol::LeaseId;
use sheprd_machine_host::{
    Name,
    backend::kvm::process::display_socket,
    metadata::{self, BootMetadata},
    store,
};
use sheprd_machine_screen::rfb::{Frame, Input, Session, keys};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

/// How long after a connection ended, or failed, the next one is made.
const RETRY: Duration = Duration::from_secs(1);

/// Where a machine's screen is, if it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Socket(PathBuf),
    /// A sandbox, which only runs commands.
    Nowhere,
}

/// The connection, which outlives no [`GuestScreen`].
#[derive(Default)]
struct Line {
    session: Option<Session>,
    /// Only modifiers sent to this RFB session, never pending presses.
    modifiers: [bool; 4],
    asked: Option<Instant>,
    /// The screen is gone, so a connection still being made is dropped.
    closed: bool,
}

enum Event {
    Input(Input),
    Keyboard([bool; 4], Option<Input>),
    /// May pass without a lease, so only clear bits.
    ReleaseModifiers([bool; 4]),
}

impl Event {
    fn deliver(self, held: &mut [bool; 4], mut send: impl FnMut(Input)) {
        let (now, key) = match self {
            Self::Input(input) => return send(input),
            Self::Keyboard(now, key) => (now, key),
            Self::ReleaseModifiers(now) => (std::array::from_fn(|i| held[i] && now[i]), None),
        };
        for input in keys::modifiers(*held, now) {
            send(input);
        }
        *held = now;
        if let Some(key) = key {
            send(key);
        }
    }
}

struct Link {
    machine: String,
    leases: HumanLeases,
    line: Mutex<Line>,
    latest: Mutex<Option<Frame>>,
    size: Mutex<Option<(u32, u32)>>,
    gate: Mutex<Gate<Event>>,
    asks: Mutex<Option<Sender<LeaseId>>>,
    headless: AtomicBool,
}

impl Link {
    fn send(&self, event: Event) {
        let mut line = lock(&self.line);
        let Line {
            session, modifiers, ..
        } = &mut *line;
        if let Some(session) = session {
            event.deliver(modifiers, |input| session.send_input(input));
        }
    }

    fn ask(&self) {
        let lease = lock(&self.gate).ask();
        let Some(lease) = lease else {
            return;
        };
        let asked = lock(&self.asks)
            .as_ref()
            .is_some_and(|asks| asks.send(lease.clone()).is_ok());
        if !asked {
            self.answered(&lease, Answer::Unknown);
        }
    }

    fn answered(&self, lease: &LeaseId, answer: Answer) {
        if answer == Answer::Lost {
            self.leases.forget(&self.machine, lease);
        }
        {
            // Held while sending, so later input cannot overtake this.
            let mut gate = lock(&self.gate);
            for input in gate.answer(&answer) {
                self.send(input);
            }
        }
        self.ask();
    }
}

/// A machine's screen. Dropping it ends the connection.
pub struct GuestScreen {
    link: Arc<Link>,
    /// Told of each new picture, and of a connection that ended.
    changed: Arc<dyn Fn() + Send + Sync>,
    opened: Instant,
    /// When the person tried to use a machine they do not drive.
    hint: Mutex<Option<Instant>>,
}

impl GuestScreen {
    /// Starts showing `machine`. Input reaches it only while `leases` holds
    /// the person's lease on it, and the broker at `broker` honours it.
    /// `changed` is called from other threads.
    pub fn open(
        machine: &str,
        leases: HumanLeases,
        broker: PathBuf,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let link = Arc::new(Link {
            machine: machine.to_owned(),
            leases,
            line: Mutex::default(),
            latest: Mutex::default(),
            size: Mutex::default(),
            gate: Mutex::default(),
            asks: Mutex::default(),
            headless: AtomicBool::new(false),
        });
        let asker = Arc::downgrade(&link);
        let asks = checker(broker, machine.to_owned(), move |lease, answer| {
            if let Some(link) = asker.upgrade() {
                link.answered(&lease, answer);
            }
        });
        *lock(&link.asks) = asks;
        let this = Self {
            link,
            changed: Arc::new(changed),
            opened: Instant::now(),
            hint: Mutex::default(),
        };
        this.keep_up();
        this
    }

    /// Connects again once a connection is over. Call it a few times a second.
    pub fn keep_up(&self) {
        if self.is_headless() {
            return;
        }
        {
            let mut line = lock(&self.link.line);
            let live = line.session.as_ref().is_some_and(|on| !on.has_ended());
            if live || line.asked.is_some_and(|asked| asked.elapsed() < RETRY) {
                return;
            }
            line.session = None;
            line.asked = Some(Instant::now());
        }
        let (link, changed) = (Arc::clone(&self.link), Arc::clone(&self.changed));
        // Finding the socket reads files, which must not hold up the window.
        let spawned = thread::Builder::new()
            .name("vm-screen".into())
            .spawn(move || connect(&link, changed));
        if let Err(error) = spawned {
            tracing::warn!(%error, "Cannot show the machine's screen");
        }
    }

    pub fn machine(&self) -> &str {
        &self.link.machine
    }

    pub fn driving(&self) -> bool {
        self.link.leases.get(&self.link.machine).is_some()
    }

    /// Whether the machine has no screen at all.
    pub fn is_headless(&self) -> bool {
        self.link.headless.load(Ordering::Acquire)
    }

    /// The newest picture, once.
    pub fn take_frame(&self) -> Option<Frame> {
        lock(&self.link.latest).take()
    }

    /// The guest's screen in pixels, once known.
    pub fn guest_size(&self) -> Option<(u32, u32)> {
        *lock(&self.link.size)
    }

    /// Says that a window just drew the picture, so that more follow.
    pub fn mark_drawn(&self) {
        if let Some(session) = &lock(&self.link.line).session {
            session.mark_drawn();
        }
    }

    /// Sends what presses, moves, or types, if the person drives.
    pub fn press(&self, input: Input) {
        if let Some(lease) = self.link.leases.get(&self.link.machine) {
            self.push(Some(lease), Event::Input(input));
        }
    }

    /// Sends what only ends something held down, whoever drives.
    pub fn let_go(&self, input: Input) {
        self.push(None, Event::Input(input));
    }

    /// Check the key and its modifiers together. A withheld press must be
    /// retried if the modifier is still down when the next key arrives.
    pub fn keyboard(&self, now: [bool; 4], key: Option<Input>) {
        if let Some(lease) = self.link.leases.get(&self.link.machine) {
            self.push(Some(lease), Event::Keyboard(now, key));
        }
    }

    /// Release modifiers that are physically up, even after losing the lease.
    pub fn release_modifiers(&self, now: [bool; 4]) {
        self.push(None, Event::ReleaseModifiers(now));
    }

    /// The person tried to use it: says how, if they do not drive.
    pub fn touched(&self) {
        if !self.driving() {
            *lock(&self.hint) = Some(Instant::now());
        }
    }

    fn push(&self, lease: Option<LeaseId>, input: Event) {
        {
            let mut gate = lock(&self.link.gate);
            if let Some(input) = gate.push(lease, input) {
                self.link.send(input);
            }
        }
        self.link.ask();
    }

    /// What to say over the picture, if anything.
    pub fn status(&self) -> Option<&'static str> {
        if self.is_headless() {
            return Some("A sandbox has no screen. Agents run commands in it.");
        }
        let waited = self.guest_size().is_none().then(|| self.opened.elapsed());
        let hinted = lock(&self.hint).map(|hint| hint.elapsed());
        status_line(self.driving(), waited, hinted)
    }
}

impl Drop for GuestScreen {
    fn drop(&mut self) {
        // Ends the thread that asks the broker.
        lock(&self.link.asks).take();
        for input in lock(&self.link.gate).close() {
            self.link.send(input);
        }
        let mut line = lock(&self.link.line);
        line.closed = true;
        if let Some(session) = line.session.take() {
            session.close();
        }
    }
}

fn connect(link: &Arc<Link>, changed: Arc<dyn Fn() + Send + Sync>) {
    let socket = match place(&link.machine) {
        Ok(Place::Socket(socket)) => socket,
        Ok(Place::Nowhere) => {
            link.headless.store(true, Ordering::Release);
            changed();
            return;
        }
        Err(error) => {
            tracing::warn!(machine = link.machine, %error, "Cannot find the machine's screen");
            return;
        }
    };
    let (shown, over) = (Arc::downgrade(link), Arc::clone(&changed));
    let session = Session::start(
        socket,
        move |frame| {
            let Some(link) = shown.upgrade() else {
                return;
            };
            *lock(&link.size) = Some((frame.width.into(), frame.height.into()));
            *lock(&link.latest) = Some(frame);
            changed();
        },
        move || over(),
    );
    match session {
        Ok(session) => {
            // Asks for the first picture, before there is one to draw.
            session.mark_drawn();
            let mut line = lock(&link.line);
            if line.closed {
                session.close();
            } else {
                line.modifiers = [false; 4];
                line.session = Some(session);
            }
        }
        Err(error) => tracing::warn!(%error, "Cannot show the machine's screen"),
    }
}

/// Where the screen of `machine` is while it runs.
fn place(machine: &str) -> sheprd_machine_host::Result<Place> {
    let name = Name::try_from(machine.to_owned())?;
    let folder = store::folder(&name)?;
    if metadata::read_in(&folder)?.boot == BootMetadata::LinuxFirecracker {
        return Ok(Place::Nowhere);
    }
    Ok(Place::Socket(display_socket(&name, &folder)))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
