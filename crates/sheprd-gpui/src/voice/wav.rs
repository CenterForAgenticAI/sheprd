//! Streamed 16-bit PCM WAV, which the providers that send raw samples
//! arrive as. Rodio is built with MP3 alone, so these are read here and
//! played as samples, starting with the first ones to arrive.
use super::Error;
use std::io::{self, Read};

use moonkit_voice::wav::{StreamHeader, stream_header};
pub(super) use moonkit_voice::wav::{floats, is_wav};

/// Sheprd uses the maximum length for both live RIFF and data chunks.
pub(super) fn header(rate: u32, channels: u16) -> Vec<u8> {
    let mut bytes = moonkit_voice::wav::header(rate, channels);
    bytes[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    bytes
}

/// Read exactly through the data chunk header. Do not wait for samples or
/// consume bytes beyond a finished file's declared length.
pub(super) fn read_header(
    mut prefix: Vec<u8>,
    reader: &mut impl Read,
) -> Result<StreamHeader, Error> {
    loop {
        let mut chunk = [0; 8];
        reader.read_exact(&mut chunk).map_err(Error::Stream)?;
        prefix.extend_from_slice(&chunk);
        if &chunk[..4] == b"data" {
            return stream_header(&prefix).ok().flatten().ok_or(Error::NoAudio);
        }
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as usize;
        let start = prefix.len();
        let end = start.saturating_add(size).saturating_add(size % 2);
        if end > 12 + 64 * 1024 {
            return Err(Error::NoAudio);
        }
        prefix.resize(end, 0);
        reader
            .read_exact(&mut prefix[start..])
            .map_err(Error::Stream)?;
    }
}

/// Fills `buffer` as far as the stream allows, returning how much it
/// read: less only at the end.
pub(super) fn fill(reader: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
    Ok(filled)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{Error, floats, header, is_wav};
    fn read_header(
        reader: &mut impl std::io::Read,
    ) -> Result<moonkit_voice::wav::StreamHeader, Error> {
        super::read_header(b"RIFF\0\0\0\0WAVE".to_vec(), reader)
    }

    #[test]
    fn reads_back_the_header_it_writes() {
        let file = header(24_000, 1);
        assert_eq!(file.len(), 44);
        assert!(is_wav(&file));
        let format = read_header(&mut &file[12..]).unwrap();
        assert_eq!(format.data_bytes, u32::MAX);
        assert_eq!((format.channels, format.rate), (1, 24_000));
        assert_eq!(
            floats(&[1, 0, 0xFF, 0x7F]),
            [1.0 / 32768.0, 32767.0 / 32768.0]
        );
    }

    #[test]
    fn skips_other_chunks_before_the_samples() {
        let mut file = header(16_000, 1);
        // A LIST chunk of odd size, with its pad byte, before "data".
        let list = [b"LIST".as_slice(), &3u32.to_le_bytes(), b"abc\0"].concat();
        file.splice(36..36, list);
        file.extend([1, 0]);
        let mut rest = &file[12..];
        let format = read_header(&mut rest).unwrap();
        assert_eq!(format.rate, 16_000);
        assert_eq!(rest, [1, 0]);
    }

    #[test]
    fn refuses_what_it_cannot_play() {
        let mut float = header(24_000, 1);
        float[20] = 3;
        assert!(matches!(
            read_header(&mut &float[12..]),
            Err(Error::NoAudio)
        ));
        let headless = &header(24_000, 1)[12..36];
        assert!(matches!(
            read_header(&mut &headless[..]),
            Err(Error::Stream(_))
        ));
        let mut huge = header(24_000, 1);
        huge.splice(
            36..36,
            [b"junk".as_slice(), &u32::MAX.to_le_bytes()].concat(),
        );
        assert!(matches!(read_header(&mut &huge[12..]), Err(Error::NoAudio)));
    }
}
