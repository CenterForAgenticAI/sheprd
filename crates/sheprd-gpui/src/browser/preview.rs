//! Serves a page's folder through the private preview scheme, with
//! markdown files rendered as pages: a local folder, or one on another host
//! (`host_file`). The platform asks on the UI thread, so each request is
//! queued for a worker that reads or fetches the file; nothing here touches
//! the disk or a connection on the UI thread.
use super::host_file::{self, HostFile, PageBudget};
use super::local_files::{ServedFile, read};
use sheprd_client::ConnectTarget;
use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
};
use wry::{RequestAsyncResponder, http};

/// Requests waiting for the worker; more are answered 503.
const QUEUE: usize = 256;
/// Requests waiting for a host's files, across a window's pages; more are
/// answered 503.
const HOST_QUEUE: usize = 64;
/// Files fetched from hosts at once, each over its host's shared channel.
const HOST_WORKERS: usize = 4;
/// Origins that belong to the preview scheme itself.
const PREVIEW_ORIGINS: [&str; 3] = [
    "herdr-preview://localhost",
    "http://herdr-preview.localhost",
    "https://herdr-preview.localhost",
];

/// Content security policy header name.
// i18n: data
const CSP_HEADER: &str = "Content-Security-Policy";

/// Content security policy for an auto-loaded chat page: keeps it to inline
/// code, data, and the preview scheme's own files, with no web hosts, frames,
/// or form posts. Sent as an HTTP response header so the page's HTML cannot
/// parse around or swallow it.
// i18n: data
pub(crate) const OFFLINE_CSP: &str = "default-src 'none'; \
    script-src 'self' 'unsafe-inline' 'unsafe-eval' herdr-preview: http://herdr-preview.localhost https://herdr-preview.localhost blob:; \
    style-src 'self' 'unsafe-inline' herdr-preview: http://herdr-preview.localhost https://herdr-preview.localhost; \
    img-src 'self' data: blob: herdr-preview: http://herdr-preview.localhost https://herdr-preview.localhost; \
    font-src 'self' data: herdr-preview: http://herdr-preview.localhost https://herdr-preview.localhost; \
    media-src 'self' data: blob: herdr-preview: http://herdr-preview.localhost https://herdr-preview.localhost; \
    worker-src blob:; base-uri 'none'; form-action 'none'";

/// Runs at document start on auto-loaded offline chat pages to disable WebRTC
/// network channels (STUN/TURN) that `Content-Security-Policy` does not govern.
// i18n: data
pub(crate) const OFFLINE_SCRIPT: &str = "\
(function(){\
var n=['RTCPeerConnection','webkitRTCPeerConnection','mozRTCPeerConnection','RTCIceGatherer'];\
for(var i=0;i<n.length;i++){\
try{Object.defineProperty(globalThis,n[i],{value:undefined,writable:false,configurable:false});}catch(_){}\
}\
})();";

struct Job {
    root: PathBuf,
    path: String,
    csp: Option<&'static str>,
    responder: RequestAsyncResponder,
}

/// The folder a page may read.
pub(crate) enum Folder {
    Local(PathBuf),
    Host(HostSource),
}

/// A page's folder on another host, with what its current load fetched.
/// Dropped with the page, which stops its fetches still running.
pub(crate) struct HostSource(Arc<HostPage>);

struct HostPage {
    target: ConnectTarget,
    root: String,
    budget: PageBudget,
    closed: AtomicBool,
}

impl HostSource {
    pub(crate) fn new(target: ConnectTarget, file: &HostFile) -> Self {
        Self(Arc::new(HostPage {
            target,
            root: file.served().0.to_owned(),
            budget: PageBudget::default(),
            closed: AtomicBool::new(false),
        }))
    }

    /// What tells the page's budget that the page loads again.
    pub(crate) fn loads(&self) -> PageLoads {
        PageLoads(Arc::downgrade(&self.0))
    }
}

impl Drop for HostSource {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Release);
    }
}

/// Starts a new budget when a host's page loads at the top level or reloads.
#[derive(Clone)]
pub(crate) struct PageLoads(Weak<HostPage>);

impl PageLoads {
    pub(crate) fn started(&self) {
        if let Some(page) = self.0.upgrade() {
            page.budget.start_load();
        }
    }
}

