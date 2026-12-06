//! The daemon's log: this crate's events, one line each on standard error,
//! which the service writes to the daemon's log file. Debug lines stay out
//! unless `SHEPRD_NOTIFY_DEBUG` is set.

use std::{fmt::Write as _, io::Write as _};
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context, prelude::*};

/// Installs the log; a second call, or a subscriber already set, changes
/// nothing.
pub fn init() {
    let lowest = if std::env::var_os("SHEPRD_NOTIFY_DEBUG").is_some() {
        Level::DEBUG
    } else {
        Level::INFO
    };
    let _ = tracing::subscriber::set_global_default(
        tracing_subscriber::registry().with(Stderr { lowest }),
    );
}

struct Stderr {
    lowest: Level,
}

impl<S: Subscriber> Layer<S> for Stderr {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() > self.lowest || !meta.target().starts_with("sheprd_notify") {
            return;
        }
        let mut line = Line::default();
        event.record(&mut line);
        let _ = writeln!(
            std::io::stderr().lock(),
            "{} {}{}",
            meta.level(),
            line.message,
            line.fields
        );
    }
}

#[derive(Default)]
struct Line {
    message: String,
    fields: String,
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.fields, " {}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.fields, " {}={value}", field.name());
        }
    }
}
