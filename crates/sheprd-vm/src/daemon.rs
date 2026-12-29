//! The service: the machines it has, the apps connected to it, and the
//! requests between them. All of it lives on the main thread, whose queue is
//! the machines' queue.

mod input;
mod installs;
mod leaving;
mod machine;
mod screen;
mod session;

use crate::{
    Result,
    protocol::{Devices, Event, PROTOCOL, Reply, Request, State},
    xpc::{self, Connection, Incoming, Listener, Message},
};
use machine::Machine;
use objc2_foundation::NSRunLoop;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    convert::Infallible,
    os::fd::AsFd as _,
    rc::Rc,
    time::{Duration, Instant},
};

/// How long a service without machines stays. Its next start then runs the
/// program an update put in its place.
const IDLE: Duration = Duration::from_secs(10);

/// What an app was sent of a machine's screen.
#[derive(Default)]
struct Watch {
    /// A frame is on its way, not yet answered.
    busy: bool,
    /// The screen changed meanwhile.
    stale: bool,
}

struct App {
    connection: Connection,
    /// Whether it said hello, so it hears events.
    listening: bool,
    watching: HashMap<String, Watch>,
}

thread_local! {
    static MACHINES: RefCell<BTreeMap<String, Rc<Machine>>> = RefCell::default();
    static APPS: RefCell<HashMap<u64, App>> = RefCell::default();
    static NEXT_APP: Cell<u64> = const { Cell::new(0) };
    /// Set once the service is told to end, so no machine starts.
    static LEAVING: Cell<bool> = const { Cell::new(false) };
    static REVISION: Cell<u64> = const { Cell::new(0) };
    /// When an app last asked for something. One that just said hello may be
    /// about to start a machine.
    static ASKED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Whether a look at being idle is on its way.
    static WATCHED: Cell<bool> = const { Cell::new(false) };
}

/// Serves `service` until it has been idle, or is told to end.
pub fn serve(service: &str) -> Result<Infallible> {
    leaving::install();
    let _listener = Listener::new(service, accept, || {
        tracing::error!("Not started by launchd");
        std::process::exit(1);
    })?;
    tracing::info!(service, "Serving");
    exit_when_idle();
    let run_loop = NSRunLoop::mainRunLoop();
    loop {
        run_loop.run();
    }
}

fn machines() -> Vec<Rc<Machine>> {
    MACHINES.with_borrow(|machines| machines.values().cloned().collect())
}

fn find(name: &str) -> Option<Rc<Machine>> {
    MACHINES.with_borrow(|machines| machines.get(name).cloned())
}

/// The number of a change that happens now.
fn next_revision() -> u64 {
    let revision = REVISION.get() + 1;
    REVISION.set(revision);
    revision
}

fn exit_when_idle() {
    if !WATCHED.replace(true) {
        look_again(IDLE);
    }
}

fn look_again(after: Duration) {
    xpc::after(after, || {
        // The last one to end looks again.
        if !ended() || LEAVING.get() {
            return WATCHED.set(false);
        }
        match idle_for(ASKED.get().map(|asked| asked.elapsed())) {
            Some(rest) => look_again(rest),
            None => {
                tracing::info!("No machines left; exiting");
                std::process::exit(0);
            }
        }
    });
}

/// How much longer a service without machines waits, last asked for
/// something `asked` ago.
fn idle_for(asked: Option<Duration>) -> Option<Duration> {
    let rest = IDLE.checked_sub(asked?)?;
    (!rest.is_zero()).then_some(rest)
}

fn accept(connection: Connection) -> impl Fn(Incoming) + 'static {
    let id = NEXT_APP.get();
    NEXT_APP.set(id + 1);
    APPS.with_borrow_mut(|apps| {
        apps.insert(
            id,
            App {
                connection,
                listening: false,
                watching: HashMap::new(),
            },
        )
    });
    move |incoming| match incoming {
        Incoming::Message(message) => match message.body() {
            Ok(request) => answer(id, request, message),
            Err(error) => {
                tracing::warn!(%error, "Unreadable request");
                refuse(
                    &message,
                    "The virtual machine service is too old for this request",
                );
            }
        },
        Incoming::Lost { .. } => forget(id),
    }
}

