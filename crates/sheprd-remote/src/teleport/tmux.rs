//! tmux terminals in a teleported workspace. The app keeps their tabs, as it
//! does Herdr 2's, and each terminal is a session on the host's dedicated
//! `tmux -L sheprd` server. tmux names only a pane's program, so what runs in
//! one is read from the process table; Claude Code's own record of its
//! process names its session and says whether it is idle.

use super::{
    core::{self, Discovered, Foreground, Status, Terminal},
    error::{Error, Result, Step},
    host::Host,
    launch::AgentKind,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sheprd_chat_protocol::TOKEN;
use sheprd_client::{ScriptLimits, shell_quote};
use std::{collections::HashMap, sync::atomic::AtomicBool, time::Duration};

/// How long past a handoff's own timeout its script may stay quiet.
const PROMPT_GRACE: Duration = Duration::from_secs(30);

/// Seconds a handoff note must stay the same size to count as written.
const NOTE_SETTLED: u32 = 3;

/// The host's Sheprd tmux server, as the tmux adapter addresses it.
const TMUX_CLI: &str = "tmux_cli() ( unset TMUX; exec tmux -u -L sheprd -f /dev/null \"$@\" )\n";

/// Each of `terminals` as its host's tmux server and process table report
/// it. One tmux no longer knows is left out, and its pane becomes an idle
/// shell; any other failure fails the review, so a running program is never
/// taken for one.
pub(super) fn terminals(
    host: &Host,
    terminals: &[String],
    cancelled: &AtomicBool,
) -> Result<HashMap<String, Terminal>> {
    if terminals.is_empty() {
        return Ok(HashMap::new());
    }
    let mut body = TMUX_CLI.to_owned();
    for id in terminals {
        body.push_str(&format!(
            r#"printf '\036%s\n' {id}
if out=$(tmux_cli display-message -p -t {target} '#{{pane_pid}}|#{{pane_current_path}}' 2>&1); then
printf '%s\n' "$out"
fg=$(ps -o tpgid= -p "${{out%%|*}}" 2>/dev/null | tr -d ' ' || :)
printf '%s\n' "$fg"
case "$fg" in ''|*[!0-9]*|0) ;; *)
if [ -r "/proc/$fg/cmdline" ] && command -v od >/dev/null 2>&1; then printf 'hex\n'; od -An -v -tx1 < "/proc/$fg/cmdline" || :; printf '\n'
else printf 'ps\n'; ps -o args= -p "$fg" 2>/dev/null || :; fi;;
esac
else
case "$out" in *"can't find"*|*"no server running"*|*"error connecting"*) ;; *) printf '%s\n' "$out" >&2; exit 1;; esac
fi
"#,
            id = shell_quote(id),
            target = shell_quote(&format!("={id}:")),
        ));
    }
    let output = host.query(Step::Review, &body, &[], cancelled)?;
    let mut found = parse_terminals(&String::from_utf8_lossy(&output))?;
    if host.is_local() {
        whole_arguments(&mut found);
    }
    chat_endpoints(host, &mut found, cancelled)?;
    Ok(found)
}

/// Labels each terminal running a chat with the endpoint the chat reported
/// to its tmux session, as herdr-core labels its own.
fn chat_endpoints(
    host: &Host,
    terminals: &mut HashMap<String, Terminal>,
    cancelled: &AtomicBool,
) -> Result<()> {
    let mut body = String::new();
    for (id, terminal) in &*terminals {
        let program = terminal
            .foreground
            .as_ref()
            .and_then(|front| front.argv.first()?.rsplit('/').next());
        if matches!(program, Some("sheprd-acp" | "herdr-acp")) {
            body.push_str(&format!(
                "printf '%s ' {id}\ntmux_cli display-message -p -t {target} '#{{SHEPRD_TMUX_REPORT}}' 2>/dev/null || echo\n",
                id = shell_quote(id),
                target = shell_quote(&format!("={id}:")),
            ));
        }
    }
    if body.is_empty() {
        return Ok(());
    }
    let output = host.query(Step::Review, &format!("{TMUX_CLI}{body}"), &[], cancelled)?;
    for line in String::from_utf8_lossy(&output).lines() {
        if let Some((id, report)) = line.split_once(' ')
            && let Some(terminal) = terminals.get_mut(id)
            && let Some(endpoint) = reported_endpoint(report.trim())
        {
            terminal.labels.insert(TOKEN.to_owned(), endpoint);
        }
    }
    Ok(())
}

/// The endpoint in a chat's report, as `sheprd_tmux` encodes it.
fn reported_endpoint(report: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Report {
        endpoint: Option<String>,
    }
    let bytes = URL_SAFE_NO_PAD.decode(report).ok()?;
    serde_json::from_slice::<Report>(&bytes).ok()?.endpoint
}

