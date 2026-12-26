//! `sheprd.action`, `sheprd.at`, `sheprd.every`, `sheprd.cron`, `sheprd.manual`,
//! `sheprd.on_commit`, `sheprd.on_pr`, `sheprd.on_webhook` and `sheprd.caps`: what a
//! script declares at its top level. Declaring is refused once the load is over, so a
//! handler cannot add triggers while it runs.

use crate::{
    Caps, Problem, Refusal,
    args::{Site, Text},
    report::InputKind,
    schedule::{ClockTime, CommitEvent, Cron, Days, PrEvent, PrScope, Schedule, Zone},
};
use mlua::{Function, Lua, MultiValue, Table, UserData, Value};
use serde::Serialize;

mod webhook;
use std::{cell::RefCell, fmt, rc::Rc, time::Duration};

/// The shortest and longest interval `sheprd.every` accepts.
const EVERY_MIN: Duration = Duration::from_secs(60);
const EVERY_MAX: Duration = Duration::from_secs(30 * 86_400);

/// How long `sheprd.on_commit` waits for commits to stop before it fires,
/// unless `debounce` says otherwise, and the range `debounce` accepts.
pub const COMMIT_DEBOUNCE: Duration = Duration::from_secs(90);
const DEBOUNCE_MIN: Duration = Duration::from_secs(10);
const DEBOUNCE_MAX: Duration = Duration::from_secs(3_600);

/// The most triggers one script may declare.
pub const MAX_TRIGGERS: usize = 16;

/// Opaque handle returned by `sheprd.action(...)` so schedules can bind to it
/// via `{ action = handle }` without duplicating the handler.
#[derive(Clone, Copy, Debug)]
struct ActionHandle(usize);

impl UserData for ActionHandle {}

#[derive(Clone, Serialize)]
pub struct Trigger {
    /// Optional; `run-now --trigger NAME` uses it.
    pub name: Option<String>,
    /// Optional human-readable display title for menus and palettes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub schedule: Schedule,
    pub zone: Zone,
    /// What the handler accepts (once per item, or as a batch when `batch` is true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_each: Option<InputKind>,
    /// When true, all resolved items reach one pass through `fire.batch`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub batch: bool,
    #[serde(skip)]
    handler: Function,
}

impl Trigger {
    pub(super) fn handler(&self) -> &Function {
        &self.handler
    }
}

impl fmt::Debug for Trigger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Trigger")
            .field("name", &self.name)
            .field("title", &self.title)
            .field("schedule", &self.schedule)
            .field("zone", &self.zone)
            .field("for_each", &self.for_each)
            .field("batch", &self.batch)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for Trigger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(name) = &self.name {
            write!(f, "{name}: ")?;
        }
        write!(f, "{}", self.schedule)?;
        match self.schedule {
            Schedule::At { .. } | Schedule::Cron { .. } => write!(f, " ({})", self.zone),
            Schedule::Every { .. }
            | Schedule::Commit { .. }
            | Schedule::PullRequest { .. }
            | Schedule::Webhook(_)
            | Schedule::Manual => Ok(()),
        }?;
        if let Some(for_each) = self.for_each {
            write!(
                f,
                ", {}",
                trigger_input_label(&self.schedule, for_each, self.batch)
            )?;
        }
        Ok(())
    }
}

/// How a plan and a trigger's summary describe what a trigger runs on.
pub(crate) fn trigger_input_label(
    schedule: &Schedule,
    kind: InputKind,
    batch: bool,
) -> &'static str {
    match schedule {
        Schedule::Commit { .. } => {
            "in the open space whose new commit settled (or the selected spaces when started by hand)"
        }
        Schedule::PullRequest {
            prs: PrScope::WithAgent,
            ..
        } => "for the open PRs it happened to that have an opened agent, never a fork's",
        Schedule::PullRequest {
            prs: PrScope::All, ..
        } => "for every open PR of the repository it happened to, never a fork's",
        _ => input_label(kind, batch),
    }
}