/// Ordinary machines outlive their clients. Offline boots belong to one
/// broker connection, including any directory exported for that boot.
fn forget(id: u64) {
    let app = APPS.with_borrow_mut(|apps| apps.remove(&id));
    for machine in machines() {
        if machine.offline_owner == Some(id) {
            stop_orphan(Rc::downgrade(&machine));
        }
    }
    for name in app.into_iter().flat_map(|app| app.watching.into_keys()) {
        rest(&name);
    }
    installs::forget(id);
}

/// A disconnect can arrive during start or stop. Follow only this boot,
/// even if the name is reused before the retry.
fn stop_orphan(weak: std::rc::Weak<Machine>) {
    let Some(machine) = weak.upgrade() else {
        return;
    };
    if !machine.state().is_live() {
        return;
    }
    if is_running(&machine) {
        machine.stop(|result| {
            if let Err(reason) = result {
                tracing::warn!(%reason, "Retrying offline shutdown after broker disconnect");
            }
        });
    }
    xpc::after(Duration::from_secs(1), move || stop_orphan(weak));
}

/// Closes the screen of machine `name` if no app watches it.
fn rest(name: &str) {
    let watched = APPS.with_borrow(|apps| apps.values().any(|app| app.watching.contains_key(name)));
    if !watched && let Some(machine) = find(name) {
        machine.close_screen();
    }
}

fn refuse(message: &Message, reason: &str) {
    reply(
        message,
        &Reply::Refused {
            message: reason.to_owned(),
        },
    );
}

fn reply(message: &Message, reply: &Reply) {
    if let Some(reply) = message.reply(reply) {
        reply.send_reply();
    }
}

/// Answers `message` with how what it asked for went.
fn settle(message: &Message, result: Result<(), String>) {
    match result {
        Ok(()) => reply(message, &Reply::Done),
        Err(reason) => refuse(message, &reason),
    }
}

/// XPC identifies a connection independently of the machine name. A
/// different client may stop a stranded VM, but cannot drive or observe it.
fn permitted(owner: Option<u64>, client: u64, request: &Request) -> bool {
    match request {
        Request::ConnectOffline { .. } => owner == Some(client),
        Request::Connect { .. } => owner.is_none(),
        Request::Stop { .. } => true,
        _ => owner.is_none_or(|id| id == client),
    }
}