/// On this computer, each joined foreground's arguments as the OS keeps
/// them, each whole, where `/proc` is absent (macOS). A process that is
/// gone keeps its joined arguments.
fn whole_arguments(terminals: &mut HashMap<String, Terminal>) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let joined: Vec<Pid> = terminals
        .values()
        .filter_map(|terminal| terminal.foreground.as_ref())
        .filter(|front| front.joined)
        .filter_map(|front| front.pid.map(Pid::from_u32))
        .collect();
    if joined.is_empty() {
        return;
    }
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&joined),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    for front in terminals
        .values_mut()
        .filter_map(|terminal| terminal.foreground.as_mut())
        .filter(|front| front.joined)
    {
        let Some(process) = front.pid.and_then(|pid| system.process(Pid::from_u32(pid))) else {
            continue;
        };
        let argv: Vec<String> = process
            .cmd()
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        if !argv.is_empty() {
            front.argv = argv;
            front.joined = false;
        }
    }
}

/// One section per terminal: its ID, then, when tmux knows it, its shell's
/// PID and folder, the foreground process group, and that process's
/// arguments, hex-encoded NUL-separated bytes from `/proc` or space-separated
/// from `ps`.
fn parse_terminals(output: &str) -> Result<HashMap<String, Terminal>> {
    let mut found = HashMap::new();
    for section in output.split('\u{1e}').filter(|section| !section.is_empty()) {
        let mut lines = section.splitn(5, '\n');
        let id = lines.next().unwrap_or_default();
        let Some((pid, cwd)) = lines.next().and_then(|info| info.split_once('|')) else {
            continue;
        };
        let pid = pid.trim().parse::<u32>().map_err(|_| unreadable())?;
        let cwd = (!cwd.is_empty()).then(|| cwd.to_owned());
        let leader = lines
            .next()
            .and_then(|fg| fg.trim().parse::<u32>().ok())
            .filter(|leader| *leader > 0)
            .ok_or_else(unreadable)?;
        let (argv, joined): (Vec<String>, bool) = match (lines.next(), lines.next()) {
            (Some("hex"), Some(args)) => (parse_hex_cmdline(args)?, false),
            (Some("ps"), Some(args)) => {
                (args.split_whitespace().map(str::to_owned).collect(), true)
            }
            _ => (Vec::new(), false),
        };
        // A foreground program whose arguments could not be read is not
        // an idle shell; only the shell itself may be.
        if leader != pid && argv.is_empty() {
            return Err(unreadable());
        }
        let app = argv.first().and_then(|program| {
            let name = program.rsplit('/').next().unwrap_or(program);
            AgentKind::identify(None, name, &argv).map(|agent| agent.name().to_owned())
        });
        let terminal = Terminal {
            cwd: cwd.clone(),
            foreground: Some(Foreground {
                argv,
                cwd,
                pid: Some(leader),
                joined,
            }),
            labels: HashMap::new(),
            pid: Some(pid),
            state: None,
            status: app.map(|app| Status {
                app: Some(app),
                state: None,
            }),
        };
        found.insert(id.to_owned(), terminal);
    }
    Ok(found)
}

/// Decodes hex-encoded `/proc/<pid>/cmdline` bytes (from `od -An -tx1`) into
/// exact NUL-separated arguments, preserving empty arguments and arbitrary
/// control bytes (including `\u{1e}` and `\u{1f}`).
fn parse_hex_cmdline(text: &str) -> Result<Vec<String>> {
    let mut bytes = Vec::new();
    let mut high: Option<u8> = None;
    for b in text.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return Err(unreadable()),
        };
        match high.take() {
            None => high = Some(nibble),
            Some(hi) => bytes.push((hi << 4) | nibble),
        }
    }
    if high.is_some() {
        return Err(unreadable());
    }
    let body = bytes.strip_suffix(&[0]).unwrap_or(&bytes);
    if body.is_empty() {
        return Ok(Vec::new());
    }
    Ok(body
        .split(|b| *b == 0)
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect())
}

fn unreadable() -> Error {
    Error::Decode {
        step: Step::Review,
        source: serde::de::Error::custom("a tmux pane's program could not be read"),
    }
}

/// The sessions of the Claude Code agents in `terminals`, from Claude
/// Code's record of each process, which also tells whether it is idle:
/// tmux reports no agent state of its own. Other agents report nothing in
/// tmux, so they hand off rather than resume.
pub(super) fn sessions(
    host: &Host,
    terminals: &mut HashMap<String, Terminal>,
    cancelled: &AtomicBool,
) -> Result<Discovered> {
    let processes = core::claude_processes(terminals);
    let records = core::claude_records(host, &processes, cancelled)?;
    let mut found = Discovered::default();
    for (id, (session, state)) in records {
        if let Some(status) = terminals.get_mut(&id).and_then(|t| t.status.as_mut()) {
            status.state = state;
        }
        found.sessions.insert(id, session);
    }
    Ok(found)
}

