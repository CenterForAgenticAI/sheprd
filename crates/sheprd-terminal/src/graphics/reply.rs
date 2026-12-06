//! What a kitty graphics command answers, as kitty and Ghostty answer it:
//! `OK` or an error, only for a command naming its image (`i`), and as
//! quiet as the command asks (`q=1` keeps errors only, `q=2` nothing).
//!
//! Programs such as `kitten icat` ask with `a=q` before they draw, and
//! treat silence as a terminal without images. herdr-core hands those
//! questions to the viewer that drives the terminal and waits for its
//! answer, so the viewer has to give one.

/// Answers kept until the viewer takes them; a program flooding commands
/// gets no more, as a terminal would never fall that far behind.
pub(super) const MAX_REPLIES: usize = 32;

/// Why a command did nothing, in the program's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    /// A file, temporary file, or shared memory the program names: never
    /// read, so the program sends the image in the stream instead.
    Medium,
    /// Neither PNG nor raw RGB or RGBA.
    Format,
    /// Not base64, a PNG without its header, or bytes that do not inflate.
    Data,
    /// Raw pixels that do not fill their stated size.
    Short,
    /// Wider or taller than any viewer shows, or more bytes than it keeps.
    TooBig,
    /// Placing an image no transmission left.
    Missing,
    /// A source rectangle starting outside its image, which shows nothing.
    Outside,
}

impl Refusal {
    fn message(self) -> &'static str {
        match self {
            Self::Medium => "EINVAL:unsupported transmission medium",
            Self::Format => "EINVAL:unknown image format",
            Self::Data => "EINVAL:invalid image data",
            Self::Short => "ENODATA:insufficient image data",
            Self::TooBig => "EFBIG:image too large",
            Self::Missing => "ENOENT:image not found",
            Self::Outside => "EINVAL:source rectangle outside the image",
        }
    }
}

/// The answer to a command with image `id`, placement `placement` and
/// quietness `quiet`; none when it names no image or asks for silence.
pub(super) fn answer(
    id: u32,
    placement: u32,
    quiet: u32,
    outcome: Result<(), Refusal>,
) -> Option<Vec<u8>> {
    if id == 0 {
        return None;
    }
    let message = match outcome {
        Ok(()) if quiet == 0 => "OK",
        Err(refusal) if quiet <= 1 => refusal.message(),
        _ => return None,
    };
    let placement = if placement == 0 {
        String::new()
    } else {
        format!(",p={placement}")
    };
    Some(format!("\x1b_Gi={id}{placement};{message}\x1b\\").into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_name_the_image_and_keep_as_quiet_as_asked() {
        assert_eq!(
            answer(31, 0, 0, Ok(())).as_deref(),
            Some(&b"\x1b_Gi=31;OK\x1b\\"[..])
        );
        assert_eq!(
            answer(7, 2, 1, Err(Refusal::Missing)).as_deref(),
            Some(&b"\x1b_Gi=7,p=2;ENOENT:image not found\x1b\\"[..])
        );
        assert_eq!(answer(31, 0, 1, Ok(())), None);
        assert_eq!(answer(31, 0, 2, Err(Refusal::Data)), None);
        assert_eq!(answer(0, 0, 0, Ok(())), None, "anonymous images");
    }
}