/// How a plan and a trigger's summary describe `accepts` / `for_each` and `batch`.
pub(crate) fn input_label(kind: InputKind, batch: bool) -> &'static str {
    if batch {
        return match kind {
            InputKind::File => "batch of files (1..16 selected or dropped files)",
            InputKind::Issue => "batch of issues (1..16 selected issues, else open issues)",
            InputKind::Pane => "batch of panes (1..16 selected panes, else open agent panes)",
            InputKind::Pr => "batch of PRs (1..16 selected PRs, else open PRs with an agent)",
            InputKind::Repo => "batch of repos (1..16 selected repos, else registered repos)",
            InputKind::Space => "batch of spaces (1..16 selected spaces, else open spaces)",
        };
    }
    match kind {
        InputKind::File => "for each file (selected or dropped files)",
        InputKind::Issue => "for each issue (selected issues, else open issues of the repository)",
        InputKind::Pane => "for each pane (selected panes, else open agent panes)",
        InputKind::Pr => {
            "for each PR (a chat's own PR when started from a chat, else every open PR with an opened agent)"
        }
        InputKind::Repo => "for each repo (selected repos, else registered repositories)",
        InputKind::Space => {
            "for each space (the spaces selected in Sheprd's sidebar, else every open space of the repository)"
        }
    }
}

struct ActionDef {
    /// Original name declared on `sheprd.action`, preserved even if the first
    /// bound schedule overrides the trigger's own `name`.
    name: Option<String>,
    trigger_index: usize,
    scheduled: bool,
}

pub(super) struct Declared {
    open: bool,
    pub(super) caps: Option<Caps>,
    pub(super) triggers: Vec<Trigger>,
    actions: Vec<ActionDef>,
}

impl Default for Declared {
    fn default() -> Self {
        Self {
            open: true,
            caps: None,
            triggers: Vec::new(),
            actions: Vec::new(),
        }
    }
}

impl Declared {
    /// What is left behind once the load is over: nothing more may be added.
    pub(super) fn closed() -> Self {
        Self {
            open: false,
            ..Self::default()
        }
    }

    fn name_taken(&self, name: &str) -> bool {
        self.triggers
            .iter()
            .any(|trigger| trigger.name.as_deref() == Some(name))
    }

    fn find_action(&self, value: &Value) -> Option<usize> {
        match value {
            Value::UserData(ud) => ud
                .borrow::<ActionHandle>()
                .ok()
                .map(|handle| handle.0)
                .filter(|index| *index < self.actions.len()),
            Value::String(name) => {
                let target = name.to_str().ok()?;
                self.actions
                    .iter()
                    .position(|action| action.name.as_deref() == Some(&*target))
            }
            _ => None,
        }
    }
}

/// Adds the `sheprd` table to the state's globals, keeping `herdr` as a
/// compatibility alias for scripts written before the rename.
pub(super) fn install(lua: &Lua, declared: &Rc<RefCell<Declared>>) -> mlua::Result<()> {
    let sheprd = lua.create_table()?;
    for kind in [
        Declare::Action,
        Declare::At,
        Declare::Caps,
        Declare::Cron,
        Declare::Every,
        Declare::Manual,
        Declare::OnCommit,
        Declare::OnPr,
        Declare::OnWebhook,
    ] {
        let declared = declared.clone();
        let function = lua.create_function(move |lua, args: MultiValue| {
            let mut declared = declared.borrow_mut();
            if !declared.open {
                return Err(mlua::Error::external(Refusal::TriggerInsideTrigger));
            }
            kind.apply(lua, &mut declared, args)
        })?;
        sheprd.raw_set(kind.name(), function)?;
    }
    let globals = lua.globals();
    globals.raw_set("sheprd", sheprd.clone())?;
    globals.raw_set("herdr", sheprd)
}

#[derive(Clone, Copy)]
enum Declare {
    Action,
    At,
    Caps,
    Cron,
    Every,
    Manual,
    OnCommit,
    OnPr,
    OnWebhook,
}