/// Ask the agent in `terminal` for a handoff note at `note`, then wait at
/// most `timeout` for it: tmux cannot tell when an agent's turn ends, so the
/// note counts as written once it has stayed the same size a few seconds.
pub(super) fn prompt(
    host: &Host,
    terminal: &str,
    prompt: &str,
    note: &str,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<()> {
    // An earlier move's note must not pass for this one's.
    host.query(
        Step::Handoff,
        &format!("rm -f -- {}\n", shell_quote(note)),
        &[],
        cancelled,
    )?;
    type_line(host, terminal, prompt, Step::Handoff)?;
    let wait = format!(
        r#"f={note}
end=$(( $(date +%s) + {timeout} )); last=-1; same=0
while :; do
if [ -s "$f" ]; then size=$(wc -c < "$f" | tr -d ' ')
if [ "$size" = "$last" ]; then same=$((same + 1)); [ "$same" -lt {NOTE_SETTLED} ] || exit 0; else same=0; last=$size; fi
fi
[ "$(date +%s)" -lt "$end" ] || {{ echo "no handoff note after {timeout} seconds" >&2; exit 124; }}
sleep 1
done
"#,
        note = shell_quote(note),
        timeout = timeout.as_secs(),
    );
    let limits = ScriptLimits {
        output: Host::QUERY_OUTPUT,
        idle: timeout + PROMPT_GRACE,
    };
    host.run(
        Step::Handoff,
        &wait,
        &[][..],
        std::io::sink(),
        limits,
        cancelled,
    )
    .map(drop)
}

/// Whether `host` runs tmux, and this build can drive it.
pub(super) fn available(host: &Host, cancelled: &AtomicBool) -> Result<bool> {
    if !cfg!(feature = "tmux") {
        return Ok(false);
    }
    let output = host.query(
        Step::Review,
        "if command -v tmux >/dev/null 2>&1; then echo yes; fi\n",
        &[],
        cancelled,
    )?;
    Ok(output.trim_ascii() == b"yes")
}

#[cfg(feature = "tmux")]
mod driven {
    use super::*;
    use sheprd_backend::{Backend, Spawn, TerminalId};

    fn failed(step: Step) -> impl FnOnce(sheprd_tmux::Error) -> Error {
        move |error| match error {
            sheprd_tmux::Error::Command(sheprd_client::Error::ScriptCancelled) => Error::Cancelled,
            error => Error::Tmux {
                step,
                source: Box::new(error),
            },
        }
    }

    fn id(terminal: &str, step: Step) -> Result<TerminalId> {
        TerminalId::new(terminal).map_err(|error| failed(step)(error.into()))
    }

    /// Starts an idle shell on `host`'s tmux server, in `cwd`, as the app's
    /// own new tab does, and returns its terminal ID.
    pub(in crate::teleport) fn start_shell(host: &Host, cwd: &str) -> Result<String> {
        let spawn = Spawn {
            cwd: Some(cwd.into()),
            ..Spawn::default()
        };
        let info = host.tmux().spawn(&spawn).map_err(failed(Step::Tabs))?;
        Ok(info.id.as_str().to_owned())
    }

    /// Types `line` into `terminal` and presses Enter. The line is pasted
    /// whole, so none of it reads as a key name.
    pub(in crate::teleport) fn type_line(
        host: &Host,
        terminal: &str,
        line: &str,
        step: Step,
    ) -> Result<()> {
        let tmux = host.tmux();
        let id = id(terminal, step)?;
        tmux.paste(&id, line).map_err(failed(step))?;
        tmux.send_keys(&id, &["Enter".to_owned()])
            .map_err(failed(step))
    }

    /// Ends `terminals`; one already gone counts as ended.
    pub(in crate::teleport) fn stop(host: &Host, terminals: &[String]) -> Result<()> {
        let tmux = host.tmux();
        for terminal in terminals {
            tmux.kill(&id(terminal, Step::Retire)?)
                .map_err(failed(Step::Retire))?;
        }
        Ok(())
    }
}

#[cfg(not(feature = "tmux"))]
mod driven {
    use super::*;

    fn unsupported(step: Step) -> Error {
        Error::Tmux {
            step,
            source: "tmux is not part of this build".into(),
        }
    }

    pub(in crate::teleport) fn start_shell(_: &Host, _: &str) -> Result<String> {
        Err(unsupported(Step::Tabs))
    }

    pub(in crate::teleport) fn type_line(_: &Host, _: &str, _: &str, step: Step) -> Result<()> {
        Err(unsupported(step))
    }

    pub(in crate::teleport) fn stop(_: &Host, terminals: &[String]) -> Result<()> {
        if terminals.is_empty() {
            return Ok(());
        }
        Err(unsupported(Step::Retire))
    }
}

pub(super) use driven::{start_shell, stop, type_line};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(super) mod tests;
