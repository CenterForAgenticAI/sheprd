use super::{
    AgentReport, Error, HostCommand, Result, Tmux,
    control::{self, Message},
};
use sheprd_backend::{
    AgentStatus, ClientPaneInputEvent, History, HistoryAnswer, ProgramState, ProgramStatus, Role,
    Size, SurfaceUpdate, TerminalId,
};
use sheprd_terminal::{Emulator, Surface};
use std::{
    any::Any,
    fmt::Write as _,
    io::{BufReader, Write},
    process::{Child, Stdio},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

struct Client {
    child: Child,
    /// Shared transport lease (such as an SSH mux channel), dropped only after
    /// `child` has been killed and reaped in [`Drop::drop`].
    _lease: Option<Box<dyn Any + Send>>,
}

impl Drop for Client {
    fn drop(&mut self) {
        // The child is only the attaching client. Dropping a view must leave
        // the server and its program running.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct TmuxTerminal {
    _client: Option<Client>,
    commands: SyncSender<Command>,
    output: Receiver<Message>,
    wake: Option<SyncSender<Message>>,
    emulator: Emulator,
    surface: Surface,
    role: Role,
    replay_deadline: Option<Instant>,
    ended: bool,
    pending_exit: Option<sheprd_backend::Exit>,
    /// The server this client attached, by its PID, and the session, asked
    /// whether the session ended when the client closes; none in tests.
    session: Option<Attached>,
    /// Last OSC 7501 summary published to `SHEPRD_TMUX_REPORT` for this pane,
    /// used to avoid redundant `tmux set-environment` calls.
    last_published_status: Option<(AgentStatus, String, Option<String>)>,
}

struct Attached {
    tmux: Tmux,
    id: TerminalId,
    server: u32,
}

pub(super) enum Command {
    Keys(Vec<u8>),
    Resize(Size),
}

fn write_command(out: &mut impl Write, pane: &str, cmd: Command) -> std::io::Result<()> {
    match cmd {
        Command::Resize(size) => writeln!(out, "refresh-client -C {}x{}", size.cols(), size.rows()),
        Command::Keys(bytes) => {
            let mut line = String::new();
            for chunk in bytes.chunks(256) {
                line.clear();
                let _ = write!(line, "send-keys -H -t {pane}");
                for byte in chunk {
                    let _ = write!(line, " {byte:02x}");
                }
                line.push('\n');
                out.write_all(line.as_bytes())?;
            }
            Ok(())
        }
    }
}

impl TmuxTerminal {
    pub(super) fn attach(tmux: &Tmux, id: &TerminalId, size: Size, role: Role) -> Result<Self> {
        let target = Tmux::target(id)?;
        let mut cmd = tmux.command();
        cmd.args([
            "display-message",
            "-p",
            "-t",
            &format!("{target}:"),
            "#{pane_id}|#{pid}",
        ]);
        let response = tmux.run(cmd)?;
        let response = std::str::from_utf8(&response).map_err(|_| Error::Invalid)?;
        let (pane, server) = response.trim().split_once('|').unwrap_or_default();
        if pane.is_empty() {
            return Err(Error::MissingPane);
        }
        let pane = Some(pane)
            .filter(|p| {
                p.strip_prefix('%')
                    .is_some_and(|n| n.parse::<u32>().is_ok())
            })
            .ok_or(Error::Invalid)?
            .to_owned();
        let server = server.parse::<u32>().map_err(|_| Error::Invalid)?;
        let emulator = match role {
            Role::Active => Emulator::new(size, tmux.scrollback).answering_status(),
            Role::Observer => Emulator::new(size, tmux.scrollback),
        };
        let history_limit = tmux.scrollback.min(100_000);
        let mut cmd = tmux.command();
        cmd.args(["-C", "attach-session", "-t", &target]);
        if role == Role::Observer {
            cmd.args(["-f", "ignore-size,read-only"]);
        }
        let mut terminal = tmux.with_command(cmd, true, |cmd| {
            Self::control(cmd, pane, emulator, history_limit, size, role)
        })?;
        terminal.session = Some(Attached {
            tmux: tmux.clone(),
            id: id.clone(),
            server,
        });
        Ok(terminal)
    }

    /// Whether the session this client attached has ended, rather than its
    /// server having stopped under it. Only the very server it attached,
    /// answering without that session, proves the end: another pane or the
    /// phone service may already have started a new server on the socket,
    /// which never had it. A stopped server is a loss that a new attach may
    /// recover, and so is any doubt.
    fn session_ended(&self) -> bool {
        let Some(attached) = &self.session else {
            return true;
        };
        let mut cmd = attached.tmux.command();
        // One answer from one server: its PID and every session it has.
        cmd.args(["display-message", "-p", "#{pid} #{S:#{session_name} }"]);
        attached.tmux.run(cmd).is_ok_and(|answer| {
            ended_on(
                &String::from_utf8_lossy(&answer),
                attached.server,
                &attached.id,
            )
        })
    }

    pub(super) fn control(
        host_cmd: HostCommand,
        pane: String,
        emulator: Emulator,
        history_limit: usize,
        size: Size,
        role: Role,
    ) -> Result<Self> {
        let (mut cmd, lease) = host_cmd.into_parts();
        let mut client = Client {
            child: cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
            _lease: lease,
        };
        let mut stdin = client.child.stdin.take().ok_or(Error::Invalid)?;
        let stdout = client.child.stdout.take().ok_or(Error::Invalid)?;
        // The reader first seeds the emulator at the pane's actual size;
        // a driving view then asks for its own size.
        const DIMENSIONS: &str = "#{history_size} #{pane_height} #{pane_width} #{alternate_on} #{alternate_saved_x} #{alternate_saved_y}";
        const CURSOR: &str = "#{cursor_x} #{cursor_y} #{keypad_cursor_flag} #{bracket_paste_flag} #{mouse_standard_flag} #{mouse_button_flag} #{mouse_all_flag} #{mouse_sgr_flag} #{mouse_utf8_flag} #{cursor_flag}";
        let sentinel = uuid::Uuid::new_v4().to_string();
        let normal_start = if history_limit > 0 {
            format!(" -S -{history_limit}")
        } else {
            String::new()
        };
        let history_start = history_limit.max(1);
        writeln!(
            stdin,
            "display-message -p -t {pane} '{DIMENSIONS}' ; \
             if-shell -F -t {pane} '#{{alternate_on}}' \
             'capture-pane -p -e -J -S -{history_start} -E -1 -t {pane} ; display-message -p {sentinel} ; \
              capture-pane -a -q -p -e -J -t {pane} ; display-message -p {sentinel} ; \
              capture-pane -p -e -J -t {pane} ; display-message -p {sentinel}' \
             'capture-pane -p -e -J{normal_start} -t {pane} ; display-message -p {sentinel}' ; \
             display-message -p -t {pane} '{CURSOR}'"
        )?;
        // If a capture fails and aborts the command list above, this standalone
        // sentinel still runs so the reader exits the capture block at once.
        writeln!(stdin, "display-message -p {sentinel}")?;
        writeln!(
            stdin,
            "refresh-client -B 'sheprd-exit::#{{pane_dead}}/#{{pane_dead_status}}'"
        )?;
        let (send, output) = mpsc::sync_channel(16);
        let wake = send.clone();
        let (ready, attached) = mpsc::sync_channel(1);
        let read_pane = pane.clone();
        std::thread::Builder::new()
            .name("tmux-output".into())
            .spawn(move || {
                if let Err(error) = control::read(
                    BufReader::new(stdout),
                    &read_pane,
                    history_limit,
                    &sentinel,
                    &send,
                    Some(ready),
                ) {
                    let _ = send.send(Message::Failed(error));
                }
            })?;
        // The first control reply proves the remote transport authenticated.
        // Keep cloud credentials in scope until that happens.
        attached
            .recv_timeout(Duration::from_secs(20))
            .map_err(|_| std::io::Error::other("tmux did not acknowledge attachment"))?;
        let (commands, queue) = mpsc::sync_channel::<Command>(256);
        std::thread::Builder::new()
            .name("tmux-input".into())
            .spawn(move || {
                for command in queue {
                    if write_command(&mut stdin, &pane, command).is_err() {
                        break;
                    }
                }
            })?;
        let mut terminal = Self {
            _client: Some(client),
            commands,
            output,
            wake: Some(wake),
            emulator,
            surface: Surface::default(),
            role,
            replay_deadline: Some(Instant::now() + Duration::from_secs(15)),
            ended: false,
            pending_exit: None,
            session: None,
            last_published_status: None,
        };
        sheprd_backend::Terminal::resize(&mut terminal, size)?;
        Ok(terminal)
    }

    #[cfg(test)]
    pub(super) fn for_test(
        commands: SyncSender<Command>,
        output: Receiver<Message>,
        size: Size,
    ) -> Self {
        Self {
            _client: None,
            commands,
            output,
            wake: None,
            replay_deadline: None,
            emulator: Emulator::new(size, 100).answering_status(),
            surface: Surface::default(),
            role: Role::Active,
            ended: false,
            pending_exit: None,
            session: None,
            last_published_status: None,
        }
    }

    fn drain_output(&mut self, timeout: Duration) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        let mut msg = self.output.recv_timeout(timeout);
        for index in 0..128 {
            match msg {
                Ok(Message::Seeded) => self.replay_deadline = None,
                Ok(Message::Bytes(bytes)) => self.emulator.feed(&bytes),
                Ok(Message::Resize(size)) => self.emulator.resize(size),
                Ok(Message::Exit(exit)) => {
                    self.end(exit);
                    break;
                }
                Ok(Message::Closed { server_gone }) => {
                    let ended = !server_gone && self.session_ended();
                    // A stopping server waits for every client to leave.
                    self._client = None;
                    if !ended {
                        return Err(Error::ServerStopped);
                    }
                    self.end(sheprd_backend::Exit::default());
                    break;
                }
                Ok(Message::Failed(error)) => return Err(error),
                Ok(Message::Wake) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Invalid),
            }
            if index == 127 {
                break;
            }
            msg = match self.output.try_recv() {
                Ok(msg) => Ok(msg),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Err(mpsc::RecvTimeoutError::Disconnected),
            };
        }
        Ok(())
    }

    /// Reports `exit` and lets the client go: an ended view reads no more,
    /// and a client left attached would keep a stopping server alive, so
    /// it could not be started again for a recovery.
    fn end(&mut self, exit: sheprd_backend::Exit) {
        self.pending_exit = Some(exit);
        self.ended = true;
        self._client = None;
    }

    fn command(&mut self, mut cmd: Command) -> Result<()> {
        loop {
            if self.ended {
                return Ok(());
            }
            match self.commands.try_send(cmd) {
                Ok(()) => return Ok(()),
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    return Err(std::io::Error::other("tmux input closed").into());
                }
                Err(mpsc::TrySendError::Full(unsent)) => {
                    cmd = unsent;
                    // Drain pending output while waiting for room so tmux cannot
                    // stall on stdout while the input thread waits on stdin.
                    self.drain_output(Duration::from_millis(5))?;
                }
            }
        }
    }

    fn publish_osc_status(&mut self, status: &ProgramStatus) {
        if self.role != Role::Active || status.id.is_some() {
            return;
        }
        // `sheprd-acp` publishes its own richer AgentReport (including pid and
        // chat endpoint), so do not overwrite it with an OSC-only summary.
        if status
            .app
            .as_deref()
            .is_some_and(super::agent::is_acp_program)
        {
            return;
        }
        let Some(attached) = &self.session else {
            return;
        };
        if status.state == ProgramState::Clear {
            self.last_published_status = None;
            // Clear any saved OSC report or stale dead `sheprd-acp` report,
            // even after detaching and reattaching, while never deleting a
            // report owned by a live `sheprd-acp` foreground process.
            if attached
                .tmux
                .read_saved_report(&attached.id)
                .ok()
                .flatten()
                .is_some_and(|saved| !saved.is_active_acp())
            {
                let _ = attached.tmux.report(&attached.id, None);
            }
            return;
        }
        let summary = (
            status.state.to_agent_status(),
            status.app.clone().unwrap_or_default(),
            status.title.clone(),
        );
        if self.last_published_status.as_ref() == Some(&summary) {
            return;
        }
        // Never clobber an active `sheprd-acp` report owned by a live
        // foreground `sheprd-acp` process, while still replacing a stale
        // report left behind if `sheprd-acp` was killed without cleanup.
        if attached
            .tmux
            .read_saved_report(&attached.id)
            .ok()
            .flatten()
            .is_some_and(|saved| saved.is_active_acp())
        {
            self.last_published_status = None;
            return;
        }
        let report = AgentReport {
            pid: 0,
            status: summary.0,
            display: summary.1.clone(),
            title: summary.2.clone(),
            endpoint: None,
        };
        if attached.tmux.report(&attached.id, Some(&report)).is_ok() {
            self.last_published_status = Some(summary);
        }
    }

    fn keys(&mut self, bytes: Vec<u8>) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.command(Command::Keys(bytes))
    }
}

