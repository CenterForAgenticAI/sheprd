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

/// Whether an nftables file drops input by default and nothing in it may let
/// the local network reach `port`.
pub(super) fn nftables(text: &str, port: u16) -> bool {
    let text: Vec<_> = text.lines().map(unremarked).collect();
    let text = uncommented(&text.join("\n"));
    // Another file may let it through, and is not read.
    if text.lines().any(|line| line.trim().starts_with("include ")) {
        return false;
    }
    let mut drops = false;
    let mut chains = text.split("chain ");
    let mut ipv4 = chains.next().and_then(table_sees_ipv4).unwrap_or(true);
    for chain in chains {
        // What follows a chain may open the table of the next one.
        let sees_ipv4 = ipv4;
        ipv4 = table_sees_ipv4(chain).unwrap_or(ipv4);
        if !sees_ipv4 {
            continue;
        }
        let Some((_, body)) = chain.split_once('{') else {
            continue;
        };
        let rules: Vec<(&str, Vec<&str>)> = statements(body)
            .into_iter()
            .map(|rule| {
                let words = rule
                    .split(|c: char| c.is_whitespace() || matches!(c, '"' | ',' | '{' | '}'))
                    .filter(|word| !word.is_empty())
                    .collect();
                (rule, words)
            })
            .collect();
        let has = |words: &[&str]| {
            rules
                .iter()
                .any(|(_, rule)| rule.windows(words.len()).any(|found| found == words))
        };
        if !has(&["hook", "input"]) || !has(&["policy", "drop"]) {
            continue;
        }
        drops = true;
        if rules
            .iter()
            .any(|(text, rule)| nftables_admits(text, rule, port))
        {
            return false;
        }
    }
    drops
}

/// Whether the last table `text` opens sees IPv4 connections to this
/// computer; none when it opens no table. One that names no family is `ip`.
fn table_sees_ipv4(text: &str) -> Option<bool> {
    let words: Vec<_> = text.split_whitespace().collect();
    let at = words.iter().rposition(|word| *word == "table")?;
    let family = words.get(at + 1)?;
    Some(!["ip6", "arp", "bridge", "netdev"].contains(family))
}