impl Declare {
    fn name(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::At => "at",
            Self::Caps => "caps",
            Self::Cron => "cron",
            Self::Every => "every",
            Self::Manual => "manual",
            Self::OnCommit => "on_commit",
            Self::OnPr => "on_pr",
            Self::OnWebhook => "on_webhook",
        }
    }

    fn site(self) -> Site {
        Site {
            function: match self {
                Self::Action => "sheprd.action",
                Self::At => "sheprd.at",
                Self::Caps => "sheprd.caps",
                Self::Cron => "sheprd.cron",
                Self::Every => "sheprd.every",
                Self::Manual => "sheprd.manual",
                Self::OnCommit => "sheprd.on_commit",
                Self::OnPr => "sheprd.on_pr",
                Self::OnWebhook => "sheprd.on_webhook",
            },
        }
    }

    fn apply(self, lua: &Lua, declared: &mut Declared, args: MultiValue) -> mlua::Result<Value> {
        let site = self.site();
        if let Self::Caps = self {
            let Some(Value::Table(table)) = args.into_iter().next() else {
                return Err(site.refuse(Problem::Type {
                    field: "argument",
                    expected: "a table, as in sheprd.caps { ... }",
                }));
            };
            if declared.caps.is_some() {
                return Err(mlua::Error::external(Refusal::CapsTwice));
            }
            declared.caps = Some(Caps::read(&table)?);
            return Ok(Value::Nil);
        }

        let mut args = args.into_iter().collect::<Vec<_>>();
        let trailing_fn = match args.last() {
            Some(Value::Function(_)) => match args.pop() {
                Some(Value::Function(handler)) => Some(handler),
                _ => None,
            },
            _ => None,
        };

        let (spec, options) = match (self, args.as_slice(), trailing_fn.is_some()) {
            (Self::Action | Self::Manual | Self::OnCommit | Self::OnPr, [], true) => (None, None),
            (
                Self::Action | Self::Manual | Self::OnCommit | Self::OnPr | Self::OnWebhook,
                [Value::Table(options)],
                true,
            ) => (None, Some(options.clone())),
            // `sheprd.on_commit { action = handle }` reuses an action's handler.
            (Self::OnCommit | Self::OnPr, [Value::Table(options)], false) => {
                (None, Some(options.clone()))
            }
            (Self::At | Self::Cron | Self::Every, [spec], true) => (Some(spec.clone()), None),
            (Self::At | Self::Cron | Self::Every, [spec, Value::Table(options)], _) => {
                (Some(spec.clone()), Some(options.clone()))
            }
            (Self::Action | Self::Manual, [] | [Value::Table(_)], false)
            | (Self::At | Self::Cron | Self::Every, [_], false) => {
                return Err(site.refuse(Problem::Type {
                    field: "handler",
                    expected: "a function, given last",
                }));
            }
            _ => {
                return Err(site.refuse(Problem::Type {
                    field: "arguments",
                    expected: match self {
                        Self::Action => "sheprd.action([options,] function)",
                        Self::Manual => "sheprd.manual([options,] function)",
                        Self::OnCommit => {
                            "sheprd.on_commit([options,] function) or sheprd.on_commit { action = handle }"
                        }
                        Self::OnPr => {
                            "sheprd.on_pr([options,] function) or sheprd.on_pr { action = handle }"
                        }
                        Self::OnWebhook => "sheprd.on_webhook({ name = \"...\", ... }, function)",
                        _ => "a schedule, optional options (with `action` or a trailing function)",
                    },
                }));
            }
        };

        let options = match options {
            Some(options) => options,
            None => lua.create_table()?,
        };
        let allowed: &[&str] = match self {
            Self::Action | Self::Manual => &["name", "title", "accepts", "for_each", "batch"],
            Self::At => &[
                "name", "title", "days", "tz", "accepts", "for_each", "batch", "action",
            ],
            Self::Cron => &[
                "name", "title", "tz", "accepts", "for_each", "batch", "action",
            ],
            Self::Every => &["name", "title", "accepts", "for_each", "batch", "action"],
            Self::OnCommit => &[
                "name", "title", "on", "debounce", "accepts", "for_each", "action",
            ],
            Self::OnPr => &[
                "name", "title", "on", "prs", "accepts", "for_each", "batch", "action",
            ],
            Self::OnWebhook => &[
                "name", "title", "verify", "github", "filter", "max_age", "coalesce",
            ],
            Self::Caps => &[],
        };
        site.only(&options, allowed)?;

        let action_value = options.raw_get::<Value>("action")?;
        let has_action = !matches!(action_value, Value::Nil);
        if has_action && trailing_fn.is_some() {
            return Err(site.refuse(Problem::Shape {
                field: "action",
                rule: "given without a handler function: the schedule reuses the action's handler",
            }));
        }
        if !has_action && trailing_fn.is_none() {
            return Err(site.refuse(Problem::Type {
                field: "handler",
                expected: "a function given last, or `{ action = handle }`",
            }));
        }

        let name = site.optional_text(&options, Text::name("name"))?;
        let title = site.optional_text(&options, Text::name("title"))?;
        let (mut for_each, batch) = read_input_options(self, site, &options)?;
        if let Self::OnCommit = self {
            // Each firing is about one space's new commit.
            if for_each.is_some_and(|kind| kind != InputKind::Space) {
                return Err(site.refuse(Problem::Range {
                    field: "accepts",
                    range: "`space`, the only input `sheprd.on_commit` gives",
                }));
            }
            if !has_action {
                for_each = Some(InputKind::Space);
            }
        }
        if let Self::OnPr = self {
            if for_each.is_some_and(|kind| kind != InputKind::Pr) {
                return Err(site.refuse(Problem::Range {
                    field: "accepts",
                    range: "`pr`, the only input `sheprd.on_pr` gives",
                }));
            }
            if !has_action {
                for_each = Some(InputKind::Pr);
            }
        }
        // A webhook's URL belongs to its trigger's name, so it is required,
        // and the delivery is the run's only input.
        if matches!(self, Self::OnWebhook) && name.is_none() {
            return Err(site.refuse(Problem::Range {
                field: "name",
                range: "required: the webhook's URL belongs to it",
            }));
        }
        let zone = match site.optional_text(&options, Text::name("tz"))? {
            Some(tz) => Zone::named(&tz).ok_or_else(|| site.refuse(Problem::TimeZone(tz)))?,
            None => Zone::Local,
        };
        let schedule = parse_schedule(self, site, spec, &options)?;

        if has_action {
            if for_each.is_some() || batch || title.is_some() {
                return Err(site.refuse(Problem::Shape {
                    field: "action",
                    rule: "cannot override `accepts`, `for_each`, `batch`, or `title` on a schedule",
                }));
            }
            let action_id = declared.find_action(&action_value).ok_or_else(|| {
                site.refuse(Problem::Range {
                    field: "action",
                    range: "a handle returned by `sheprd.action` or the name of one",
                })
            })?;
            let base = &declared.triggers[declared.actions[action_id].trigger_index];
            if matches!(self, Self::OnCommit)
                && (base.for_each != Some(InputKind::Space) || base.batch)
            {
                return Err(site.refuse(Problem::Shape {
                    field: "action",
                    rule: "declared with `accepts = \"space\"` and no `batch` when `sheprd.on_commit` binds it: each commit is one space's",
                }));
            }
            if matches!(self, Self::OnPr) && base.for_each != Some(InputKind::Pr) {
                return Err(site.refuse(Problem::Shape {
                    field: "action",
                    rule: "declared with `accepts = \"pr\"` when `sheprd.on_pr` binds it",
                }));
            }
            let action_scheduled = declared.actions[action_id].scheduled;
            let base_index = declared.actions[action_id].trigger_index;
            if let Some(ref name) = name
                && declared.name_taken(name)
            {
                return Err(site.refuse(Problem::Range {
                    field: "name",
                    range: "unique within the script",
                }));
            }
            if !action_scheduled {
                let trigger = &mut declared.triggers[base_index];
                trigger.schedule = schedule;
                trigger.zone = zone;
                if name.is_some() {
                    trigger.name = name;
                }
                declared.actions[action_id].scheduled = true;
            } else {
                if declared.triggers.len() >= MAX_TRIGGERS {
                    return Err(site.refuse(Problem::Range {
                        field: "triggers",
                        range: "at most 16 per script",
                    }));
                }
                let base = declared.triggers[base_index].clone();
                declared.triggers.push(Trigger {
                    name,
                    title: base.title,
                    schedule,
                    zone,
                    for_each: base.for_each,
                    batch: base.batch,
                    handler: base.handler,
                });
            }
            return Ok(Value::Nil);
        }

        if declared.triggers.len() >= MAX_TRIGGERS {
            return Err(site.refuse(Problem::Range {
                field: "triggers",
                range: "at most 16 per script",
            }));
        }
        if let Some(ref name) = name
            && declared.name_taken(name)
        {
            return Err(site.refuse(Problem::Range {
                field: "name",
                range: "unique within the script",
            }));
        }
        let Some(handler) = trailing_fn else {
            return Err(site.refuse(Problem::Type {
                field: "handler",
                expected: "a function, given last",
            }));
        };
        let trigger_index = declared.triggers.len();
        let action_name = name.clone();
        declared.triggers.push(Trigger {
            name,
            title,
            schedule,
            zone,
            for_each,
            batch,
            handler,
        });
        if matches!(self, Self::Action) {
            let action_id = declared.actions.len();
            declared.actions.push(ActionDef {
                name: action_name,
                trigger_index,
                scheduled: false,
            });
            return Ok(Value::UserData(
                lua.create_userdata(ActionHandle(action_id))?,
            ));
        }
        Ok(Value::Nil)
    }
}

