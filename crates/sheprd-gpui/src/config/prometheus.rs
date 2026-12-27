//! `[prometheus]`: where `[features] prometheus` serves its metrics.
use serde::Deserialize;
use std::num::NonZeroU16;

/// The port OpenTelemetry's Prometheus exporters use, and not Prometheus's
/// own 9090, which a computer that also runs it holds.
const DEFAULT_PORT: NonZeroU16 = match NonZeroU16::new(9464) {
    Some(port) => port,
    None => NonZeroU16::MIN,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PrometheusConfig {
    /// The port on 127.0.0.1. There is no address to set: the metrics have
    /// no password, so they are never served to another machine.
    pub port: NonZeroU16,
}

impl Default for PrometheusConfig {
    fn default() -> Self {
        Self { port: DEFAULT_PORT }
    }
}
