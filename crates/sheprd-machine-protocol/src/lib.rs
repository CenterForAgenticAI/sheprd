//! The contract with Sheprd Agent, spoken by both `macos/sheprd-machine-agent/`
//! and `linux/sheprd-machine-agent/`: JSON requests and replies, each
//! prefixed by a 4-byte big-endian length. The caller owns the transport.

use base64::Engine as _;
use serde::{Deserialize, Serialize};

pub use moonkit_machine::{
    AgentCapabilities, Done, Error, Exec, FrameReply, Hello, MACHINE_TYPE_GAP_MS,
    MACHINE_TYPE_SECONDS, MAX_MACHINE_SCROLL_DELTA, MAX_MACHINE_TYPE_CHARS, MAX_REPLY,
    MachineButton, MachineModifier, PORT, Refusal, Request, Result, StreamReply, exchange,
    exchange_with_auth, parse, parse_value, png_size, read_reply,
};

/// Keep the field-based API and inherent strict decoder for existing gateways.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub png: String,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    /// Decode the screenshot and check its header against the declared size.
    /// This does not decode pixels or verify the complete PNG.
    pub fn decode_png(&self) -> Result<Vec<u8>> {
        let png = base64::engine::general_purpose::STANDARD
            .decode(&self.png)
            .map_err(|error| Error::Picture(Box::new(error)))?;
        if png_size(&png) != Some((self.width, self.height)) {
            return Err(Error::NotPng);
        }
        Ok(png)
    }
}