impl HostPage {
    /// Fetches `path` within what is left of `load`'s budget.
    fn fetch(&self, path: &str, load: u64) -> Result<ServedFile, u16> {
        let reserved = self.budget.reserve(load)?;
        let max = reserved.bytes;
        let served = host_file::fetch(&self.target, &self.root, path, max, &self.closed);
        let used = served
            .as_ref()
            .map_or(0, |served| served.bytes.len() as u64);
        self.budget.settle(reserved, used);
        served
    }
}

struct HostJob {
    page: Arc<HostPage>,
    path: String,
    /// The page's load when the request was made, whose budget it spends.
    load: u64,
    csp: Option<&'static str>,
    responder: RequestAsyncResponder,
}

/// Starts the workers that fetch hosts' files, sharing one bounded queue.
fn start_host_workers() -> std::io::Result<SyncSender<HostJob>> {
    let (jobs, queue) = mpsc::sync_channel::<HostJob>(HOST_QUEUE);
    let queue = Arc::new(Mutex::new(queue));
    for index in 0..HOST_WORKERS {
        let queue = queue.clone();
        thread::Builder::new()
            .name(format!("browser-host-page-{index}"))
            .spawn(move || serve_host_jobs(&queue))?;
    }
    Ok(jobs)
}

/// Ends when the window's pages, and with them the sender, are gone.
fn serve_host_jobs(queue: &Mutex<Receiver<HostJob>>) {
    loop {
        let job = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = job else {
            return;
        };
        if job.page.closed.load(Ordering::Acquire) {
            respond(job.responder, 503, "text/plain", job.csp, Vec::new());
            continue;
        }
        match job.page.fetch(&job.path, job.load) {
            Ok(served) => respond(
                job.responder,
                200,
                served.content_type,
                job.csp,
                served.bytes,
            ),
            Err(status) => respond(job.responder, status, "text/plain", job.csp, Vec::new()),
        }
    }
}

pub(crate) struct Preview {
    jobs: SyncSender<Job>,
    /// Started with the first page from another host.
    host_jobs: OnceCell<SyncSender<HostJob>>,
    /// The kit's `theme.css`, following the window's theme.
    theme: RefCell<String>,
}

fn build_response(
    status: u16,
    content_type: &str,
    csp: Option<&str>,
    body: Vec<u8>,
) -> Result<http::Response<Cow<'static, [u8]>>, http::Error> {
    let mut builder = http::Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, content_type)
        .header(http::header::CACHE_CONTROL, "no-store")
        // i18n: data
        .header("X-Content-Type-Options", "nosniff");
    if let Some(policy) = csp {
        builder = builder.header(CSP_HEADER, policy);
    }
    builder.body(Cow::Owned(body))
}

fn respond(
    responder: RequestAsyncResponder,
    status: u16,
    content_type: &str,
    csp: Option<&str>,
    body: Vec<u8>,
) {
    match build_response(status, content_type, csp, body) {
        Ok(response) => responder.respond(response),
        Err(error) => tracing::debug!(%error, "Preview response failed"),
    }
}