fn answer(id: u64, request: Request, message: Message) {
    ASKED.set(Some(Instant::now()));
    let name = match request {
        Request::Hello => {
            APPS.with_borrow_mut(|apps| {
                if let Some(app) = apps.get_mut(&id) {
                    app.listening = true;
                }
            });
            let machines = machines()
                .iter()
                .map(|machine| machine.describe())
                .collect();
            return reply(
                &message,
                &Reply::Hello {
                    protocol: PROTOCOL,
                    machines,
                    installs: true,
                },
            );
        }
        Request::LatestMacos => return installs::latest(message),
        Request::Install { spec, image } => {
            return settle(&message, installs::begin(id, &spec, &image));
        }
        Request::InstallProgress { name } => return reply(&message, &installs::progress(&name)),
        Request::CancelInstall { name } => return settle(&message, installs::cancel(&name)),
        Request::Start { spec } => return start(id, spec, Devices::Nat, message),
        Request::StartOffline { spec, project } => {
            return start(id, spec, Devices::Offline(project), message);
        }
        Request::Unwatch { name } => {
            APPS.with_borrow_mut(|apps| {
                if let Some(app) = apps.get_mut(&id) {
                    app.watching.remove(&name);
                }
            });
            return rest(&name);
        }
        Request::Suspend { ref name }
        | Request::Stop { ref name }
        | Request::ShutDown { ref name }
        | Request::Connect { ref name, .. }
        | Request::ConnectOffline { ref name, .. }
        | Request::Watch { ref name }
        | Request::Resize { ref name, .. }
        | Request::Input { ref name, .. } => name.clone(),
    };
    let Some(machine) = find(&name) else {
        return refuse(&message, "The machine is not running");
    };
    if !permitted(machine.offline_owner, id, &request) {
        return refuse(&message, "machine requires its original broker connection");
    }
    match request {
        Request::Suspend { .. } => machine.suspend(move |result| settle(&message, result)),
        Request::Stop { .. } => machine.stop(move |result| settle(&message, result)),
        Request::ShutDown { .. } => settle(&message, machine.shut_down()),
        Request::Connect { port, .. } | Request::ConnectOffline { port, .. } => {
            machine.connect(port, move |socket| match socket {
                Ok(socket) => {
                    if let Some(reply) = message.reply(&Reply::Done) {
                        reply.with_socket(socket.as_fd()).send_reply();
                    }
                }
                Err(reason) => refuse(&message, &reason),
            })
        }
        Request::Watch { .. } => {
            APPS.with_borrow_mut(|apps| {
                if let Some(app) = apps.get_mut(&id) {
                    app.watching.entry(name.clone()).or_default();
                }
            });
            machine.open_screen();
            show(id, &name);
            send_cursor(&machine, Some(id));
        }
        Request::Resize {
            width,
            height,
            retina,
            ..
        } => machine.resize(width, height, retina),
        Request::Input { input, .. } => machine.input(&input),
        Request::Hello
        | Request::Start { .. }
        | Request::StartOffline { .. }
        | Request::Unwatch { .. }
        | Request::LatestMacos
        | Request::Install { .. }
        | Request::InstallProgress { .. }
        | Request::CancelInstall { .. } => {}
    }
}

fn start(id: u64, spec: crate::protocol::Spec, devices: Devices, message: Message) {
    if LEAVING.get() {
        return refuse(&message, "The virtual machine service is stopping");
    }
    // Two windows, or two copies of the app, may ask at once.
    if let Some(machine) = find(&spec.name) {
        if machine.offline() || devices != Devices::Nat {
            return refuse(
                &message,
                "cannot reuse a running machine for an offline boot",
            );
        }
        return reply(&message, &Reply::Done);
    }
    if installs::has(&spec.name) {
        return refuse(&message, "macOS is still being installed on this machine");
    }
    let name = spec.name.clone();
    match Machine::new(spec, devices, id) {
        Ok(machine) => {
            MACHINES.with_borrow_mut(|machines| machines.insert(name, machine.clone()));
            changed(&machine);
            machine.start(move |result| settle(&message, result));
        }
        Err(error) => {
            tracing::warn!(name, %error, "Cannot make a machine");
            exit_when_idle();
            refuse(&message, &error.to_string());
        }
    }
}

/// Tells every app what `machine` does now, and drops it once it has ended.
fn changed(machine: &Rc<Machine>) {
    let described = machine.describe();
    tracing::info!(name = described.name, state = ?described.state, "Machine changed");
    if !described.state.is_live() {
        // Only this one: another may have started under its name since.
        MACHINES.with_borrow_mut(|machines| {
            if machines
                .get(&described.name)
                .is_some_and(|held| Rc::ptr_eq(held, machine))
            {
                machines.remove(&described.name);
            }
        });
        machine.close_screen();
        APPS.with_borrow_mut(|apps| {
            for app in apps.values_mut() {
                app.watching.remove(&described.name);
            }
        });
        exit_when_idle();
    }
    let Ok(message) = Message::new(&Event::Changed { machine: described }) else {
        return;
    };
    let apps: Vec<Connection> = APPS.with_borrow(|apps| {
        apps.values()
            .filter(|app| app.listening)
            .map(|app| app.connection.clone())
            .collect()
    });
    for app in apps {
        app.send(&message);
    }
}

