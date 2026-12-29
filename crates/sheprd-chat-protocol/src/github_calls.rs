//! What this computer's programs ask of GitHub, in one log they share: the
//! app, chats, automations, and the phone daemon each add a line a call, with
//! the hourly allowance GitHub reported after it. The allowance is a person's,
//! not a program's, so whoever asks on a timer reads from the log how much is
//! left ([`pace`]) and all of them slow down, and stop, together.
//!
//! A line names the program, the feature, and the account's login; never a
//! token, a repository, or anything a call sent or got back. Nothing is
//! written until a program calls [`install`], so tests leave no trace.

mod budget;
mod totals;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

use budget::Log;
pub use budget::{Budget, Counter, Pace};
pub use totals::{Total, totals};

use std::{
    borrow::Cow,
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const FILE: &str = "calls.jsonl";
/// The log before the present one, kept so a total can look further back.
const OLDER: &str = "calls.1.jsonl";
/// How long the log grows before it becomes [`OLDER`]: some days of calls.
const MAX_LOG: u64 = 8 * 1024 * 1024;
/// The resource GitHub meters GraphQL under, which nearly every call here
/// spends; REST has an allowance of its own.
pub const GRAPHQL: &str = "graphql";

/// What a GraphQL query asks besides its own fields, so the answer says what
/// it cost and what is left. GitHub charges nothing for it.
const ASK: &str = " sheprdBudget: rateLimit { cost limit remaining used resetAt } sheprdAccount: viewer { login url }";

/// One call, as GitHub answered it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    /// When it was answered, in Unix milliseconds.
    pub at_ms: u64,
    /// The program that asked; [`record`] fills it in.
    #[serde(default)]
    pub program: String,
    /// The feature that asked, such as `pull_request`.
    pub source: String,
    /// The login it was asked as, lowercase, when known; `login@host` on an
    /// Enterprise Server, whose allowance is its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Asked through the `gh` command, with its sign-in.
    #[serde(default)]
    pub gh: bool,
    /// Digest of the gh sign-in, so a refusal without a login can be
    /// matched to the right caller even with several GH_TOKEN values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gh_identity: Option<String>,
    #[serde(default)]
    pub resource: String,
    /// The points it cost, when GitHub said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<u64>,
    /// The allowance after it, when GitHub said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Left>,
    /// GitHub refused it because the allowance is spent.
    #[serde(default)]
    pub refused: bool,
}

/// An hourly allowance as GitHub reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub limit: u64,
    pub remaining: u64,
    pub used: u64,
    /// When it refills, in Unix milliseconds.
    pub reset_ms: u64,
}

