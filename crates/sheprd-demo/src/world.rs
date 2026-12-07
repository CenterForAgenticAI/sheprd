//! One demo host's made-up core: its terminals, documents, and the streams
//! clients opened on them. Every request is answered from here, and every
//! effect it would have had goes to the journal instead.

use crate::{
    journal::{Effect, Journal},
    script::{self, Agent, Changed, Line, Shell},
};
use serde_json::{Value, json};
use sheprd_core_client::frame::{self, Kind};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::{SyncSender, TrySendError},
};

/// Initial credit granted to each newly opened stream (matches `sheprd-core-client`).
const INITIAL_CREDIT: i64 = 256 * 1024;
/// Upper bound on accumulated credit so arithmetic never overflows.
const MAX_CREDIT: i64 = 8 << 20;

/// The pid a chat's made-up `sheprd-acp` reports: above every system's
/// largest (Linux allows at most 2^22, macOS 99,999), so it names no process.
const NO_PROCESS: i32 = 1_999_999_999;

/// Bytes queued for one connection's writer.
pub(crate) type Outbox = SyncSender<Vec<u8>>;

/// What a terminal pretends to run.
#[derive(Clone, Debug)]
pub(crate) enum Program {
    Agent(Agent),
    Shell(Shell),
    /// An agent in a chat (`sheprd-acp`), whose status is its chat's.
    Chat(crate::chat::Shared),
}

/// A terminal of the made-up core.
#[derive(Clone, Debug)]
pub(crate) struct Term {
    pub(crate) address: String,
    pub(crate) argv: Vec<String>,
    pub(crate) cwd: String,
    pub(crate) name: Option<String>,
    pub(crate) labels: BTreeMap<String, String>,
    pub(crate) cols: u16,
    pub(crate) rows: u16,
    pub(crate) finished: Option<String>,
    pub(crate) turn: u64,
    pub(crate) program: Program,
}

impl Term {
    pub(crate) fn new(address: &str, cwd: &str, argv: &[&str], program: Program) -> Self {
        Self {
            address: address.to_owned(),
            argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
            cwd: cwd.to_owned(),
            name: None,
            labels: BTreeMap::new(),
            cols: 100,
            rows: 30,
            finished: None,
            turn: 1,
            program,
        }
    }

    /// The record herdr-core answers for it. It has no pid: no process on
    /// this computer stands behind it.
    pub(crate) fn record(&self) -> Value {
        let mut record = json!({
            "address": self.address,
            "argv": self.argv,
            "cols": self.cols,
            "rows": self.rows,
            "cwd": self.cwd,
            "keep": false,
            "labels": self.labels,
            "name": self.name,
            "state": if self.finished.is_some() { "finished" } else { "live" },
            "title": self.title(),
        });
        if let Some(reason) = &self.finished {
            record["reason"] = json!(reason);
        }
        match &self.program {
            Program::Agent(agent) => record["status"] = agent.status(),
            Program::Chat(chat) => {
                record["status"] = crate::chat::lock(chat).status();
                // The app takes a terminal for a chat only while
                // `sheprd-acp` is in front. Its pid is past any a system
                // hands out, so nothing that looks it up finds a process.
                record["foreground"] = json!({
                    "argv": self.argv,
                    "cwd": self.cwd,
                    "name": "sheprd-acp",
                    "pid": NO_PROCESS,
                });
            }
            Program::Shell(_) => {}
        }
        record
    }

    fn title(&self) -> String {
        match &self.program {
            Program::Agent(agent) => format!("{} · {}", agent.title, agent.task),
            Program::Shell(shell) if shell.command.is_empty() => "zsh".to_owned(),
            Program::Shell(shell) => shell.command.clone(),
            Program::Chat(chat) => {
                let status = crate::chat::lock(chat).status();
                status["title"].as_str().unwrap_or_default().to_owned()
            }
        }
    }

    pub(crate) fn lines(&self) -> Vec<Line> {
        let cwd = short(&self.cwd);
        match &self.program {
            Program::Agent(agent) => agent.lines(cwd),
            Program::Shell(shell) => shell.lines(cwd),
            Program::Chat(chat) => crate::chat::lock(chat).lines(),
        }
    }