/// The statements of a chain's `body`, up to the brace that closes it. A set
/// in braces may run over lines.
fn statements(body: &str) -> Vec<&str> {
    let (mut found, mut start, mut depth) = (Vec::new(), 0, 0_usize);
    for (at, c) in body.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            '}' => {
                found.push(&body[start..at]);
                return found;
            }
            '\n' | ';' if depth == 0 => {
                found.push(&body[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    found
}

/// Whether a rule of an input chain, `text` in words, may accept new TCP
/// connections to `port`: by its number, for a whole network, through another
/// chain, or for ports kept in a named set or a variable.
fn nftables_admits(text: &str, rule: &[&str], port: u16) -> bool {
    let has = |word: &str| rule.contains(&word);
    let after = |word: &str| {
        let at = rule.iter().position(|found| *found == word)?;
        rule.get(at + 1).copied()
    };
    if !["accept", "jump", "goto", "vmap"].into_iter().any(has) {
        return false;
    }
    // The local network is looked at over IPv4 alone.
    if has("ip6") || (after("nfproto") == Some("ipv6") && !has("ipv4")) {
        return false;
    }
    // `!= udp` lets in everything else.
    if rule.iter().any(|word| word.starts_with('!')) {
        return true;
    }
    // The same port for UDP lets no TCP in.
    let other = !has("tcp")
        && ["icmp", "icmpv6", "ipv6-icmp", "igmp", "udp"]
            .into_iter()
            .any(has);
    if other {
        return false;
    }
    // Nor does one for this computer alone, or for connections already open,
    // even when it names the port.
    // `rule` has lost its braces, and `{ lo, eth0 }` is more than `lo`.
    let written: Vec<_> = text.split_whitespace().collect();
    let loopback = written
        .windows(2)
        .any(|pair| matches!(pair, ["iif" | "iifname", name] if name.trim_matches('"') == "lo"));
    let answers = has("ct") && has("established") && !has("new");
    if loopback || answers {
        return false;
    }
    if let Some(ports) = after("dport") {
        // A map names its ports, unless it is kept elsewhere.
        let ports = if ports == "vmap" {
            after("vmap").unwrap_or_default()
        } else {
            ports
        };
        // So is a comparison, as in `dport > 1024`.
        return ports.starts_with(['@', '$', '<', '>']) || names(text, port);
    }
    true
}

/// Whether an `iptables-save` file drops input by default and nothing in it
/// may let the local network reach `port`.
pub(super) fn iptables(text: &str, port: u16) -> bool {
    let text = uncommented(text);
    text.lines()
        .any(|line| line.trim().starts_with(":INPUT DROP"))
        && !text.lines().any(|line| iptables_admits(line, port))
}

/// Whether a rule may accept new TCP connections to `port`: by its number,
/// for a whole network, or through another chain.
fn iptables_admits(line: &str, port: u16) -> bool {
    let words: Vec<_> = line.split_whitespace().collect();
    let after = |flags: &[&str]| {
        let at = words.iter().position(|word| flags.contains(word))?;
        words.get(at + 1).copied()
    };
    if after(&["-A", "-I"]) != Some("INPUT") {
        return false;
    }
    let refuses = match after(&["-j", "-g"]) {
        None => true,
        Some(target) => ["DROP", "REJECT", "LOG", "NFLOG"].contains(&target),
    };
    if refuses {
        return false;
    }
    // `! --dport 22` lets in every other port.
    if words.contains(&"!") {
        return true;
    }
    // The same port for UDP lets no TCP in.
    let other = after(&["-p"]).is_some_and(|protocol| !["tcp", "6", "all"].contains(&protocol));
    if other {
        return false;
    }
    // Nor does one for this computer alone, or for connections already open,
    // even when it names the port.
    let answers = after(&["--ctstate", "--state"])
        .is_some_and(|states| !states.split(',').any(|state| state == "NEW"));
    if answers || after(&["-i"]) == Some("lo") {
        return false;
    }
    after(&["--dport", "--dports"]).is_none() || names(line, port)
}

/// An nftables line without the remarks its rules carry, `comment "…"`, whose
/// words are no rules.
fn unremarked(line: &str) -> String {
    let Some((before, rest)) = line.split_once("comment \"") else {
        return line.to_owned();
    };
    let after = rest.split_once('"').map_or("", |(_, after)| after);
    format!("{before}{}", unremarked(after))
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
        let rest = rest.strip_prefix("vmap").unwrap_or(rest).trim_start();
        let ports = match rest.strip_prefix('{') {
            Some(set) => set.split('}').next(),
            None => rest.split_whitespace().next(),
        };
        ports.is_some_and(|ports| {
            // A map's entry is `7443 : accept`, or lets nothing in.
            ports
                .split(',')
                .map(|entry| entry.split_once(" : ").unwrap_or((entry, "accept")))
                .any(|(ports, verdict)| verdict.trim() != "drop" && covers(ports, port))
        })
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
#[derive(Clone, Copy, PartialEq, Eq)]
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

/// Whether `rule` is one that decides connections to `program` on `port`.
pub(super) fn windows_decides(rule: &str, program: &str, port: u16) -> bool {
    WindowsRule::parse(rule, program, port).is_some()
}

/// Whether a rule's `App` is `program`. It may begin with a variable, as in
/// `%ProgramFiles%\Sheprd\…`; the rest of the path tells well enough.
fn names_program(app: &str, program: &str) -> bool {
    let Some((_, rest)) = app.strip_prefix('%').and_then(|app| app.split_once('%')) else {
        return app.eq_ignore_ascii_case(program);
    };
    program
        .len()
        .checked_sub(rest.len())
        .and_then(|at| program.get(at..))
        .is_some_and(|end| !rest.is_empty() && end.eq_ignore_ascii_case(rest))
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
        // Whether the rule is for some connections alone, by address or
        // interface, and whether it says it is for the local network's.
        let (mut limited, mut limited_v6, mut local) = (false, false, false);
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
                "App" if !names_program(value, program) => return None,
                // For a service or a packaged app, which the daemon is not.
                "Svc" | "AppPkgId" | "PFN" => return None,
                "Profile" => found.profiles.push(value),
                "LPort" | "LPort2_10" => {
                    *ports.get_or_insert(false) |= covers(value, port);
                }
                "RA6" => limited_v6 = true,
                "RA4" if value.eq_ignore_ascii_case("LocalSubnet") => local = true,
                _ if ["LA4", "LA6", "RA4", "RPort", "IF"]
                    .iter()
                    .any(|limit| key.starts_with(limit)) =>
                {
                    limited = true;
                }
                _ => {}
            }
        }
        // A block of some connections may not be of the local network's, and
        // one of IPv6 addresses alone is not.
        if (limited || (limited_v6 && !local)) && !found.allow {
            return None;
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