fn read_input_options(
    declare: Declare,
    site: Site,
    options: &Table,
) -> mlua::Result<(Option<InputKind>, bool)> {
    let accepts = site.optional_text(options, Text::name("accepts"))?;
    let for_each = site.optional_text(options, Text::name("for_each"))?;
    if accepts.is_some() && for_each.is_some() {
        return Err(site.refuse(Problem::Shape {
            field: "accepts",
            rule: "given without `for_each`; use one or the other",
        }));
    }
    let kind = match (accepts, for_each) {
        (Some(text), None) if text == "none" => None,
        (Some(text), None) => Some(InputKind::parse(&text).ok_or_else(|| {
            site.refuse(Problem::Range {
                field: "accepts",
                range: "`none`, `space`, `pane`, `pr`, `issue`, `repo`, or `file`",
            })
        })?),
        (None, Some(text)) => Some(InputKind::parse(&text).ok_or_else(|| {
            site.refuse(Problem::Range {
                field: "for_each",
                range: "`space`, `pane`, `pr`, `issue`, `repo`, or `file`",
            })
        })?),
        _ => None,
    };
    let batch = site.optional_bool(options, "batch")?.unwrap_or(false);
    // `sheprd.on_pr` names its kind itself.
    if batch && kind.is_none() && !matches!(declare, Declare::OnPr) {
        return Err(site.refuse(Problem::Shape {
            field: "batch",
            rule: "requires `accepts` (or `for_each`) to name an input kind",
        }));
    }
    Ok((kind, batch))
}