impl sheprd_backend::Terminal for TmuxTerminal {
    type Error = Error;

    fn input(&mut self, input: &ClientPaneInputEvent) -> Result<()> {
        let bytes = self.emulator.input_bytes(input, self.role);
        self.keys(bytes)
    }

    fn resize(&mut self, size: Size) -> Result<()> {
        if self.role == Role::Active {
            self.command(Command::Resize(size))?;
            // The server publishes the applied layout in control mode.
        }
        Ok(())
    }

    fn focus(&mut self, focused: bool) -> Result<()> {
        if self.role == Role::Active && self.emulator.modes().focus_reporting {
            self.keys(if focused { b"\x1b[I" } else { b"\x1b[O" }.to_vec())?;
        }
        Ok(())
    }

    fn cell_pixels(&mut self, width: u16, height: u16) -> Result<()> {
        self.emulator.set_cell_pixels(width.into(), height.into());
        Ok(())
    }

    fn replay_pending(&self) -> bool {
        self.replay_deadline.is_some() && !self.ended
    }

    fn next(&mut self, timeout: Duration) -> Result<Vec<SurfaceUpdate>> {
        let mut wait = self.surface.timeout(timeout);
        if let Some(deadline) = self.replay_deadline {
            wait = wait.min(deadline.saturating_duration_since(Instant::now()));
        }
        self.drain_output(wait)?;
        // Captured history is a snapshot. Do not paint each intermediate
        // screen as if the user were scrolling through the entire buffer.
        if let Some(deadline) = self.replay_deadline
            && !self.ended
        {
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "tmux capture timed out",
                )
                .into());
            }
            return Ok(Vec::new());
        }
        if self.role == Role::Active {
            let replies = self.emulator.take_replies();
            if !replies.is_empty() {
                let _ = self.keys(replies);
            }
        }
        let mut updates = self.surface.updates(&mut self.emulator, self.ended);
        let latest_root_status = updates.iter().rev().find_map(|update| match update {
            SurfaceUpdate::ProgramStatus(status) if status.id.is_none() => Some(status.clone()),
            _ => None,
        });
        if let Some(status) = latest_root_status {
            self.publish_osc_status(&status);
        }
        if let Some(exit) = self.pending_exit.take() {
            updates.push(SurfaceUpdate::Ended(exit));
        }
        Ok(updates)
    }

    fn history(&mut self, request: &History) -> Result<HistoryAnswer> {
        Ok(self.emulator.history(request)?)
    }

    fn waker(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let wake = self.wake.clone()?;
        Some(Arc::new(move || {
            let _ = wake.try_send(Message::Wake);
        }))
    }
}

