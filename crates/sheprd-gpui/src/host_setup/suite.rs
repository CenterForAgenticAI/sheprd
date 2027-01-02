//! The same per-user installation for Add Device and later repairs.
// i18n: migrated
use crate::host_setup::{
    install::{self, Failed},
    plan::{self, Cell, Item, Method, Wanted},
    survey::Survey,
};
use crate::{
    host_build::Platform,
    i18n::fl,
    remote_update::APP_CANDIDATES,
    teleport::{Host, Step},
};
use sheprd_client::{ScriptLimits, shell_quote};
use sheprd_updater::SuiteArchive;
use std::{
    fs::File,
    io::{self, Read},
    sync::atomic::AtomicBool,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Checking,
    Core,
    Chats,
    Download(u64),
    Transfer(u64),
    Installing,
}

impl Status {
    pub(crate) fn label(self) -> String {
        match self {
            Self::Core => fl!("host-setup-suite-core"),
            Self::Chats => fl!("host-setup-suite-chats"),
            Self::Checking => fl!("host-setup-suite-checking"),
            Self::Download(percent) => fl!("host-setup-suite-download", percent = percent),
            Self::Transfer(percent) => fl!("host-setup-suite-transfer", percent = percent),
            Self::Installing => fl!("host-setup-suite-install"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Host(#[from] crate::teleport::Error),
    #[error(transparent)]
    Read(#[from] sheprd_client::Error),
    #[error(transparent)]
    Platform(#[from] crate::host_build::Error),
    #[error(transparent)]
    Release(#[from] sheprd_updater::Error),
    #[error(transparent)]
    File(#[from] io::Error),
    #[error("Installing the full suite requires a signed Sheprd release")]
    Development,
    #[error("Linux setup needs dpkg-deb, bsdtar, or tar with zstd")]
    Extractor,
}

pub(crate) fn discovery() -> String {
    format!(
        // i18n: data
        r#"has_sheprd() {{
  for program in {APP_CANDIDATES}; do
    if command -v "$program" >/dev/null 2>&1; then return 0; fi
  done
  return 1
}}
"#
    )
}

// Only an approved setup may recreate links. Update checks can run the
// managed binary directly even before the launcher is repaired.
fn installer() -> String {
    discovery() + include_str!("suite/repair.sh")
}

fn archive(system: &str, extractor: &str) -> Result<(SuiteArchive, String), Error> {
    let platform = Platform::parse(system)?;
    if platform.os == "macos" {
        return Ok((SuiteArchive::Mac, "universal-apple-darwin".into()));
    }
    let kind = match extractor {
        "deb" => SuiteArchive::Deb,
        "arch" => SuiteArchive::Arch,
        _ => return Err(Error::Extractor),
    };
    Ok((kind, format!("{}-unknown-linux-gnu", platform.arch)))
}

fn script(kind: SuiteArchive, digest: &str) -> String {
    let format = match kind {
        SuiteArchive::Mac => "mac",
        SuiteArchive::Deb => "deb",
        SuiteArchive::Arch => "arch",
    };
    format!(
        "{}format={format}\nsum={}\n{}",
        installer(),
        shell_quote(digest),
        include_str!("suite/install.sh")
    )
}

/// The latest measurement wins even if the foreground thread is busy.
pub(crate) type Reporter = async_channel::Sender<Status>;

fn report(tx: &Reporter, status: Status) {
    let _ = tx.force_send(status);
}

fn percent(count: u64, total: u64) -> u64 {
    count
        .saturating_mul(100)
        .checked_div(total)
        .unwrap_or_default()
        .min(100)
}

struct Transfer<'a> {
    file: File,
    size: u64,
    sent: u64,
    tx: &'a Reporter,
}

impl Read for Transfer<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read(buf)?;
        let before = percent(self.sent, self.size);
        self.sent += count as u64;
        let now = percent(self.sent, self.size);
        if self.sent == self.size {
            report(self.tx, Status::Installing);
        } else if now != before {
            report(self.tx, Status::Transfer(now));
        }
        Ok(count)
    }
}

#[derive(Debug)]
pub(crate) struct AddFailure(Vec<(Item, Failed)>);

impl crate::i18n::Localize for AddFailure {
    fn localize(&self) -> String {
        use std::fmt::Write;
        let mut message = String::new();
        for (item, error) in &self.0 {
            let name = crate::host_setup::view::item_text(*item, None);
            let detail = crate::notifications::safe_text(&error.localize(), 180);
            let _ = writeln!(message, "{name}: {detail}");
        }
        message
    }
}

/// The SSH form approves the suite only. An existing desktop may still
/// lack a compatible chat helper or terminal server.
pub(crate) fn on_add(
    target: &sheprd_client::ConnectTarget,
    cancel: &AtomicBool,
    tx: &Reporter,
) -> Result<(), AddFailure> {
    let suite_failed = |error| AddFailure(vec![(Item::Suite, error)]);
    let host = Host::new(target).map_err(|err| suite_failed(Failed::Suite(Error::Host(err))))?;
    let survey =
        install::survey(&host, None, cancel).map_err(|err| suite_failed(Failed::Script(err)))?;
    if survey.missing_suite {
        return install(&host, cancel, tx).map_err(|err| suite_failed(Failed::Suite(err)));
    }
    install_tools(&survey, cancel, tx, |item, method| {
        install::install(target, &host, item, method, &[], cancel, tx)
    })
}

fn install_tools(
    survey: &Survey,
    cancel: &AtomicBool,
    tx: &Reporter,
    mut apply: impl FnMut(Item, Method) -> Result<(), Failed>,
) -> Result<(), AddFailure> {
    let mut failures = Vec::new();
    for (item, cell) in plan::plan(&Wanted::default(), survey) {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            break;
        }
        let status = match item {
            Item::Chats => Status::Chats,
            Item::Core => Status::Core,
            _ => continue,
        };
        let result = match cell {
            Cell::Have => continue,
            Cell::Blocked(need) => Err(Failed::Blocked(need)),
            Cell::Install(method) => {
                report(tx, status);
                apply(item, method)
            }
        };
        if let Err(error) = result {
            failures.push((item, error));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(AddFailure(failures))
    }
}

pub(crate) fn install(host: &Host, cancel: &AtomicBool, tx: &Reporter) -> Result<(), Error> {
    report(tx, Status::Checking);
    let probe = installer()
        // i18n: data
        + r#"if ready_or_repaired; then echo present; exit 0; fi
uname -sm
if command -v dpkg-deb >/dev/null 2>&1; then echo deb
elif command -v bsdtar >/dev/null 2>&1 || command -v zstd >/dev/null 2>&1; then echo arch
fi
"#;
    let out = host.capture(&probe, cancel)?;
    let text = String::from_utf8_lossy(&out);
    if text.trim() == "present" {
        return Ok(());
    }
    let mut lines = text.lines();
    let (kind, target) = archive(
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
    )?;
    if !crate::RELEASE_BUILD {
        return Err(Error::Development);
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("suite");
    let mut last = None;
    let digest =
        sheprd_updater::download_host_suite(kind, &target, &path, cancel, |count, total| {
            let now = percent(count, total);
            if last != Some(now) {
                report(tx, Status::Download(now));
                last = Some(now);
            }
        })?;
    let file = File::open(&path)?;
    let size = file.metadata()?.len();
    report(tx, Status::Transfer(0));
    host.run(
        Step::Transfer,
        &script(kind, &digest),
        Transfer {
            file,
            size,
            sent: 0,
            tx,
        },
        io::sink(),
        ScriptLimits {
            output: 64 * 1024,
            idle: Duration::from_secs(180),
        },
        cancel,
    )?;
    Ok(())
}

pub(crate) fn refresh(cx: &mut gpui::App) {
    for handle in crate::window::main_window::MainWindow::all(cx) {
        let _ = handle.update(cx, |view, _, cx| view.refresh_remote_updates(cx));
    }
    crate::commit_keys::CommitKeys::check(cx);
}

#[cfg(test)]
mod tests;