fn watchers(name: &str) -> Vec<u64> {
    APPS.with_borrow(|apps| {
        apps.iter()
            .filter(|(_, app)| app.watching.contains_key(name))
            .map(|(id, _)| *id)
            .collect()
    })
}

/// Sends machine `name`'s new frame to whoever watches it.
fn drew(name: &str) {
    for id in watchers(name) {
        show(id, name);
    }
}

/// Sends app `id` the frame machine `name` shows, or notes that it needs one
/// once it has taken the last.
fn show(id: u64, name: &str) {
    let Some(surface) = find(name).and_then(|machine| machine.surface()) else {
        return;
    };
    let connection = APPS.with_borrow_mut(|apps| {
        let app = apps.get_mut(&id)?;
        let watch = app.watching.get_mut(name)?;
        if std::mem::replace(&mut watch.busy, true) {
            watch.stale = true;
            return None;
        }
        watch.stale = false;
        Some(app.connection.clone())
    });
    let Some(connection) = connection else {
        return;
    };
    let Ok(message) = Message::new(&Event::Frame {
        name: name.to_owned(),
    }) else {
        return;
    };
    let name = name.to_owned();
    connection.request(&message.with_surface(&surface), move |_| {
        let stale = APPS.with_borrow_mut(|apps| {
            let watch = apps.get_mut(&id)?.watching.get_mut(&name)?;
            watch.busy = false;
            Some(watch.stale)
        });
        if stale == Some(true) {
            show(id, &name);
        }
    });
}

/// Sends `machine`'s cursor to app `only`, or to everyone who watches it.
fn send_cursor(machine: &Machine, only: Option<u64>) {
    let Some((event, picture)) = machine.cursor() else {
        return;
    };
    let Ok(mut message) = Message::new(&event) else {
        return;
    };
    if let Some(picture) = picture {
        message = message.with_picture(&picture);
    }
    let to = only.map_or_else(|| watchers(machine.name()), |id| vec![id]);
    APPS.with_borrow(|apps| {
        for app in to.iter().filter_map(|id| apps.get(id)) {
            app.connection.send(&message);
        }
    });
}

/// Whether every machine has ended, and every install.
fn ended() -> bool {
    machines().is_empty() && installs::none()
}

fn is_running(machine: &Machine) -> bool {
    machine.state() == State::Running
}

#[cfg(test)]
mod tests {
    use crate::{
        daemon::{IDLE, idle_for, permitted},
        protocol::Request,
    };
    use std::time::Duration;

    #[test]
    fn offline_access_is_bound_to_the_boot_connection() {
        let name = String::from("sandbox");
        let normal = Request::Connect {
            name: name.clone(),
            port: 7470,
        };
        let offline = Request::ConnectOffline {
            name: name.clone(),
            port: 7470,
        };
        assert!(permitted(None, 2, &normal));
        assert!(!permitted(None, 1, &offline));
        assert!(!permitted(Some(1), 1, &normal));
        assert!(!permitted(Some(1), 2, &normal));
        assert!(!permitted(Some(1), 2, &offline));
        assert!(permitted(Some(1), 1, &offline));
        assert!(!permitted(
            Some(1),
            2,
            &Request::Watch { name: name.clone() }
        ));
        assert!(permitted(Some(1), 2, &Request::Stop { name }));
    }

    #[test]
    fn an_idle_service_waits_for_what_follows_a_request() {
        assert_eq!(idle_for(None), None);
        assert_eq!(idle_for(Some(Duration::ZERO)), Some(IDLE));
        assert_eq!(idle_for(Some(IDLE / 2)), Some(IDLE / 2));
        assert_eq!(idle_for(Some(IDLE)), None);
        assert_eq!(idle_for(Some(IDLE * 2)), None);
    }
}