/// Whether `answer`, a server's PID followed by its session names, proves
/// that server `server` no longer has session `id`.
pub(super) fn ended_on(answer: &str, server: u32, id: &TerminalId) -> bool {
    let mut words = answer.split_whitespace();
    words.next().and_then(|pid| pid.parse::<u32>().ok()) == Some(server)
        && words.all(|name| name != id.as_str())
}

#[test]
#[allow(clippy::unwrap_used)]
fn a_partial_capture_is_not_published_before_the_cursor() {
    use sheprd_backend::Terminal as _;
    let (commands, reader) = mpsc::sync_channel(4);
    let (sender, output) = mpsc::sync_channel(4);
    let mut term = TmuxTerminal::for_test(commands, output, Size::new(80, 24).unwrap());
    term.replay_deadline = Some(Instant::now() + Duration::from_secs(5));
    sender.send(Message::Bytes(b"old".to_vec())).unwrap();
    assert!(term.next(Duration::ZERO).unwrap().is_empty());
    assert!(term.replay_pending());
    sender
        .send(Message::Bytes(b"\rnew\x1b[?2004h".to_vec()))
        .unwrap();
    sender.send(Message::Seeded).unwrap();
    let updates = term.next(Duration::ZERO).unwrap();
    assert!(!term.replay_pending());
    term.input(&ClientPaneInputEvent::Paste("a\nb".into()))
        .unwrap();
    assert!(
        matches!(reader.try_recv(), Ok(Command::Keys(bytes)) if bytes == b"\x1b[200~a\nb\x1b[201~")
    );
    assert!(
        matches!(term.history(&History::Text), Ok(HistoryAnswer::Text(text)) if text.contains("new"))
    );
    assert!(
        updates
            .iter()
            .any(|u| matches!(u, SurfaceUpdate::Frame(f) if f.cells[0].symbol == "n"))
    );
}

#[test]
#[allow(clippy::unwrap_used)]
fn an_incomplete_capture_cannot_wait_forever() {
    use sheprd_backend::Terminal as _;
    let (commands, _reader) = mpsc::sync_channel(1);
    let (_sender, output) = mpsc::sync_channel(1);
    let mut term = TmuxTerminal::for_test(commands, output, Size::new(80, 24).unwrap());
    term.replay_deadline = Some(Instant::now());
    assert!(
        matches!(term.next(Duration::from_secs(60)), Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut)
    );
}
