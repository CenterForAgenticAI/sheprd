//! What each firewall's configuration says, from its text alone.

/// Whether ufw is on and refuses what no rule allows, from `ufw.conf` and
/// `/etc/default/ufw`.
pub(super) fn ufw(conf: &str, defaults: &str) -> bool {
    let value = |text: &str, key: &str| {
        text.lines()
            .filter_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))
            .next_back()
            .map(|value| value.trim().trim_matches(['"', '\'']).to_ascii_lowercase())
    };
    value(conf, "ENABLED").is_some_and(|on| on == "yes")
        && value(defaults, "DEFAULT_INPUT_POLICY").is_none_or(|policy| policy != "accept")
}

/// Whether an nftables file drops input by default and no rule names `port`.
pub(super) fn nftables(text: &str, port: u16) -> bool {
    let text = uncommented(text);
    let drops = text.split("chain ").skip(1).any(|chain| {
        // The hook and policy come before the chain's first rule.
        let chain: Vec<_> = chain.split_whitespace().collect();
        let has = |words: &[&str]| chain.windows(words.len()).any(|found| found == words);
        has(&["hook", "input"]) && (has(&["policy", "drop;"]) || has(&["policy", "drop"]))
    });
    drops && !names(&text, port)
}

/// Whether an `iptables-save` file drops input by default and no rule names
/// `port`.
pub(super) fn iptables(text: &str, port: u16) -> bool {
    let text = uncommented(text);
    text.lines()
        .any(|line| line.trim().starts_with(":INPUT DROP"))
        && !names(&text, port)
}

fn uncommented(text: &str) -> String {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether a `dport` match, a port, range, list, or set, covers `port`.
fn names(text: &str, port: u16) -> bool {
    text.split("dport").skip(1).any(|rest| {
        let rest = rest.trim_start_matches('s').trim_start();
        let ports = match rest.strip_prefix('{') {
            Some(set) => set.split('}').next(),
            None => rest.split_whitespace().next(),
        };
        ports.is_some_and(|ports| ports.split(',').any(|ports| covers(ports, port)))
    })
}

/// Whether `ports`, one port or a range, holds `port`.
fn covers(ports: &str, port: u16) -> bool {
    let ports = ports.trim().trim_end_matches(';');
    let (start, end) = ports.split_once(['-', ':']).unwrap_or((ports, ports));
    matches!(
        (start.trim().parse::<u16>(), end.trim().parse::<u16>()),
        (Ok(start), Ok(end)) if (start..=end).contains(&port)
    )
}

/// The state in `socketfilterfw --getglobalstate`: 0 off, 1 on, 2 on and
/// blocking all but essential services.
pub(super) fn macos_state(text: &str) -> Option<u8> {
    let (_, rest) = text.split_once("(State = ")?;
    rest.split_once(')')?.0.trim().parse().ok()
}

/// Whether `socketfilterfw --getappblocked` says the program is blocked. A
/// program it does not list is asked about when it starts, not blocked.
pub(super) fn macos_app_blocked(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("incoming connection") && text.contains("blocked")
}

/// One of Windows Firewall's profiles.
pub(super) struct Profile {
    pub(super) name: &'static str,
    pub(super) enabled: bool,
    /// Lets in what no rule blocks.
    pub(super) allows: bool,
}

/// Whether Windows Firewall lets `program` take connections on `port` in none
/// of its profiles. Which one a network uses is not known here, so a rule for
/// any of them is enough to stay quiet. A block wins over an allow, as when
/// the person let the program in on private networks alone.
pub(super) fn windows<'a>(
    rules: impl Iterator<Item = &'a str>,
    profiles: &[Profile],
    program: &str,
    port: u16,
) -> bool {
    let matching: Vec<_> = rules
        .filter_map(|rule| WindowsRule::parse(rule, program, port))
        .collect();
    !profiles.iter().any(|profile| {
        let any = |allow| {
            matching
                .iter()
                .any(|rule| rule.allow == allow && rule.applies(profile.name))
        };
        !profile.enabled || (!any(false) && (profile.allows || any(true)))
    })
}

struct WindowsRule<'a> {
    allow: bool,
    /// The profiles it is for; none named means all.
    profiles: Vec<&'a str>,
}

impl<'a> WindowsRule<'a> {
    /// The rule, `v2.31|Action=Allow|Active=TRUE|Dir=In|…`, when it is active
    /// and decides a TCP connection to `program` on `port`.
    fn parse(rule: &'a str, program: &str, port: u16) -> Option<Self> {
        let mut found = Self {
            allow: false,
            profiles: Vec::new(),
        };
        let (mut active, mut inbound) = (false, false);
        let mut ports = None;
        for field in rule.split('|') {
            let Some((key, value)) = field.split_once('=') else {
                continue;
            };
            match key {
                "Action" => found.allow = value.eq_ignore_ascii_case("allow"),
                "Active" => active = value.eq_ignore_ascii_case("true"),
                "Dir" => inbound = value.eq_ignore_ascii_case("in"),
                "Protocol" if value != "6" => return None,
                "App" if !value.eq_ignore_ascii_case(program) => return None,
                // For a service or a packaged app, which the daemon is not.
                "Svc" | "AppPkgId" | "PFN" => return None,
                "Profile" => found.profiles.push(value),
                "LPort" | "LPort2_10" => {
                    *ports.get_or_insert(false) |= covers(value, port);
                }
                _ => {}
            }
        }
        (active && inbound && ports != Some(false)).then_some(found)
    }

    fn applies(&self, profile: &str) -> bool {
        self.profiles.is_empty()
            || self
                .profiles
                .iter()
                .any(|name| name.eq_ignore_ascii_case(profile))
    }
}
