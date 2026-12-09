//! Pure parser for persistent agent interaction directives in chat replies:
//! `:::modal`, `:::urgent`, `:::countdown`, `:::otp`, `:::oauth`, `:::secret`,
//! `:::progress`, `:::runbook`, `:::drop`, `:::diff`, `:::spotlight` (closed by
//! `:::` or end-of-message while streaming), plus single-line `::cue <name>`.

use sheprd_control_protocol::protocol::modal::{
    CueKind, HudSpaces, MAX_BODY, MAX_CHOICES, MAX_STEPS, MAX_TITLE, ModalScope, RunbookStep,
};

/// The directive keyword that opened an interaction block; its names and
/// how a reply opens one are [`sheprd_chat_protocol::directive`]'s.
pub(crate) use sheprd_chat_protocol::directive::Interaction as BlockDirective;

/// What an interaction block does when its directive leaves a setting out.
pub(crate) trait Defaults: Copy {
    fn default_scope(self) -> ModalScope;
    fn default_spaces(self) -> HudSpaces;
    fn default_cue(self) -> Option<CueKind>;
    fn default_auto_clear(self) -> bool;
}

impl Defaults for BlockDirective {
    /// Default scope when the directive does not override `scope:`.
    fn default_scope(self) -> ModalScope {
        match self {
            Self::Urgent | Self::Otp | Self::Oauth | Self::Progress | Self::Drop => ModalScope::All,
            Self::Modal
            | Self::Countdown
            | Self::Secret
            | Self::Runbook
            | Self::Diff
            | Self::Spotlight => ModalScope::Window,
        }
    }

    /// Default Spaces for the floating HUD when the directive does not
    /// override `spaces:`. Only unmissable blockers (such as a YubiKey touch)
    /// follow the person to every Space; progress pills and other floating
    /// cards stay on the Space they opened on.
    fn default_spaces(self) -> HudSpaces {
        match self {
            Self::Urgent | Self::Otp | Self::Oauth => HudSpaces::All,
            Self::Modal
            | Self::Countdown
            | Self::Secret
            | Self::Runbook
            | Self::Diff
            | Self::Spotlight
            | Self::Progress
            | Self::Drop => HudSpaces::Current,
        }
    }

    /// Default semantic cue when the directive does not specify `cue:`.
    fn default_cue(self) -> Option<CueKind> {
        match self {
            Self::Urgent | Self::Otp | Self::Oauth => Some(CueKind::Yubikey),
            Self::Modal | Self::Diff => Some(CueKind::Decision),
            Self::Secret => Some(CueKind::Secret),
            Self::Countdown => Some(CueKind::Countdown),
            Self::Progress | Self::Runbook | Self::Drop | Self::Spotlight => None,
        }
    }

    /// Whether a newer chat entry automatically clears this interaction unless
    /// overridden by `auto_clear:`. Progress trackers and shared runbooks
    /// span multiple chat turns so they stay pinned until done or dismissed.
    fn default_auto_clear(self) -> bool {
        !matches!(self, Self::Progress | Self::Runbook)
    }
}

/// Typed payload parsed from an interaction directive block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Payload {
    Modal {
        preset: Option<String>,
        choices: Vec<String>,
        quick_reply: bool,
    },
    Countdown {
        seconds: u32,
    },
    Otp,
    Oauth {
        url: String,
        code: Option<String>,
    },
    Secret {
        key: String,
        dest: String,
        save_keychain: bool,
    },
    Progress {
        percent: Option<u8>,
        step: String,
        done: bool,
    },
    Runbook {
        steps: Vec<RunbookStep>,
    },
    Drop {
        accept: String,
    },
    Diff {
        file: String,
        diff: String,
    },
    Spotlight {
        target: String,
        step: Option<String>,
    },
}

/// A parsed interaction ready to be shown inline in chat and synced into the
/// global/window interaction store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedInteraction {
    pub(crate) directive: BlockDirective,
    pub(crate) scope: ModalScope,
    /// macOS Spaces the global HUD joins while showing this interaction.
    pub(crate) spaces: HudSpaces,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) cue: Option<CueKind>,
    pub(crate) auto_clear: bool,
    pub(crate) payload: Payload,
}