/// Whether a request comes from a web page rather than from the local page
/// itself or a navigation: a site must not load the folder's files.
fn from_the_web(request: &http::Request<Vec<u8>>) -> bool {
    [http::header::ORIGIN, http::header::REFERER]
        .into_iter()
        .filter_map(|name| request.headers().get(name))
        .filter_map(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && *value != "null")
        .any(|value| {
            !PREVIEW_ORIGINS.iter().any(|origin| {
                value
                    .strip_prefix(origin)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        })
}

impl Preview {
    pub(crate) fn start() -> std::io::Result<Self> {
        let (jobs, queue) = mpsc::sync_channel::<Job>(QUEUE);
        // Ends when the window's pages, and with them the sender, are gone.
        thread::Builder::new()
            .name("browser-preview".into())
            .spawn(move || {
                for job in queue {
                    match read(&job.root, &job.path) {
                        Ok(served) => respond(
                            job.responder,
                            200,
                            served.content_type,
                            job.csp,
                            served.bytes,
                        ),
                        Err(status) => {
                            respond(job.responder, status, "text/plain", job.csp, Vec::new())
                        }
                    }
                }
            })?;
        Ok(Self {
            jobs,
            host_jobs: OnceCell::new(),
            theme: RefCell::default(),
        })
    }

    pub(crate) fn set_theme(&self, css: String) {
        *self.theme.borrow_mut() = css;
    }

    /// Answers one request for a page. `folder` is the page's folder, or
    /// `None` for a web page, which the scheme serves nothing to. When `csp`
    /// is set, every response carries that `Content-Security-Policy` header.
    pub(crate) fn handle(
        &self,
        folder: Option<&Folder>,
        csp: Option<&'static str>,
        request: &http::Request<Vec<u8>>,
        responder: RequestAsyncResponder,
    ) {
        let Some(folder) = folder.filter(|_| !from_the_web(request)) else {
            respond(responder, 403, "text/plain", csp, Vec::new());
            return;
        };
        // The kit is in memory, so it is answered here without the worker.
        if let Some((body, kind)) = super::kit::asset(request.uri().path(), &self.theme.borrow()) {
            respond(responder, 200, kind, csp, body);
            return;
        }
        let path = request.uri().path().to_owned();
        match folder {
            Folder::Local(root) => {
                let job = Job {
                    root: root.clone(),
                    path,
                    csp,
                    responder,
                };
                if let Err(TrySendError::Full(job) | TrySendError::Disconnected(job)) =
                    self.jobs.try_send(job)
                {
                    respond(job.responder, 503, "text/plain", job.csp, Vec::new());
                }
            }
            Folder::Host(page) => {
                let jobs = match self.host_jobs.get() {
                    Some(jobs) => jobs,
                    None => match start_host_workers() {
                        Ok(jobs) => self.host_jobs.get_or_init(|| jobs),
                        Err(error) => {
                            tracing::warn!(%error, "Could not start the host page workers");
                            respond(responder, 503, "text/plain", csp, Vec::new());
                            return;
                        }
                    },
                };
                let job = HostJob {
                    page: page.0.clone(),
                    path,
                    load: page.0.budget.load(),
                    csp,
                    responder,
                };
                if let Err(TrySendError::Full(job) | TrySendError::Disconnected(job)) =
                    jobs.try_send(job)
                {
                    respond(job.responder, 503, "text/plain", job.csp, Vec::new());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn offline_responses_carry_content_security_policy_header() {
        let offline = build_response(
            200,
            "text/html; charset=utf-8",
            Some(OFFLINE_CSP),
            // i18n: data
            b"<!DOCTYPE html SYSTEM 'x>y'><img src=\"https://evil.test/pixel\">".to_vec(),
        )
        .unwrap();
        let header = offline
            .headers()
            .get(CSP_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap();
        assert_eq!(header, OFFLINE_CSP);
        assert!(header.contains("default-src 'none'"));
        assert!(header.contains("base-uri 'none'"));
        assert!(header.contains("form-action 'none'"));

        let normal =
            build_response(200, "text/html; charset=utf-8", None, b"<p>hi</p>".to_vec()).unwrap();
        assert!(normal.headers().get(CSP_HEADER).is_none());
    }

    #[test]
    fn web_pages_cannot_load_local_files() {
        let request = |header: Option<(&str, &str)>| {
            let mut builder = http::Request::builder().uri("herdr-preview://localhost/a.js");
            if let Some((name, value)) = header {
                builder = builder.header(name, value);
            }
            builder.body(Vec::new()).unwrap()
        };
        assert!(!from_the_web(&request(None)));
        assert!(!from_the_web(&request(Some((
            "Referer",
            "herdr-preview://localhost/index.html"
        )))));
        assert!(!from_the_web(&request(Some((
            "Origin",
            "http://herdr-preview.localhost"
        )))));
        assert!(!from_the_web(&request(Some(("Origin", "null")))));
        assert!(from_the_web(&request(Some((
            "Referer",
            "https://evil.test/"
        )))));
        assert!(from_the_web(&request(Some((
            "Origin",
            "https://evil.test"
        )))));
        assert!(from_the_web(&request(Some((
            "Origin",
            "http://herdr-preview.localhost.evil.test"
        )))));
    }
}