    fn paint(&self) -> Vec<u8> {
        script::paint(&self.lines(), self.cols, self.rows)
    }
}

/// The last two parts of a path, as a prompt shows it.
fn short(path: &str) -> &str {
    let mut cuts = path.rmatch_indices('/').map(|(at, _)| at);
    cuts.nth(1).map_or(path, |at| &path[at + 1..])
}

/// A stream a client opened: the events, or one terminal's screen.
struct Sink {
    conn: u64,
    channel: u32,
    out: Outbox,
    /// The terminal it shows; `None` for the event stream.
    terminal: Option<String>,
    /// Remaining byte credit for this stream.
    credit: i64,
    /// Terminal stream needs a fresh repaint once credit is replenished.
    pending_repaint: bool,
    /// Terminals whose events were dropped while the outbox was full.
    missed_terminals: BTreeSet<String>,
}

/// Why a request was refused, as herdr-core words it.
#[derive(Debug)]
pub(crate) struct Refusal {
    pub(crate) code: i64,
    pub(crate) message: String,
    pub(crate) kind: Option<&'static str>,
}

impl Refusal {
    fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: -32000,
            message: message.into(),
            kind: Some(kind),
        }
    }

    fn unknown(method: &str) -> Self {
        Self {
            code: -32601,
            message: format!("unknown method {method}"),
            kind: None,
        }
    }

    pub(crate) fn to_value(&self) -> Value {
        let mut error = json!({"code": self.code, "message": self.message});
        if let Some(kind) = self.kind {
            error["data"] = json!({"kind": kind});
        }
        error
    }
}

/// The connection a request came on: who it is and where its answers go.
pub(crate) struct Caller<'a> {
    pub(crate) conn: u64,
    pub(crate) out: &'a Outbox,
    pub(crate) next_channel: &'a mut u32,
}

impl Caller<'_> {
    fn open(&mut self) -> u32 {
        let channel = *self.next_channel;
        *self.next_channel += 1;
        channel
    }
}

/// A made-up core.
pub(crate) struct World {
    pub(crate) host: String,
    pub(crate) id: String,
    terms: Vec<Term>,
    next_terminal: u32,
    seq: u64,
    ticks: u64,
    events_sent: u64,
    events_missed: u64,
    docs: BTreeMap<String, (Value, u64)>,
    sinks: Vec<Sink>,
    pub(crate) journal: Journal,
}

impl World {
    pub(crate) fn new(host: &str, journal: Journal) -> Self {
        Self {
            host: host.to_owned(),
            id: format!("demo-{host}"),
            terms: Vec::new(),
            next_terminal: 1,
            seq: 0,
            ticks: 0,
            events_sent: 0,
            events_missed: 0,
            docs: BTreeMap::new(),
            sinks: Vec::new(),
            journal,
        }
    }

    /// The next free address, `t1` onward.
    pub(crate) fn address(&mut self) -> String {
        let address = format!("t{}", self.next_terminal);
        self.next_terminal += 1;
        address
    }

    pub(crate) fn add(&mut self, term: Term) {
        self.terms.push(term);
    }

    pub(crate) fn set_doc(&mut self, name: &str, value: Value) {
        let version = self.docs.get(name).map_or(0, |(_, version)| *version) + 1;
        self.docs.insert(name.to_owned(), (value, version));
    }

    fn term(&mut self, params: &Value) -> Result<&mut Term, Refusal> {
        let address = params["terminal"].as_str().unwrap_or_default();
        self.terms
            .iter_mut()
            .find(|term| term.address == address)
            .ok_or_else(|| Refusal::new("not_found", format!("no terminal {address}")))
    }