fn parse_schedule(
    kind: Declare,
    site: Site,
    spec: Option<Value>,
    options: &Table,
) -> mlua::Result<Schedule> {
    match (kind, spec) {
        (Declare::At, Some(spec)) => {
            let text = site.text(spec, Text::name("time"))?;
            let time = ClockTime::parse(&text).ok_or_else(|| site.refuse(Problem::Time(text)))?;
            let days = match site.optional_text(options, Text::name("days"))? {
                Some(days) => Days::parse(&days).ok_or_else(|| site.refuse(Problem::Days(days)))?,
                None => Days::ALL,
            };
            Ok(Schedule::At { time, days })
        }
        (Declare::Cron, Some(spec)) => {
            let text = site.text(spec, Text::name("expression"))?;
            let cron = Cron::parse(&text).map_err(|reason| {
                site.refuse(Problem::Cron {
                    expression: text.clone(),
                    reason,
                })
            })?;
            Ok(Schedule::Cron { cron })
        }
        (Declare::Every, Some(spec)) => {
            let interval =
                site.duration(spec, "interval", EVERY_MIN, EVERY_MAX, "between 1m and 30d")?;
            Ok(Schedule::Every {
                seconds: interval.as_secs(),
            })
        }
        (Declare::OnCommit, _) => {
            let on = match site.optional_text(options, Text::name("on"))? {
                Some(text) => CommitEvent::parse(&text).ok_or_else(|| {
                    site.refuse(Problem::Range {
                        field: "on",
                        range: "`commit` or `push`",
                    })
                })?,
                None => CommitEvent::Commit,
            };
            let debounce = site
                .optional_duration(
                    options,
                    "debounce",
                    DEBOUNCE_MIN,
                    DEBOUNCE_MAX,
                    "between 10s and 1h",
                )?
                .unwrap_or(COMMIT_DEBOUNCE);
            Ok(Schedule::Commit {
                on,
                debounce: debounce.as_secs(),
            })
        }
        (Declare::OnPr, _) => {
            let on = match site.optional_text(options, Text::name("on"))? {
                Some(text) => PrEvent::parse(&text).ok_or_else(|| {
                    site.refuse(Problem::Range {
                        field: "on",
                        range: "`ci_failed`, `check_failed`, `ci_passed`, `changes_requested`, `approved` or `conflicts`",
                    })
                })?,
                None => PrEvent::default(),
            };
            let prs = match site.optional_text(options, Text::name("prs"))? {
                Some(text) => PrScope::parse(&text).ok_or_else(|| {
                    site.refuse(Problem::Range {
                        field: "prs",
                        range: "`with_agent` or `all`",
                    })
                })?,
                None => PrScope::default(),
            };
            Ok(Schedule::PullRequest { on, prs })
        }
        (Declare::OnWebhook, _) => Ok(Schedule::Webhook(Box::new(webhook::parse(site, options)?))),
        _ => Ok(Schedule::Manual),
    }
}
