//! How long the worker waits when nothing happens, and after a command.

use super::*;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

const GUARD: Duration = Duration::from_secs(5);

/// Reports every wait it is asked for, and ends one only on a wake.
#[derive(Clone)]
struct Waits(SyncSender<Duration>);

struct WaitsTerminal {
    waits: SyncSender<Duration>,
    wake: SyncSender<()>,
    woken: Receiver<()>,
}

impl Backend for Waits {
    type Error = Failure;
    type Terminal = WaitsTerminal;

    fn terminals(&self) -> Result<Vec<TerminalInfo>, Failure> {
        Ok(Vec::new())
    }

    fn spawn(&self, _: &Spawn) -> Result<TerminalInfo, Failure> {
        Err(Failure)
    }

    fn attach(&self, _: &TerminalId, _: Size, _: Role) -> Result<WaitsTerminal, Failure> {
        let (wake, woken) = sync_channel(1);
        Ok(WaitsTerminal {
            waits: self.0.clone(),
            wake,
            woken,
        })
    }

    fn kill(&self, _: &TerminalId) -> Result<(), Failure> {
        Ok(())
    }
}

impl Terminal for WaitsTerminal {
    type Error = Failure;

    fn input(&mut self, _: &ClientPaneInputEvent) -> Result<(), Failure> {
        Ok(())
    }

    fn resize(&mut self, _: Size) -> Result<(), Failure> {
        Ok(())
    }

    fn cell_pixels(&mut self, _: u16, _: u16) -> Result<(), Failure> {
        Ok(())
    }

    fn focus(&mut self, _: bool) -> Result<(), Failure> {
        Ok(())
    }

    fn next(&mut self, timeout: Duration) -> Result<Vec<SurfaceUpdate>, Failure> {
        self.waits.send(timeout).map_err(|_| Failure)?;
        if !timeout.is_zero() {
            self.woken.recv_timeout(GUARD).map_err(|_| Failure)?;
        }
        Ok(Vec::new())
    }

    fn history(&mut self, _: &History) -> Result<HistoryAnswer, Failure> {
        Ok(HistoryAnswer::Done)
    }

    fn waker(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let wake = self.wake.clone();
        Some(Arc::new(move || {
            let _ = wake.try_send(());
        }))
    }
}

fn attached(role: Role) -> (worker::Link, Receiver<Duration>) {
    let (send, waits) = sync_channel(16);
    let id = TerminalId::new("t1").unwrap();
    let link = worker::spawn(Waits(send), id, size(80, 24), role).unwrap();
    (link, waits)
}

#[test]
fn an_idle_terminal_rarely_wakes_and_shows_a_scroll_at_once() {
    let (link, waits) = attached(Role::Active);
    let idle = waits.recv_timeout(GUARD).unwrap();
    assert!(idle >= Duration::from_secs(1), "{idle:?}");
    // The program answers neither, so only the worker can show the change.
    for command in [
        Command::History {
            id: 1,
            request: History::Text,
        },
        Command::Input(ClientPaneInputEvent::TextCommit("z".into())),
    ] {
        link.send(command);
        assert_eq!(waits.recv_timeout(GUARD).unwrap(), Duration::ZERO);
        assert_eq!(waits.recv_timeout(GUARD).unwrap(), idle);
    }
}

#[test]
fn an_observer_waits_less_so_it_follows_its_terminals_size() {
    let (_link, waits) = attached(Role::Observer);
    let idle = waits.recv_timeout(GUARD).unwrap();
    assert!(
        !idle.is_zero() && idle <= Duration::from_millis(250),
        "{idle:?}"
    );
}
