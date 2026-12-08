//! `demo`: start, find, stop, control, and read demos, the second app with
//! made-up projects and agents (`docs/demo-mode-plan.md`), and pair a phone
//! with one.
use super::{Args, CliError, unknown};
use crate::demo::phone::{Reach, Target};
use std::path::PathBuf;

/// The most journal entries `demo journal` prints.
pub const MAX_JOURNAL: usize = 10_000;
const DEFAULT_JOURNAL: usize = 50;

/// Individual overrides supplied to `sheprd demo reset`, applied onto the
/// previous demo profile's saved [`sheprd_demo::LaunchOptions`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DemoResetOverrides {
    pub preset: Option<sheprd_demo::Preset>,
    pub scenario: Option<String>,
    pub seed: Option<u64>,
    pub hosts: Option<usize>,
    pub agents: Option<usize>,
    pub tps: Option<u32>,
    pub clock: Option<sheprd_demo::ClockMode>,
    pub bare: Option<bool>,
}

impl DemoResetOverrides {
    pub fn apply(&self, base: &mut sheprd_demo::LaunchOptions) {
        if let Some(preset) = self.preset {
            base.preset = preset;
        }
        if let Some(scenario) = &self.scenario {
            base.scenario = Some(scenario.clone());
        }
        if let Some(seed) = self.seed {
            base.seed = seed;
            base.seed_explicit = true;
        }
        if let Some(hosts) = self.hosts {
            base.hosts = Some(hosts);
        }
        if let Some(agents) = self.agents {
            base.agents = Some(agents);
        }
        if let Some(tps) = self.tps {
            base.tps = Some(tps);
        }
        if let Some(clock) = self.clock {
            base.clock = clock;
        }
        if let Some(bare) = self.bare {
            base.bare = bare;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoCommand {
    /// Start a demo with `options` in a new (or explicit `--profile`) folder,
    /// showing on phones as `phone` says.
    Start {
        options: sheprd_demo::LaunchOptions,
        phone: Option<Reach>,
        profile: Option<PathBuf>,
    },
    /// Every demo profile and whether a demo runs in it.
    Status,
    /// Ask every running demo to quit.
    Stop,
    /// Stop every running demo and start a fresh one, inheriting options from
    /// the newest demo and applying only explicitly given `overrides`.
    Reset {
        overrides: DemoResetOverrides,
        phone: Option<Reach>,
        profile: Option<PathBuf>,
    },
    /// The newest demo's last `lines` journal entries: what its requests
    /// would have done. With `follow`, streams new lines as they arrive.
    Journal {
        lines: usize,
        follow: bool,
        kind: Option<sheprd_demo::Effect>,
    },
    /// A pairing link for the newest demo that shows on phones, approved
    /// once the phone at `target` claims it.
    Pair { target: Target },
    /// Advance a manual-clock (or running) demo by `steps` ticks.
    Tick { steps: u32 },
    /// Force agents matching `agent` into `state` (`working|blocked|done|idle|failed`).
    Set {
        agent: String,
        state: sheprd_demo::AgentState,
    },
    /// Print runtime stats for the newest running demo.
    Stats,
}

pub(super) fn demo(args: &mut Args) -> Result<DemoCommand, CliError> {
    let lines = args.number("--lines", 1..=MAX_JOURNAL)?;
    let follow = args.flag("--follow");
    let kind = match args.text_option("--kind")? {
        Some(name) => Some(
            sheprd_demo::Effect::parse(&name).ok_or(CliError::InvalidValue("--kind <effect>"))?,
        ),
        None => None,
    };
    let preset = match args.text_option("--preset")? {
        Some(name) => Some(
            sheprd_demo::Preset::parse(&name).ok_or(CliError::InvalidValue(
                "--preset starter|team|warrior|stress",
            ))?,
        ),
        None => None,
    };
    let scenario = args.text_option("--scenario")?;
    let seed = args.number("--seed", 0..=u64::MAX)?;
    let hosts = args.number("--hosts", 1..=32)?;
    let agents = args.number("--agents", 1..=500)?;
    let tps = args.number("--tps", 1..=2000)?;
    let clock = match args.text_option("--clock")? {
        Some(name) => Some(
            sheprd_demo::ClockMode::parse(&name)
                .ok_or(CliError::InvalidValue("--clock auto|manual"))?,
        ),
        None => None,
    };
    let bare = args.flag("--bare");
    let profile = args.text_option("--profile")?.map(PathBuf::from);
    let lan = args.flag("--lan");
    let phone = match (args.flag("--phone") || lan, lan) {
        (false, _) => None,
        (true, false) => Some(Reach::ThisComputer),
        (true, true) => Some(Reach::Network),
    };
    let targets = [
        (args.flag("--simulator"), Target::Simulator),
        (args.flag("--emulator"), Target::Emulator),
        (args.flag("--device"), Target::Device),
    ];
    let mut named = targets
        .iter()
        .filter(|(given, _)| *given)
        .map(|(_, target)| *target);
    let target = named.next();
    if named.next().is_some() {
        return Err(CliError::InvalidValue(
            "one of --simulator, --emulator, or --device",
        ));
    }
    let has_launch_flags = preset.is_some()
        || scenario.is_some()
        || seed.is_some()
        || hosts.is_some()
        || agents.is_some()
        || tps.is_some()
        || clock.is_some()
        || bare
        || profile.is_some()
        || phone.is_some();

    let Some(verb) = args.verb() else {
        if has_launch_flags || lines.is_some() || follow || kind.is_some() || target.is_some() {
            return Err(CliError::InvalidValue(
                "options require a demo subcommand (start, reset, journal, pair, tick, set, stats)",
            ));
        }
        return Ok(DemoCommand::Status);
    };

    let build_options = || sheprd_demo::LaunchOptions {
        preset: preset.unwrap_or_default(),
        scenario: scenario.clone(),
        seed: seed.unwrap_or(sheprd_demo::spec::DEFAULT_SEED),
        seed_explicit: seed.is_some(),
        hosts: hosts.map(|n| n as usize),
        agents: agents.map(|n| n as usize),
        tps: tps.map(|n| n as u32),
        clock: clock.unwrap_or_default(),
        bare,
    };

    let command = match verb.to_str() {
        Some("start") => DemoCommand::Start {
            options: build_options(),
            phone,
            profile: profile.clone(),
        },
        Some("status") => DemoCommand::Status,
        Some("stop") => DemoCommand::Stop,
        Some("reset") => DemoCommand::Reset {
            overrides: DemoResetOverrides {
                preset,
                scenario: scenario.clone(),
                seed,
                hosts: hosts.map(|n| n as usize),
                agents: agents.map(|n| n as usize),
                tps: tps.map(|n| n as u32),
                clock,
                bare: bare.then_some(true),
            },
            phone,
            profile: profile.clone(),
        },
        Some("journal") => DemoCommand::Journal {
            lines: lines.unwrap_or(DEFAULT_JOURNAL),
            follow,
            kind,
        },
        Some("pair") => DemoCommand::Pair {
            target: target.unwrap_or(Target::Simulator),
        },
        Some("tick") => {
            let steps = match args.optional_text()? {
                Some(raw) => {
                    let parsed: u32 = raw
                        .parse()
                        .map_err(|_| CliError::InvalidValue("tick steps must be 1..=10000"))?;
                    if parsed == 0 || parsed > crate::demo::MAX_TICK_STEPS {
                        return Err(CliError::InvalidValue("tick steps must be 1..=10000"));
                    }
                    parsed
                }
                None => 1,
            };
            DemoCommand::Tick { steps }
        }
        Some("set") => {
            let agent = args.required_text("AGENT")?;
            let raw_state = args.required_text("STATE")?;
            let state = sheprd_demo::AgentState::parse(&raw_state)
                .ok_or(CliError::InvalidValue("working|blocked|done|idle|failed"))?;
            DemoCommand::Set { agent, state }
        }
        Some("stats") => DemoCommand::Stats,
        _ => return Err(unknown("demo", verb)),
    };

    let starts = matches!(
        command,
        DemoCommand::Start { .. } | DemoCommand::Reset { .. }
    );
    if (lines.is_some() || follow || kind.is_some())
        && !matches!(command, DemoCommand::Journal { .. })
    {
        return Err(CliError::InvalidValue(
            "--lines, --follow, and --kind go with demo journal",
        ));
    }
    if has_launch_flags && !starts {
        return Err(CliError::InvalidValue(
            "--preset, --scenario, --seed, --hosts, --agents, --tps, --clock, --bare, --profile, --phone, and --lan go with demo start and demo reset",
        ));
    }
    if target.is_some() && !matches!(command, DemoCommand::Pair { .. }) {
        return Err(CliError::InvalidValue(
            "--simulator, --emulator, and --device go with demo pair",
        ));
    }
    Ok(command)
}
