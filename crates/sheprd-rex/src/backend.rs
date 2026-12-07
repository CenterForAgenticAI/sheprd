//! `sheprd_backend::Backend`, `WatchBackend`, and `Terminal` implementations
//! backed by a Rex server (`rex.control.v1` + `rex.data.terminal.v1`).

use crate::{
    Endpoint, Error, Result,
    client::{DEFAULT_CONTROL_TIMEOUT, RexControl, RexDataStream},
    tree::{
        ProjectedSession, RexAddress, TreeEvent, TreeState, flatten_terminals, project_sessions,
    },
    wire::{DataChunk, DataControl},
};
use sheprd_backend::{
    Backend, Change, Changes, ClientPaneInputEvent, Exit, History, HistoryAnswer, Role, Size,
    Spawn, SurfaceUpdate, Terminal, TerminalId, TerminalInfo, WatchBackend,
};
use sheprd_terminal::{Emulator, Surface};
use std::time::Duration;

/// Handle to one `rex-server` instance. Cheap to clone and `Send + Sync`.
#[derive(Clone, Debug)]
pub struct RexBackend {
    endpoint: Endpoint,
    scrollback: usize,
    timeout: Duration,
}

impl RexBackend {
    pub fn new(endpoint: Endpoint, scrollback: usize) -> Self {
        Self {
            endpoint,
            scrollback,
            timeout: DEFAULT_CONTROL_TIMEOUT,
        }
    }

    /// Discovers a local `rex-server` via `REX_SERVER` or well-known socket paths.
    pub fn discover(scrollback: usize) -> Option<Self> {
        Endpoint::discover().map(|endpoint| Self::new(endpoint, scrollback))
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// Queries the server and projects Rex's own session -> window -> split
    /// tree hierarchy into Sheprd's workspace/tab/pane structures.
    pub fn projected_sessions(&self) -> Result<Vec<ProjectedSession>> {
        let mut control = RexControl::connect(&self.endpoint, self.timeout)?;
        let sessions = control.list_sessions()?;
        Ok(project_sessions(&sessions))
    }
}

impl Backend for RexBackend {
    type Error = Error;
    type Terminal = RexTerminal;

    fn terminals(&self) -> Result<Vec<TerminalInfo>> {
        let mut control = RexControl::connect(&self.endpoint, self.timeout)?;
        let sessions = control.list_sessions()?;
        Ok(flatten_terminals(&sessions))
    }

    fn attach(&self, id: &TerminalId, size: Size, role: Role) -> Result<RexTerminal> {
        let address = RexAddress::parse(id)?;
        let mut control = RexControl::connect(&self.endpoint, self.timeout)?;
        let _ = control.attach_session(&address.session_id);
        let mut emulator = match role {
            Role::Active => Emulator::new(size, self.scrollback)
                .answering_graphics()
                .answering_status(),
            Role::Observer => Emulator::new(size, self.scrollback),
        };
        // Seed initial screen strictly *before* opening `/api/data` so output
        // produced after `data.connect` cannot overlap with `block.capture`.
        if let Ok(Some(captured)) = control.block_capture(&address.session_id, &address.block_id)
            && !captured.is_empty()
        {
            emulator.feed(captured.as_bytes());
        }
        let ticket = control.data_connect(&address.session_id, &address.block_id)?;
        let stream = RexDataStream::connect(&self.endpoint, &ticket, self.timeout)?;
        let mut terminal = RexTerminal {
            address,
            control,
            emulator,
            ended: false,
            pending_exit: None,
            role,
            stream,
            surface: Surface::default(),
        };
        if role == Role::Active {
            let _ = terminal.resize(size);
        }
        Ok(terminal)
    }

