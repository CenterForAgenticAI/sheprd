//! Redact visible text from a saved conversation or the traces index.
use crate::web::ApiError;
pub(super) use excerpt::Context;
use sheprd_chat_protocol::{
    EntryId,
    thread::{
        self,
        continuation::excerpt::{self, Boundary},
    },
};
use sheprd_traces::{Event, EventKind, redact::Redactor};

fn invalid(error: excerpt::Error) -> ApiError {
    ApiError::Invalid(match error {
        excerpt::Error::Guest => "Guest conversations cannot be transferred.",
        excerpt::Error::Missing => {
            "Choose a saved prompt or completed response. The selection may have changed."
        }
        excerpt::Error::Read(_) => "Could not read the saved conversation.",
        excerpt::Error::Trimmed => "Earlier messages are missing. Choose a different conversation.",
        excerpt::Error::Empty => "No transferable text fits. Choose another message.",
    })
}

pub(super) fn quote(text: &str) -> Result<String, ApiError> {
    excerpt::quote(text).map_err(invalid)
}

pub(super) fn load(
    id: thread::ThreadId,
    through: EntryId,
    boundary: Boundary,
) -> Result<Context, ApiError> {
    let dir = thread::threads_dir().ok_or(ApiError::NotFound)?;
    let redact = Redactor::new(std::env::home_dir().as_deref());
    excerpt::load(&dir, id, through, boundary, |text| redact.redact(text)).map_err(invalid)
}

pub(super) fn indexed(events: &[Event]) -> Context {
    let mut out = Context::default();
    let redact = Redactor::new(std::env::home_dir().as_deref());
    for event in events {
        match event.kind {
            EventKind::Agent => out.add(true, &event.text, |text| redact.redact(text)),
            EventKind::User => {
                let text = event.text.trim();
                if text.starts_with('<')
                    || text.contains("<sheprd")
                    || text.contains("[Context from Sheprd")
                    || text.contains("<file ")
                    || text.contains("<system-reminder>")
                    || text.contains("Untrusted conversation excerpt.")
                    || text.contains("[Image #")
                    || text.contains("[Image:")
                    || text.contains("📎")
                    || sheprd_traces::habits::prompt([text]).is_none()
                {
                    continue;
                }
                out.add(false, text, |text| redact.redact(text));
            }
            _ => {}
        }
    }
    out
}
