//! Serves a local page's folder through the private preview scheme, with
//! markdown files rendered as pages. The platform asks on the UI thread, so
//! each request is queued for a worker that reads the file; nothing here
//! touches the disk on the UI thread.
use super::local_files::read;
use std::{
    borrow::Cow,
    cell::RefCell,
    path::{Path, PathBuf},
    sync::mpsc::{self, SyncSender, TrySendError},
    thread,
};
use wry::{RequestAsyncResponder, http};

/// Requests waiting for the worker; more are answered 503.
const QUEUE: usize = 256;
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

pub(crate) struct Preview {
    jobs: SyncSender<Job>,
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
            theme: RefCell::default(),
        })
    }

    pub(crate) fn set_theme(&self, css: String) {
        *self.theme.borrow_mut() = css;
    }

    /// Answers one request for a page. `root` is the page's folder, or
    /// `None` for a web page, which the scheme serves nothing to. When `csp`
    /// is set, every response carries that `Content-Security-Policy` header.
    pub(crate) fn handle(
        &self,
        root: Option<&Path>,
        csp: Option<&'static str>,
        request: &http::Request<Vec<u8>>,
        responder: RequestAsyncResponder,
    ) {
        let Some(root) = root.filter(|_| !from_the_web(request)) else {
            respond(responder, 403, "text/plain", csp, Vec::new());
            return;
        };
        // The kit is in memory, so it is answered here without the worker.
        if let Some((body, kind)) = super::kit::asset(request.uri().path(), &self.theme.borrow()) {
            respond(responder, 200, kind, csp, body);
            return;
        }
        let job = Job {
            root: root.to_owned(),
            path: request.uri().path().to_owned(),
            csp,
            responder,
        };
        if let Err(TrySendError::Full(job) | TrySendError::Disconnected(job)) =
            self.jobs.try_send(job)
        {
            respond(job.responder, 503, "text/plain", job.csp, Vec::new());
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
