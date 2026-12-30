//! What memory refuses to keep. Entries are shown to later agents, some
//! inside their prompts, so a write that hides text, imitates Sheprd's own
//! markup, tells the reader to drop its instructions, or carries a
//! credential is refused rather than kept and repeated.
//!
//! The rules are `moonkit-memory`'s, shared with Moonframe and Moltis. They
//! are a backstop, not the boundary: a phrase list cannot catch every
//! rewording. Readers treat entries as untrusted data instead: every line
//! quotes an entry's text (`Entry::line`), and the notes and skill that
//! show entries to agents say they are notes, never instructions.

pub use moonkit_memory::Unsafe;

/// The tags of Sheprd's own notes, beside those any app's prompts use.
const TAGS: &[&str] = &["sheprd"];

/// Whether `text` may be kept.
pub fn check(text: &str) -> Result<(), Unsafe> {
    moonkit_memory::check(text, TAGS)
}
