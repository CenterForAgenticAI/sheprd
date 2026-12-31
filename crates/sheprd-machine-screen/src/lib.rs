//! Bounded SHFM frame headers, SHCF configuration, and viewer pacing.
//!
//! Validate the header before allocating a payload. JPEG geometry checks are
//! a preflight only. Bound the actual decoder too. The caller owns the
//! handshake, transport deadlines, and authorization for each viewer.
//!
//! [`rfb`] shows the screen of a QEMU machine on this computer instead, over
//! its private socket.

mod codec;
mod error;
#[cfg(unix)]
pub mod rfb;
pub use codec::*;
pub use error::Error as ScreenError;
pub use error::{Error, Result};
