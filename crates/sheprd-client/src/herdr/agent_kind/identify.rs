//! Which agent a terminal runs when no Herdr 1 integration says so, as on
//! herdr-core: first the name the program reports for itself (OSC 7501's
//! `app`), then the process in front. Names follow Herdr's own lookup
//! (`detect::lookup_agent`), so both generations agree on what an agent is.

use super::AgentKind;
use sheprd_chat_protocol::PiProgram;

/// Runtimes that run an agent's script rather than being one.
const RUNTIMES: &[&str] = &["bun", "deno", "node", "nodejs"];
/// Runtime options whose value is the next argument, not the script.
const VALUED: &[&str] = &[
    "-r",
    "--require",
    "--import",
    "--loader",
    "--experimental-loader",
    "--env-file",
    "--title",
    "--inspect-port",
    "--conditions",
    "-C",
    "--preload",
    "--config",
];
/// Options after which the runtime runs code from the command line, so no
/// script follows.
const INLINE: &[&str] = &["-e", "--eval", "-p", "--print"];
/// Packages whose entry point is not named after the agent, such as
/// Claude Code's `cli.js`, found by their folder.
const PACKAGES: &[(&str, AgentKind)] = &[
    ("@anthropic-ai/claude-code", AgentKind::Claude),
    ("@github/copilot", AgentKind::Copilot),
    ("@letta-ai/letta-code", AgentKind::Letta),
    ("@openai/codex", AgentKind::Codex),
    ("@qwen-code/qwen-code", AgentKind::Qwen),
    ("mastracode", AgentKind::Mastracode),
    ("opencode-ai", AgentKind::Opencode),
];

impl AgentKind {
    /// The agent behind `name`: a reported app such as `claude-code`, or a
    /// program such as `/usr/local/bin/cursor-agent` or `codex.exe`.
    pub fn lookup(name: &str) -> Option<Self> {
        use moonkit_agents::Agent;
        let stem = base(name);
        if let Some(agent) = Agent::sheprd_reporter(stem) {
            return Some(match agent {
                Agent::Claude => Self::Claude,
                Agent::Codex => Self::Codex,
                Agent::Omp => Self::Omp,
                Agent::Opencode => Self::Opencode,
                Agent::Pi => Self::Pi,
                Agent::Copilot => Self::Copilot,
                Agent::Kimi => Self::Kimi,
                Agent::Antigravity => Self::Antigravity,
                _ => return None,
            });
        }
        Some(match stem.to_ascii_lowercase().as_str() {
            "devin" | "devin-cli" => Self::Devin,
            "droid" => Self::Droid,
            "mastracode" | "mastra-code" => Self::Mastracode,
            "hermes" | "hermes-agent" => Self::Hermes,
            "qodercli" | "qoderclicn" | "qoder" | "qodercn" => Self::Qodercli,
            "qwen" | "qwen-code" => Self::Qwen,
            "kilo" | "kilo-code" => Self::Kilo,
            "cursor" | "cursor-agent" => Self::Cursor,
            "grok" | "grok-build" => Self::Grok,
            "letta" | "letta-code" => Self::Letta,
            _ => return None,
        })
    }

    /// The agent a terminal runs: the one its program reports being, else
    /// the one its foreground process is, looking past a runtime such as
    /// `node` to the script it runs. Shells and other programs are none.
    pub fn identify(reporter: Option<&str>, name: &str, argv: &[String]) -> Option<Self> {
        if let Some(kind) = reporter.and_then(Self::lookup) {
            return Some(kind);
        }
        let program = argv.first().map_or(name, String::as_str);
        if let Some(kind) = Self::lookup(program).or_else(|| Self::lookup(name)) {
            return Some(kind);
        }
        let script = runtime_script(argv)?;
        package(script).or_else(|| Self::lookup(script))
    }

    /// Whether the process `name` with `argv` is this agent started as
    /// `program`. Every pi build is Pi, so for Pi the build must match too:
    /// another one in the same terminal is someone else's.
    pub fn is_process(self, program: &str, name: &str, argv: &[String]) -> bool {
        if Self::identify(None, name, argv) != Some(self) {
            return false;
        }
        self != Self::Pi
            || self
                .pi_program(argv)
                .or_else(|| PiProgram::from_name(base(name)))
                == PiProgram::from_name(base(program))
    }
}

/// Whether `argv` runs the program named `program`: itself, the script a
/// runtime such as `node` runs, or the next argument of another wrapper,
/// such as `sh /usr/local/bin/claude`. Folders and extensions do not count.
pub fn runs_program(argv: &[String], program: &str) -> bool {
    programs(argv).any(|name| name == program)
}

/// The names of what `argv` may run, the program itself first.
pub(super) fn programs(argv: &[String]) -> impl Iterator<Item = &str> {
    let wrapped = runtime_script(argv).or_else(|| {
        argv.get(1)
            .map(String::as_str)
            .filter(|arg| !arg.starts_with('-'))
    });
    argv.first()
        .map(String::as_str)
        .into_iter()
        .chain(wrapped)
        .map(base)
}

/// The script `argv` runs when its program is a runtime.
fn runtime_script(argv: &[String]) -> Option<&str> {
    let runtime = base(argv.first()?).to_ascii_lowercase();
    if !RUNTIMES.contains(&runtime.as_str()) {
        return None;
    }
    // `bun run x.js` and `deno run x.js`; to Node, `run` is a script.
    script(argv, !matches!(runtime.as_str(), "node" | "nodejs"))
}

/// The script a runtime's command line runs: the first argument that is
/// neither an option nor an option's value, past a leading `run` when the
/// runtime takes `subcommand`s.
fn script(argv: &[String], subcommand: bool) -> Option<&str> {
    let mut args = argv.iter().skip(1);
    let mut first = true;
    while let Some(arg) = args.next() {
        if !arg.starts_with('-') {
            if subcommand && first && arg == "run" {
                first = false;
                continue;
            }
            return Some(arg);
        }
        if INLINE.contains(&arg.as_str()) {
            return None;
        }
        if VALUED.contains(&arg.as_str()) {
            args.next();
        }
    }
    None
}

/// The agent whose package folder holds `script`.
fn package(script: &str) -> Option<AgentKind> {
    let script = script.replace('\\', "/");
    PACKAGES
        .iter()
        .find(|(folder, _)| script.contains(&format!("/node_modules/{folder}/")))
        .map(|(_, kind)| *kind)
}

/// A program's name without its folder, a login shell's leading dash, or a
/// Windows or script extension.
fn base(name: &str) -> &str {
    let name = name.trim();
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let name = name.trim_start_matches('-');
    [".exe", ".cmd", ".js", ".mjs", ".cjs"]
        .iter()
        .find_map(|extension| {
            let cut = name.len().checked_sub(extension.len())?;
            name.get(cut..)
                .filter(|tail| tail.eq_ignore_ascii_case(extension))
                .and_then(|_| name.get(..cut))
        })
        .unwrap_or(name)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