    fn spawn(&self, spawn: &Spawn) -> Result<TerminalInfo> {
        let mut control = RexControl::connect(&self.endpoint, self.timeout)?;
        let cwd = spawn.cwd.as_ref().and_then(|p| p.to_str());
        let created = control.create_session(spawn.name.as_deref(), cwd, &spawn.argv)?;
        let session_id = created
            .get("session_id")
            .or_else(|| created.get("id"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| Error::Protocol("session.create response missing session_id".into()))?;
        let block_id = created
            .get("block_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| Error::Protocol("session.create response missing block_id".into()))?;
        let id = RexAddress::new(session_id, block_id)?.to_terminal_id()?;
        Ok(TerminalInfo {
            agent: sheprd_backend::AgentStatus::Unknown,
            cwd: spawn.cwd.clone(),
            foreground: None,
            id,
            labels: spawn.labels.clone(),
            name: spawn.name.clone(),
            reporter: None,
            state: sheprd_backend::RunState::Running,
            title: None,
        })
    }

    fn kill(&self, id: &TerminalId) -> Result<()> {
        let address = RexAddress::parse(id)?;
        let mut control = RexControl::connect(&self.endpoint, self.timeout)?;
        control.block_close(&address.session_id, &address.block_id)
    }
}

/// Ordered event stream watching a `rex-server`'s session tree.
pub struct RexChanges {
    control: RexControl,
    tree: TreeState,
}

impl RexChanges {
    fn resync(&mut self) -> Result<Change> {
        self.control.clear_pending_events();
        let sessions = self.control.list_sessions()?;
        for session in &sessions {
            let _ = self.control.attach_session(&session.id);
        }
        let snapshot = self.tree.replace(&sessions);
        Ok(Change::Resync(snapshot))
    }
}

impl Changes for RexChanges {
    type Error = Error;

    fn next(&mut self, timeout: Duration) -> Result<Vec<Change>> {
        if self.control.take_events_overflowed() {
            return Ok(vec![self.resync()?]);
        }
        let mut changes = Vec::new();
        let Some(frame) = self.control.next_event(timeout)? else {
            return Ok(changes);
        };
        match self.tree.apply_event(&frame) {
            TreeEvent::Change(change) => changes.push(*change),
            TreeEvent::ResyncNeeded => return Ok(vec![self.resync()?]),
            TreeEvent::Ignored => {}
        }
        while let Some(frame) = self.control.next_event(Duration::ZERO)? {
            match self.tree.apply_event(&frame) {
                TreeEvent::Change(change) => changes.push(*change),
                TreeEvent::ResyncNeeded => return Ok(vec![self.resync()?]),
                TreeEvent::Ignored => {}
            }
            if changes.len() >= 64 {
                break;
            }
        }
        Ok(changes)
    }
}

impl WatchBackend for RexBackend {
    type Changes = RexChanges;

    fn watch(&self) -> Result<(Vec<TerminalInfo>, Self::Changes)> {
        let mut control = RexControl::connect(&self.endpoint, self.timeout)?;
        let sessions = control.list_sessions()?;
        for session in &sessions {
            let _ = control.attach_session(&session.id);
        }
        let tree = TreeState::from_sessions(&sessions);
        let snapshot = tree.snapshot();
        Ok((snapshot, RexChanges { control, tree }))
    }
}

/// One attached Rex block driven through `sheprd-terminal`.
pub struct RexTerminal {
    address: RexAddress,
    control: RexControl,
    emulator: Emulator,
    ended: bool,
    pending_exit: Option<Exit>,
    role: Role,
    stream: RexDataStream,
    surface: Surface,
}

impl RexTerminal {
    fn drain_stream(&mut self, timeout: Duration) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        match self.stream.next_chunks(timeout) {
            Ok(chunks) => {
                for chunk in chunks {
                    self.apply_chunk(chunk);
                }
                Ok(())
            }
            Err(Error::Closed) => {
                self.ended = true;
                self.pending_exit = Some(Exit::default());
                Ok(())
            }
            Err(err) => Err(err),
        }
    }

    fn apply_chunk(&mut self, chunk: DataChunk) {
        match chunk {
            DataChunk::Snapshot(ghostsnp) => {
                // Validate the `GHOSTSNP` binary snapshot header without
                // re-capturing: initial screen hydration already ran before
                // `data.connect`, so live bytes cannot overlap or repeat.
                match crate::ghostsnp::parse_header(&ghostsnp) {
                    Ok(header) => {
                        tracing::debug!(
                            version = header.version,
                            flags = header.flags,
                            bytes = header.total_bytes,
                            "validated GHOSTSNP snapshot header on /api/data"
                        );
                    }
                    Err(error) => {
                        tracing::debug!(%error, "ignoring malformed GHOSTSNP snapshot header");
                    }
                }
            }
            DataChunk::Control { control, .. } => {
                if let DataControl::Resize { cols, rows } = control
                    && let Ok(size) = Size::new(cols, rows)
                {
                    self.emulator.resize(size);
                }
            }
            DataChunk::Bytes(bytes) => {
                self.emulator.feed(&bytes);
            }
        }
    }
}

impl Terminal for RexTerminal {
    type Error = Error;

    fn input(&mut self, input: &ClientPaneInputEvent) -> Result<()> {
        let bytes = self.emulator.input_bytes(input, self.role);
        if bytes.is_empty() || self.ended {
            return Ok(());
        }
        self.control
            .block_write(&self.address.session_id, &self.address.block_id, &bytes)
    }

    fn resize(&mut self, size: Size) -> Result<()> {
        self.emulator.resize(size);
        if self.role == Role::Active && !self.ended {
            self.control.block_resize(
                &self.address.session_id,
                &self.address.block_id,
                size.cols(),
                size.rows(),
            )?;
        }
        Ok(())
    }

    fn focus(&mut self, focused: bool) -> Result<()> {
        if self.role == Role::Active && !self.ended && self.emulator.modes().focus_reporting {
            let seq: &[u8] = if focused { b"\x1b[I" } else { b"\x1b[O" };
            self.control
                .block_write(&self.address.session_id, &self.address.block_id, seq)?;
        }
        Ok(())
    }

    fn cell_pixels(&mut self, width: u16, height: u16) -> Result<()> {
        self.emulator.set_cell_pixels(width.into(), height.into());
        Ok(())
    }

    fn next(&mut self, timeout: Duration) -> Result<Vec<SurfaceUpdate>> {
        self.drain_stream(self.surface.timeout(timeout))?;
        if self.role == Role::Active && !self.ended {
            let replies = self.emulator.take_replies();
            if !replies.is_empty() {
                let _ = self.control.block_write(
                    &self.address.session_id,
                    &self.address.block_id,
                    &replies,
                );
            }
        }
        let mut updates = self.surface.updates(&mut self.emulator, self.ended);
        if let Some(exit) = self.pending_exit.take() {
            updates.push(SurfaceUpdate::Ended(exit));
        }
        Ok(updates)
    }

    fn history(&mut self, request: &History) -> Result<HistoryAnswer> {
        Ok(self.emulator.history(request)?)
    }
}
