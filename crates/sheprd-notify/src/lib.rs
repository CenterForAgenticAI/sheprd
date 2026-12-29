//! Desktop notifications about agents on this computer, shared by the app
//! and the `sheprd-notify` daemon, so a banner follows the same rules and
//! reads the same whoever posts it:
//!
//! - [`news`]: which status changes are news, the delay they wait out, and
//!   what is dropped meanwhile;
//! - [`text`]: the title, body, and tag of a notification;
//! - [`settings`]: Sheprd's own `[notifications]` settings;
//! - [`mutes`]: the mutes the app saved, as the daemon reads them;
//! - [`presence`]: the lock that tells the daemon the app is posting;
//! - [`keep`]: what tells the daemon the app runs, or was quit on purpose;
//! - [`clicks`]: the signed tags a link-borne click must carry.
//!
//! The daemon itself is this crate's binary. No GPUI or async runtime here.

pub mod clicks;
pub mod keep;
pub mod mutes;
pub mod news;
pub mod presence;
pub mod settings;
pub mod text;

pub use news::{Heard, News};
pub use settings::{Delivery, QuietHours, Settings};