struct Installed {
    dir: PathBuf,
    program: &'static str,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();
/// Held while the log is read, which [`glance`] never waits for.
static LOG: Mutex<Option<Log>> = Mutex::new(None);
/// What the last read of the log found. Only ever held for a moment.
static KNOWN: Mutex<Known> = Mutex::new(Known {
    budget: None,
    next: None,
});
/// A read [`glance`] began is under way.
static READING: AtomicBool = AtomicBool::new(false);

struct Known {
    budget: Option<Budget>,
    /// When [`glance`] has the log read next.
    next: Option<Instant>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder the log is in on this computer, beside the nudges.
pub fn directory() -> Option<PathBuf> {
    crate::inbox::directory().map(|recovery| recovery.with_file_name("github-calls"))
}

/// Logs this process's calls as `program`'s from now on, and paces them.
pub fn install(program: &'static str) {
    if let Some(dir) = directory() {
        let _ = INSTALLED.set(Installed { dir, program });
    }
}

/// Adds `call` to this computer's log. Blocks for a small write, so call it
/// from where the call itself was made. A log that cannot be written costs
/// only the accounting.
pub fn record(call: Call) {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    let call = Call {
        program: installed.program.to_owned(),
        gh_identity: (call.gh && call.resource == GRAPHQL).then(gh_identity),
        ..call
    };
    let _ = append(&installed.dir, &call);
}

fn append(dir: &Path, call: &Call) -> io::Result<()> {
    crate::private::create_dir(dir)?;
    let path = dir.join(FILE);
    if fs::metadata(&path).is_ok_and(|log| log.len() >= MAX_LOG) {
        // Another program may do the same now; the later rename then moves a
        // log just begun, which loses old accounting and nothing else.
        let _ = fs::rename(&path, dir.join(OLDER));
    }
    let mut line = serde_json::to_vec(call)?;
    line.push(b'\n');
    // One write, so lines of programs writing at once never mix.
    crate::private::open_append(&path)?.write_all(&line)
}

fn gh_identity() -> String {
    crate::pull_looks::identity(|name| std::env::var_os(name))
}

/// Reads what was logged since the last look. Blocks for it.
fn refresh(dir: &Path, use_gh: bool) {
    let mut log = lock(&LOG);
    let log = log.get_or_insert_with(|| Log::new(dir));
    if log.poll(Instant::now(), || use_gh.then(gh_identity)) {
        lock(&KNOWN).budget = Some(log.budget.clone());
    }
}

/// How fast to ask GitHub as `account`, or as this process's `gh` sign-in. Looks at
/// the log at most once a second, and blocks for it: on a UI thread, use
/// [`glance`]. Full speed in a program that did not [`install`].
pub fn pace(account: Option<&str>) -> Pace {
    if let Some(installed) = INSTALLED.get() {
        refresh(&installed.dir, account.is_none());
    }
    known_pace(account)
}

/// [`pace`] as last known, for a UI thread: the log is read on a thread of
/// its own, for the next glance.
pub fn glance(account: Option<&str>) -> Pace {
    refresh_behind();
    known_pace(account)
}

fn known_pace(account: Option<&str>) -> Pace {
    let known = lock(&KNOWN);
    let budget = known.budget.as_ref();
    budget.map_or_else(Pace::default, |budget| budget.pace(account, now_ms()))
}

fn refresh_behind() {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    let now = Instant::now();
    {
        let mut known = lock(&KNOWN);
        if known.next.is_some_and(|next| now < next) {
            return;
        }
        known.next = Some(now + budget::LOOK_EVERY);
    }
    if READING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("sheprd-github-log".into())
        .spawn(|| {
            refresh(&installed.dir, false);
            READING.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        READING.store(false, Ordering::Release);
    }
}

/// Now, in Unix milliseconds.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

/// The allowance of `account` that runs out first, as every program here last
/// heard of it. Never blocks, as [`glance`].
pub fn tightest(account: &str) -> Option<Left> {
    refresh_behind();
    let known = lock(&KNOWN);
    let counter = known.budget.as_ref()?.tightest(account, now_ms())?;
    Some(counter.left)
}

/// `query`, in a program that did [`install`] also asking what it costs and
/// what is left. A mutation, which cannot ask that, stays as it is.
pub fn metered(query: &str) -> Cow<'_, str> {
    match INSTALLED.get() {
        Some(_) => Cow::Owned(with_budget(query)),
        None => Cow::Borrowed(query),
    }
}

fn with_budget(query: &str) -> String {
    let text = query.trim_start();
    let reads = text.starts_with("query") || text.starts_with('{');
    match query.find('{').filter(|_| reads) {
        Some(brace) => format!("{}{ASK}{}", &query[..=brace], &query[brace + 1..]),
        None => query.to_owned(),
    }
}

/// Take the viewer and cost out of the answer to a metered query. Enterprise
/// servers without rate limits can still identify the account that read it.
pub fn metering(answer: &mut Value) -> Option<Call> {
    let data = answer.get_mut("data")?.as_object_mut()?;
    let budget = data.remove("sheprdBudget").unwrap_or_default();
    let account = data
        .remove("sheprdAccount")
        .as_ref()
        .and_then(|account| account.pointer("/login")?.as_str())
        .map(str::to_ascii_lowercase);
    if budget.is_null() && account.is_none() {
        return None;
    }
    let number = |name: &str| budget.get(name).and_then(Value::as_u64);
    let reset = budget
        .get("resetAt")
        .and_then(Value::as_str)
        .and_then(unix_ms);
    let left = number("limit").zip(number("remaining")).zip(reset).map(
        |((limit, remaining), reset_ms)| Left {
            limit,
            remaining,
            used: number("used").unwrap_or(limit.saturating_sub(remaining)),
            reset_ms,
        },
    );
    Some(Call {
        at_ms: now_ms(),
        account,
        resource: GRAPHQL.to_owned(),
        cost: number("cost"),
        left,
        ..Call::default()
    })
}

/// Logs the answer `gh` gave `source`'s [`metered`] query, taking what it
/// says of the allowance out of it.
pub fn record_gh(source: &str, answer: &mut Value) {
    let call = gh_call(source, answer, std::env::var("GH_HOST").ok().as_deref());
    record(call);
}

fn gh_call(source: &str, answer: &mut Value, host: Option<&str>) -> Call {
    // Prefer the host GitHub reports, including when gh inferred it.
    let host = answer
        .pointer("/data/sheprdAccount/url")
        .and_then(Value::as_str)
        .and_then(|url| url.strip_prefix("https://"))
        .and_then(|url| url.split('/').next())
        .or(host)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let host = host.strip_suffix(":443").unwrap_or(&host);
    let mut call = metering(answer).unwrap_or_else(|| Call {
        at_ms: now_ms(),
        resource: GRAPHQL.to_owned(),
        ..Call::default()
    });
    if !matches!(host, "" | "github.com" | "api.github.com") {
        // Never put a URL, user info or an arbitrary environment value in the log.
        call.account = call
            .account
            .filter(|_| {
                host.len() <= 260
                    && host
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b".-:".contains(&c))
            })
            .map(|login| format!("{login}@{host}"));
    }
    Call {
        source: source.to_owned(),
        gh: true,
        ..call
    }
}

/// Records a REST command as one call, including a refusal that gh only
/// reports on stderr. REST failures do not spend the GraphQL allowance.
pub fn record_gh_rest(source: &str, error: Option<&str>) {
    record(gh_rest(source, error));
}

fn gh_rest(source: &str, error: Option<&str>) -> Call {
    Call {
        at_ms: now_ms(),
        source: source.to_owned(),
        gh: true,
        resource: "core".to_owned(),
        refused: error.is_some_and(is_refusal),
        ..Call::default()
    }
}

/// Logs that `gh` failed `source`'s call, saying `error`.
pub fn record_gh_failure(source: &str, error: &str) {
    record(Call {
        at_ms: now_ms(),
        source: source.to_owned(),
        gh: true,
        resource: GRAPHQL.to_owned(),
        refused: is_refusal(error),
        ..Call::default()
    });
}

/// Whether `error`, in `gh`'s words, says the allowance is spent.
pub fn is_refusal(error: &str) -> bool {
    error.to_ascii_lowercase().contains("rate limit")
}

/// GitHub's `2026-12-28T18:30:00Z` as Unix milliseconds.
fn unix_ms(text: &str) -> Option<u64> {
    let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
    let mut date = date.splitn(3, '-').map(str::parse::<i64>);
    let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let mut time = time.splitn(3, ':').map(str::parse::<u64>);
    let (hour, minute, second) = (time.next()?.ok()?, time.next()?.ok()?, time.next()?.ok()?);
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Days since 1970 of a proleptic Gregorian date, counting years from
    // March so a leap day comes last.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let days = u64::try_from(days).ok()?;
    Some((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000)
}