/// Parses the inner lines of an interaction directive into a bounded
/// [`ParsedInteraction`].
pub(crate) fn parse_block(
    directive: BlockDirective,
    raw_title: &str,
    inner: &str,
) -> ParsedInteraction {
    let mut scope = directive.default_scope();
    let mut spaces = directive.default_spaces();
    let mut cue = directive.default_cue();
    let mut auto_clear = directive.default_auto_clear();
    let mut preset = None;
    let mut choices = Vec::new();
    let mut quick_reply = false;
    let mut seconds: u32 = 15;
    let mut url = String::new();
    let mut code = None;
    let mut key = String::new();
    let mut dest = String::new();
    let mut save_keychain = true;
    let mut percent = None;
    let mut step = String::new();
    let mut done = false;
    let mut accept = String::new();
    let mut file = String::new();
    let mut target = String::new();
    let mut step_label = None;

    let mut body_lines = Vec::new();
    let mut steps = Vec::new();
    let mut in_headers = true;

    for raw in inner.lines() {
        let trimmed = raw.trim();
        if directive == BlockDirective::Runbook
            && let Some(parsed_step) = parse_runbook_line(trimmed)
        {
            if steps.len() < MAX_STEPS {
                steps.push(parsed_step);
            }
            in_headers = false;
            continue;
        }
        if in_headers && let Some((k, v)) = split_header(trimmed) {
            match k {
                "scope" => {
                    scope = match v {
                        "all" | "global" => ModalScope::All,
                        "window" => ModalScope::Window,
                        _ => scope,
                    };
                    continue;
                }
                "spaces" => {
                    if let Some(parsed) = HudSpaces::parse(v) {
                        spaces = parsed;
                    }
                    continue;
                }
                "cue" => {
                    if let Some(parsed) = CueKind::parse(v) {
                        cue = Some(parsed);
                    }
                    continue;
                }
                "auto_clear" => {
                    auto_clear = matches!(v, "true" | "1" | "yes");
                    continue;
                }
                "preset" => {
                    preset = (!v.is_empty()).then(|| clip(v, 32));
                    continue;
                }
                "choices" => {
                    choices = v
                        .split('|')
                        .map(str::trim)
                        .filter(|c| !c.is_empty())
                        .take(MAX_CHOICES)
                        .map(|c| clip(c, 80))
                        .collect();
                    continue;
                }
                "reply" | "quick_reply" => {
                    quick_reply = matches!(v, "true" | "1" | "yes");
                    continue;
                }
                "seconds" => {
                    if let Ok(parsed) = v.parse::<u32>() {
                        seconds = parsed.clamp(1, 300);
                    }
                    continue;
                }
                "url" => {
                    url = clip(v, 512);
                    continue;
                }
                "code" => {
                    code = (!v.is_empty()).then(|| clip(v, 64));
                    continue;
                }
                "key" => {
                    key = clip(v, 128);
                    continue;
                }
                "dest" => {
                    dest = clip(v, 256);
                    continue;
                }
                "save_keychain" => {
                    save_keychain = matches!(v, "true" | "1" | "yes");
                    continue;
                }
                "percent" => {
                    let clean = v.trim_end_matches('%');
                    if let Ok(parsed) = clean.parse::<u8>() {
                        percent = Some(parsed.min(100));
                    }
                    continue;
                }
                "step" => {
                    if directive == BlockDirective::Spotlight {
                        step_label = (!v.is_empty()).then(|| clip(v, 32));
                    } else {
                        step = clip(v, 160);
                    }
                    continue;
                }
                "done" => {
                    done = matches!(v, "true" | "1" | "yes");
                    if done {
                        cue = Some(CueKind::Done);
                    }
                    continue;
                }
                "accept" => {
                    accept = clip(v, 120);
                    continue;
                }
                "file" => {
                    file = clip(v, 256);
                    continue;
                }
                "target" => {
                    target = clip(v, 160);
                    continue;
                }
                _ => {}
            }
        }
        if !trimmed.is_empty() {
            in_headers = false;
        }
        body_lines.push(raw);
    }

    let raw_body = body_lines.join("\n");
    let body = clip(raw_body.trim(), MAX_BODY);
    let title = if raw_title.trim().is_empty() {
        default_title(directive).to_owned()
    } else {
        clip(raw_title.trim(), MAX_TITLE)
    };

    let payload = match directive {
        BlockDirective::Modal | BlockDirective::Urgent => Payload::Modal {
            preset,
            choices,
            quick_reply,
        },
        BlockDirective::Countdown => Payload::Countdown { seconds },
        BlockDirective::Otp => Payload::Otp,
        BlockDirective::Oauth => Payload::Oauth { url, code },
        BlockDirective::Secret => Payload::Secret {
            key,
            dest,
            save_keychain,
        },
        BlockDirective::Progress => Payload::Progress {
            percent,
            step,
            done,
        },
        BlockDirective::Runbook => Payload::Runbook { steps },
        BlockDirective::Drop => Payload::Drop { accept },
        BlockDirective::Diff => Payload::Diff {
            file,
            diff: body.clone(),
        },
        BlockDirective::Spotlight => Payload::Spotlight {
            target,
            step: step_label,
        },
    };

    ParsedInteraction {
        directive,
        scope,
        spaces,
        title,
        body: if directive == BlockDirective::Diff {
            String::new()
        } else {
            body
        },
        cue,
        auto_clear,
        payload,
    }
}

fn default_title(directive: BlockDirective) -> &'static str {
    match directive {
        BlockDirective::Modal => "Agent needs your attention",
        BlockDirective::Urgent => "Action required",
        BlockDirective::Countdown => "Confirm scheduled action",
        BlockDirective::Otp => "Enter 2FA code",
        BlockDirective::Oauth => "Complete sign-in",
        BlockDirective::Secret => "Provide secret securely",
        BlockDirective::Progress => "Working…",
        BlockDirective::Runbook => "Shared checklist",
        BlockDirective::Drop => "Drop a file for the agent",
        BlockDirective::Diff => "Approve change?",
        BlockDirective::Spotlight => "Agent highlight",
    }
}

fn split_header(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return None;
    }
    Some((key, value.trim()))
}

fn parse_runbook_line(line: &str) -> Option<RunbookStep> {
    let rest = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))?;
    let (done, rest) = if let Some(after) = rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        (true, after)
    } else {
        (false, rest.strip_prefix("[ ] ")?)
    };
    let (human, label) = if let Some(after) = rest.strip_prefix("you:") {
        (true, after.trim())
    } else if let Some(after) = rest.strip_prefix("human:") {
        (true, after.trim())
    } else if let Some(after) = rest.strip_prefix("agent:") {
        (false, after.trim())
    } else {
        (true, rest.trim())
    };
    if label.is_empty() {
        return None;
    }
    Some(RunbookStep {
        label: clip(label, 180),
        human,
        done,
    })
}

fn clip(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}