    /// Answers one request.
    pub(crate) fn call(
        &mut self,
        caller: &mut Caller<'_>,
        method: &str,
        params: &Value,
    ) -> Result<Value, Refusal> {
        match method {
            "terminal.list" => {
                let all = params["all"].as_bool().unwrap_or(false);
                let terminals: Vec<Value> = self
                    .terms
                    .iter()
                    .filter(|term| all || term.finished.is_none())
                    .map(Term::record)
                    .collect();
                Ok(json!({"terminals": terminals, "hidden_finished": 0}))
            }
            "events.subscribe" => {
                let channel = caller.open();
                self.sinks.push(Sink {
                    conn: caller.conn,
                    channel,
                    out: caller.out.clone(),
                    terminal: None,
                    credit: INITIAL_CREDIT,
                    pending_repaint: false,
                    missed_terminals: BTreeSet::new(),
                });
                let terminals: Vec<Value> = self.terms.iter().map(Term::record).collect();
                Ok(json!({"channel": channel, "seq": self.seq, "terminals": terminals}))
            }
            "terminal.attach" => self.attach(caller, params),
            "terminal.read" => {
                let term = self.term(params)?;
                Ok(json!({"text": script::text(&term.lines(), term.cols)}))
            }
            "terminal.run" => Ok(self.run(params)),
            "terminal.send" => self.send(params),
            "terminal.keys" => {
                let host = self.host.clone();
                let journal = self.journal.clone();
                let term = self.term(params)?;
                let keys: Vec<&str> = params["keys"]
                    .as_array()
                    .map(|keys| keys.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let detail = format!("Would have pressed {} in {}", keys.join(" "), term.title());
                journal.record(Effect::Keys, &host, Some(&term.address), detail);
                Ok(json!({}))
            }
            "terminal.wait" => {
                let term = self.term(params)?;
                let status = match &term.program {
                    Program::Agent(agent) => agent.status()["state"].clone(),
                    Program::Chat(chat) => crate::chat::lock(chat).status()["state"].clone(),
                    Program::Shell(_) => Value::Null,
                };
                Ok(
                    json!({"ended": false, "reason": "timeout", "status": status, "turn": term.turn}),
                )
            }
            "terminal.kill" => self.kill(params),
            "terminal.label" => self.label(params),
            "doc.get" => {
                let name = params["name"].as_str().unwrap_or_default();
                let (value, version) = self.docs.get(name).cloned().unwrap_or((Value::Null, 0));
                Ok(json!({"value": value, "version": version}))
            }
            "doc.set" => self.doc_set(params),
            other => Err(Refusal::unknown(other)),
        }
    }

    fn attach(&mut self, caller: &mut Caller<'_>, params: &Value) -> Result<Value, Refusal> {
        let observe = params["observe"].as_bool().unwrap_or(false);
        let size = (
            params["cols"]
                .as_u64()
                .and_then(|cols| u16::try_from(cols).ok()),
            params["rows"]
                .as_u64()
                .and_then(|rows| u16::try_from(rows).ok()),
        );
        let term = self.term(params)?;
        if !observe && let (Some(cols @ 1..), Some(rows @ 1..)) = size {
            term.cols = cols;
            term.rows = rows;
        }
        let record = term.record();
        let address = term.address.clone();
        let channel = caller.open();
        self.sinks.push(Sink {
            conn: caller.conn,
            channel,
            out: caller.out.clone(),
            terminal: Some(address),
            credit: INITIAL_CREDIT,
            pending_repaint: false,
            missed_terminals: BTreeSet::new(),
        });
        Ok(json!({"channel": channel, "terminal": record}))
    }

    /// The first paint of a stream just opened, sent after its answer.
    pub(crate) fn first_paint(&mut self, conn: u64, channel: u32) {
        let Some(sink) = self
            .sinks
            .iter()
            .find(|sink| sink.conn == conn && sink.channel == channel)
        else {
            return;
        };
        let Some(address) = &sink.terminal else {
            return;
        };
        if let Some(term) = self.terms.iter().find(|term| &term.address == address) {
            let paint = term.paint();
            self.deliver(conn, channel, &paint);
        }
    }

    fn run(&mut self, params: &Value) -> Value {
        let argv: Vec<&str> = params["argv"]
            .as_array()
            .map(|argv| argv.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let cwd = params["cwd"].as_str().unwrap_or("~").to_owned();
        let address = self.address();
        let program = crate::scenario::program_for(&argv);
        let mut term = Term::new(&address, &cwd, &argv, program);
        term.name = params["name"].as_str().map(str::to_owned);
        if let Some(labels) = params["labels"].as_object() {
            for (key, value) in labels {
                if let Some(value) = value.as_str() {
                    term.labels.insert(key.clone(), value.to_owned());
                }
            }
        }
        let shown = if argv.is_empty() {
            "a shell".to_owned()
        } else {
            format!("`{}`", argv.join(" "))
        };
        self.journal.record(
            Effect::Run,
            &self.host,
            Some(&address),
            format!("Would have run {shown} in {cwd}"),
        );
        let record = term.record();
        self.terms.push(term);
        self.emit(&address, "created", record.clone());
        record
    }

    fn send(&mut self, params: &Value) -> Result<Value, Refusal> {
        let text = params["text"].as_str().unwrap_or_default().to_owned();
        let host = self.host.clone();
        let journal = self.journal.clone();
        let term = self.term(params)?;
        journal.record(
            Effect::Send,
            &host,
            Some(&term.address),
            format!("Would have sent {:?} to {}", text, term.title()),
        );
        term.turn += 1;
        let turn = term.turn;
        let address = term.address.clone();
        let (status, started) = match &mut term.program {
            Program::Agent(agent) => {
                let before = agent.status()["state"].clone();
                agent.restart(Some(text.trim()));
                (before, Some(true))
            }
            Program::Shell(shell) => {
                shell.typed.clear();
                (Value::Null, None)
            }
            Program::Chat(chat) => {
                let mut chat = crate::chat::lock(chat);
                let before = chat.status()["state"].clone();
                chat.prompt(text.trim());
                (before, Some(true))
            }
        };
        self.changed(&address, Changed::Status);
        Ok(json!({"turn": turn, "status": status, "started": started}))
    }

    fn kill(&mut self, params: &Value) -> Result<Value, Refusal> {
        let host = self.host.clone();
        let journal = self.journal.clone();
        let term = self.term(params)?;
        journal.record(
            Effect::Kill,
            &host,
            Some(&term.address),
            format!("Would have killed {}", term.title()),
        );
        term.finished = Some("killed".to_owned());
        let record = term.record();
        let address = term.address.clone();
        self.emit(&address, "finished", json!({"reason": "killed"}));
        self.sinks.retain(|sink| {
            let ends = sink.terminal.as_deref() == Some(address.as_str());
            if ends {
                let close = br#"{"reason":"killed"}"#;
                send(&sink.out, sink.channel, Kind::Close, close);
            }
            !ends
        });
        Ok(record)
    }

    fn label(&mut self, params: &Value) -> Result<Value, Refusal> {
        let host = self.host.clone();
        let journal = self.journal.clone();
        let term = self.term(params)?;
        if let Some(labels) = params["labels"].as_object() {
            for (key, value) in labels {
                match value.as_str() {
                    Some("") | None => term.labels.remove(key),
                    Some(value) => term.labels.insert(key.clone(), value.to_owned()),
                };
            }
        }
        journal.record(
            Effect::Label,
            &host,
            Some(&term.address),
            format!("Would have labelled {} {}", term.title(), params["labels"]),
        );
        let record = term.record();
        let address = term.address.clone();
        let labels = record["labels"].clone();
        self.emit(
            &address,
            "labels",
            json!({"labels": labels, "record": record}),
        );
        Ok(record)
    }

    fn doc_set(&mut self, params: &Value) -> Result<Value, Refusal> {
        let name = params["name"].as_str().unwrap_or_default().to_owned();
        let asked = params["version"].as_u64().unwrap_or(0);
        let current = self.docs.get(&name).map_or(0, |(_, version)| *version);
        if asked != current {
            return Err(Refusal::new("conflict", "the document changed"));
        }
        let version = current + 1;
        self.docs
            .insert(name.clone(), (params["value"].clone(), version));
        self.journal.record(
            Effect::Layout,
            &self.host,
            None,
            format!("Would have saved {name} at version {version}"),
        );
        self.seq += 1;
        let line = json!({"jsonrpc": "2.0", "method": "event", "params": {
            "type": "doc", "seq": self.seq, "data": {"name": name, "version": version}}});
        self.broadcast(&line, None);
        Ok(json!({"version": version}))
    }

    /// Keys or pasted text a viewer typed into a terminal's stream.
    pub(crate) fn typed(&mut self, conn: u64, channel: u32, bytes: &[u8]) {
        let Some(address) = self
            .sinks
            .iter()
            .find(|sink| sink.conn == conn && sink.channel == channel)
            .and_then(|sink| sink.terminal.clone())
        else {
            return;
        };
        let Some(term) = self.terms.iter_mut().find(|term| term.address == address) else {
            return;
        };
        let text = String::from_utf8_lossy(bytes);
        self.journal.record(
            Effect::Keys,
            &self.host,
            Some(&address),
            format!("Would have typed {:?} into {}", text, term.title()),
        );
        let changed = match &mut term.program {
            Program::Shell(shell) => {
                for character in text.chars() {
                    match character {
                        '\r' | '\n' => shell.typed.clear(),
                        '\u{7f}' | '\u{8}' => drop(shell.typed.pop()),
                        character if !character.is_control() => shell.typed.push(character),
                        _ => {}
                    }
                }
                Changed::Screen
            }
            // Any key answers a permission prompt: the agent goes on.
            Program::Agent(agent) if agent.phase != script::Phase::Working => {
                agent.restart(None);
                Changed::Status
            }
            Program::Agent(_) | Program::Chat(_) => Changed::Nothing,
        };
        self.changed(&address, changed);
    }

    /// A viewer's new size for the terminal its stream shows.
    pub(crate) fn resized(&mut self, conn: u64, channel: u32, cols: u16, rows: u16) {
        let Some(address) = self
            .sinks
            .iter()
            .find(|sink| sink.conn == conn && sink.channel == channel)
            .and_then(|sink| sink.terminal.clone())
        else {
            return;
        };
        if let Some(term) = self.terms.iter_mut().find(|term| term.address == address)
            && (term.cols, term.rows) != (cols, rows)
            && cols > 0
            && rows > 0
        {
            term.cols = cols;
            term.rows = rows;
            self.emit(&address, "size", json!({"cols": cols, "rows": rows}));
            self.changed(&address, Changed::Screen);
        }
    }

    /// A stream the client closed; the core answers with a close of its own.
    pub(crate) fn closed(&mut self, conn: u64, channel: u32) {
        self.sinks.retain(|sink| {
            let ends = sink.conn == conn && sink.channel == channel;
            if ends {
                send(&sink.out, channel, Kind::Close, &[]);
            }
            !ends
        });
    }

    /// Forgets every stream of a connection that ended.
    pub(crate) fn hung_up(&mut self, conn: u64) {
        self.sinks.retain(|sink| sink.conn != conn);
    }

    /// One clock tick: every program moves along.
    pub(crate) fn tick(&mut self) {
        self.ticks = self.ticks.saturating_add(1);
        let mut changes = Vec::new();
        for term in &mut self.terms {
            if term.finished.is_some() {
                continue;
            }
            let changed = match &mut term.program {
                Program::Agent(agent) => agent.tick(),
                Program::Shell(shell) => shell.tick(),
                Program::Chat(chat) => crate::chat::lock(chat).tick(),
            };
            if changed != Changed::Nothing {
                changes.push((term.address.clone(), changed));
            }
        }
        for (address, changed) in changes {
            self.changed(&address, changed);
        }
    }

    /// Applies `words_per_tick` to every chat in this world.
    pub(crate) fn set_words_per_tick(&mut self, words: usize) {
        for term in &self.terms {
            if let Program::Chat(chat) = &term.program {
                crate::chat::lock(chat).set_words_per_tick(words);
            }
        }
    }

    /// Forces agents matching `target` (terminal address, app name, or `"all"`)
    /// into `state`, returning how many matched.
    pub(crate) fn set_agent_state(
        &mut self,
        target: &str,
        state: crate::spec::AgentState,
    ) -> usize {
        let mut matched = Vec::new();
        for term in &mut self.terms {
            if term.finished.is_some() {
                continue;
            }
            let app_match = match &term.program {
                Program::Agent(agent) => agent.app.eq_ignore_ascii_case(target),
                Program::Chat(chat) => crate::chat::lock(chat).app().eq_ignore_ascii_case(target),
                Program::Shell(_) => false,
            };
            let is_match = target == "all"
                || term.address.eq_ignore_ascii_case(target)
                || term
                    .name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(target))
                || term
                    .argv
                    .first()
                    .is_some_and(|cmd| cmd.eq_ignore_ascii_case(target))
                || app_match;
            if !is_match {
                continue;
            }
            match &mut term.program {
                Program::Agent(agent) => {
                    agent.set_state(state);
                    matched.push(term.address.clone());
                }
                Program::Chat(chat) => {
                    crate::chat::lock(chat).set_state(state);
                    matched.push(term.address.clone());
                }
                Program::Shell(_) => {}
            }
        }
        let count = matched.len();
        for address in matched {
            self.changed(&address, Changed::Status);
        }
        count
    }

    /// Replenishes byte credit on one stream and flushes any deferred repaint
    /// or `missed` notice.
    pub(crate) fn credit(&mut self, conn: u64, channel: u32, bytes: u32) {
        let mut repaint_terminal = None;
        let mut flush_missed = false;
        for sink in &mut self.sinks {
            if sink.conn == conn && sink.channel == channel {
                sink.credit = (sink.credit + i64::from(bytes)).min(MAX_CREDIT);
                if sink.pending_repaint && sink.credit > 0 {
                    sink.pending_repaint = false;
                    repaint_terminal = sink.terminal.clone();
                }
                if sink.terminal.is_none() && !sink.missed_terminals.is_empty() && sink.credit > 0 {
                    flush_missed = true;
                }
                break;
            }
        }
        if flush_missed {
            let notice_bytes = self.missed_notice_bytes();
            self.sinks.retain_mut(|sink| {
                if sink.conn != conn || sink.channel != channel {
                    return true;
                }
                if sink.credit < notice_bytes.len() as i64 {
                    return true;
                }
                match try_send(&sink.out, sink.channel, Kind::Data, &notice_bytes) {
                    SendStatus::Sent => {
                        sink.credit -= notice_bytes.len() as i64;
                        sink.missed_terminals.clear();
                        true
                    }
                    SendStatus::Full => true,
                    SendStatus::Disconnected => false,
                }
            });
        }
        if let Some(address) = repaint_terminal
            && let Some(paint) = self
                .terms
                .iter()
                .find(|t| t.address == address)
                .map(Term::paint)
        {
            self.deliver(conn, channel, &paint);
        }
    }

    fn missed_notice_bytes(&self) -> Vec<u8> {
        let terminals: Vec<Value> = self.terms.iter().map(Term::record).collect();
        let notice = json!({
            "jsonrpc": "2.0",
            "method": "missed",
            "params": { "seq": self.seq, "terminals": terminals }
        });
        let mut bytes = notice.to_string().into_bytes();
        bytes.push(b'\n');
        bytes
    }

    /// Snapshot of server runtime metrics for `sheprd demo stats`.
    pub(crate) fn stats(&self) -> crate::spec::ServerStats {
        let mut agents = 0;
        let mut chats = 0;
        for term in &self.terms {
            match &term.program {
                Program::Agent(_) => agents += 1,
                Program::Chat(_) => {
                    agents += 1;
                    chats += 1;
                }
                Program::Shell(_) => {}
            }
        }
        crate::spec::ServerStats {
            host: self.host.clone(),
            terminals: self.terms.len(),
            agents,
            chats,
            streams_in_flight: self.sinks.len(),
            ticks: self.ticks,
            events_sent: self.events_sent,
            events_missed: self.events_missed,
        }
    }

    /// Repaints a terminal's viewers and, for a new status, tells subscribers.
    fn changed(&mut self, address: &str, changed: Changed) {
        let Some(term) = self.terms.iter().find(|term| term.address == address) else {
            return;
        };
        if changed == Changed::Nothing {
            return;
        }
        let paint = term.paint();
        let status = match (&term.program, changed) {
            (Program::Agent(agent), Changed::Status) => Some((agent.status(), term.title())),
            (Program::Chat(chat), Changed::Status) => {
                // One lock at a time: the title reads the chat too.
                let status = crate::chat::lock(chat).status();
                Some((status, term.title()))
            }
            _ => None,
        };
        let viewers: Vec<(u64, u32)> = self
            .sinks
            .iter()
            .filter(|sink| sink.terminal.as_deref() == Some(address))
            .map(|sink| (sink.conn, sink.channel))
            .collect();
        for (conn, channel) in viewers {
            self.deliver(conn, channel, &paint);
        }
        if let Some((status, title)) = status {
            self.emit(
                address,
                "status",
                json!({"reported": true, "status": status}),
            );
            self.emit(address, "title", json!({"title": title}));
        }
    }

    /// Sends a terminal event to every subscriber.
    fn emit(&mut self, address: &str, kind: &str, data: Value) {
        self.seq += 1;
        let line = json!({"jsonrpc": "2.0", "method": "event", "params": {
            "type": kind, "terminal": address, "seq": self.seq, "data": data}});
        self.broadcast(&line, Some(address));
    }

    /// Keeps idle subscriptions alive.
    pub(crate) fn heartbeat(&mut self) {
        let line = json!({"jsonrpc": "2.0", "method": "heartbeat", "params": {"seq": self.seq}});
        self.broadcast(&line, None);
    }

    fn broadcast(&mut self, line: &Value, terminal: Option<&str>) {
        let mut bytes = line.to_string().into_bytes();
        bytes.push(b'\n');
        let any_missed = self
            .sinks
            .iter()
            .any(|sink| sink.terminal.is_none() && !sink.missed_terminals.is_empty());
        let notice_bytes = any_missed.then(|| self.missed_notice_bytes());
        let mut sent = 0u64;
        let mut missed = 0u64;
        self.sinks.retain_mut(|sink| {
            if sink.terminal.is_some() {
                return true;
            }
            if !sink.missed_terminals.is_empty()
                && let Some(notice_bytes) = &notice_bytes
            {
                if sink.credit < notice_bytes.len() as i64 {
                    if let Some(addr) = terminal {
                        sink.missed_terminals.insert(addr.to_owned());
                    }
                    missed += 1;
                    return true;
                }
                match try_send(&sink.out, sink.channel, Kind::Data, notice_bytes) {
                    SendStatus::Sent => {
                        sink.credit -= notice_bytes.len() as i64;
                        sink.missed_terminals.clear();
                    }
                    SendStatus::Full => {
                        if let Some(addr) = terminal {
                            sink.missed_terminals.insert(addr.to_owned());
                        }
                        missed += 1;
                        return true;
                    }
                    SendStatus::Disconnected => return false,
                }
            }
            if sink.credit < bytes.len() as i64 {
                if let Some(addr) = terminal {
                    sink.missed_terminals.insert(addr.to_owned());
                }
                missed += 1;
                return true;
            }
            match try_send(&sink.out, sink.channel, Kind::Data, &bytes) {
                SendStatus::Sent => {
                    sink.credit -= bytes.len() as i64;
                    sent += 1;
                    true
                }
                SendStatus::Full => {
                    if let Some(addr) = terminal {
                        sink.missed_terminals.insert(addr.to_owned());
                    }
                    missed += 1;
                    true
                }
                SendStatus::Disconnected => false,
            }
        });
        self.events_sent = self.events_sent.saturating_add(sent);
        self.events_missed = self.events_missed.saturating_add(missed);
    }

    fn deliver(&mut self, conn: u64, channel: u32, bytes: &[u8]) {
        self.sinks.retain_mut(|sink| {
            if sink.conn != conn || sink.channel != channel {
                return true;
            }
            if sink.credit < bytes.len() as i64 {
                sink.pending_repaint = true;
                return true;
            }
            match try_send(&sink.out, channel, Kind::Data, bytes) {
                SendStatus::Sent => {
                    sink.credit -= bytes.len() as i64;
                    sink.pending_repaint = false;
                    true
                }
                SendStatus::Full => {
                    sink.pending_repaint = true;
                    true
                }
                SendStatus::Disconnected => false,
            }
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SendStatus {
    Sent,
    Full,
    Disconnected,
}

fn try_send(out: &Outbox, channel: u32, kind: Kind, payload: &[u8]) -> SendStatus {
    let Ok(frame) = frame::encode(channel, kind, payload) else {
        return SendStatus::Sent;
    };
    match out.try_send(frame) {
        Ok(()) => SendStatus::Sent,
        Err(TrySendError::Full(_)) => SendStatus::Full,
        Err(TrySendError::Disconnected(_)) => SendStatus::Disconnected,
    }
}

/// Queues a frame; false once the connection is gone.
pub(crate) fn send(out: &Outbox, channel: u32, kind: Kind, payload: &[u8]) -> bool {
    !matches!(
        try_send(out, channel, kind, payload),
        SendStatus::Disconnected
    )
}
