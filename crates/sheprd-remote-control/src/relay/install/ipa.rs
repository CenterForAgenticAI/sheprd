//! What an `.ipa` says of its app: its bundle id, version, and name, from
//! `Payload/NAME.app/Info.plist`. Just enough of ZIP (the central
//! directory, stored and deflated entries) and of property lists (binary
//! and XML, string values at the top level) for that one file.

use flate2::read::DeflateDecoder;
use sheprd_relay::install::{App, Platform};
use std::{
    fs::File,
    io::{self, Read, Seek as _, SeekFrom},
    path::Path,
};

/// The most an `Info.plist` may hold, unpacked.
const MAX_PLIST: u64 = 1024 * 1024;
/// How far from the end the ZIP's end record may start: its 22 bytes and
/// the longest comment.
const MAX_TAIL: u64 = 22 + 0xffff;

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// The app in the `.ipa` at `path`. Blocking.
pub(crate) fn app(path: &Path) -> io::Result<App> {
    let plist = read_zip_entry(
        &mut File::open(path)?,
        MAX_PLIST,
        is_info_plist,
        "no Payload/*.app/Info.plist: not an iOS app",
    )?;
    let field = |name: &str| string(&plist, name);
    let bundle = field("CFBundleIdentifier").ok_or_else(|| invalid("no CFBundleIdentifier"))?;
    let version = field("CFBundleShortVersionString")
        .or_else(|| field("CFBundleVersion"))
        .ok_or_else(|| invalid("no version"))?;
    let title = field("CFBundleDisplayName")
        .or_else(|| field("CFBundleName"))
        .unwrap_or_else(|| bundle.clone());
    let app = App {
        bundle,
        version,
        title,
        platform: Platform::Ios,
    };
    if app.is_valid() {
        Ok(app)
    } else {
        Err(invalid(
            "the app's bundle id, version, or name cannot be installed",
        ))
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(
        bytes.get(at..at + 2)?.try_into().ok()?,
    )))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from(u32::from_le_bytes(
        bytes.get(at..at + 4)?.try_into().ok()?,
    )))
}

/// Whether `name` is the app's own `Info.plist`: `Payload/X.app/Info.plist`.
fn is_info_plist(name: &[u8]) -> bool {
    let Ok(name) = std::str::from_utf8(name) else {
        return false;
    };
    let parts: Vec<&str> = name.split('/').collect();
    matches!(parts.as_slice(), ["Payload", app, "Info.plist"] if app.ends_with(".app") && app.len() > 4)
}

/// The unpacked bytes of the first ZIP entry whose name satisfies `matches`.
pub(super) fn read_zip_entry(
    file: &mut File,
    max_unpacked: u64,
    matches: impl Fn(&[u8]) -> bool,
    missing: &'static str,
) -> io::Result<Vec<u8>> {
    let size = file.seek(SeekFrom::End(0))?;
    let tail_len = size.min(MAX_TAIL);
    file.seek(SeekFrom::Start(size - tail_len))?;
    let mut tail = vec![0; usize::try_from(tail_len).map_err(|_| invalid("too large"))?];
    file.read_exact(&mut tail)?;
    let end = tail
        .windows(4)
        .rposition(|window| window == b"PK\x05\x06")
        .ok_or_else(|| invalid("not a ZIP archive"))?;
    let record = &tail[end..];
    let entries = u16_at(record, 10).ok_or_else(|| invalid("short end record"))?;
    let directory_len = u32_at(record, 12).ok_or_else(|| invalid("short end record"))?;
    let directory_at = u32_at(record, 16).ok_or_else(|| invalid("short end record"))?;
    if directory_at.saturating_add(directory_len) > size || directory_len > 64 * 1024 * 1024 {
        return Err(invalid("a ZIP directory outside the archive"));
    }
    file.seek(SeekFrom::Start(directory_at))?;
    let mut directory = vec![0; usize::try_from(directory_len).map_err(|_| invalid("too large"))?];
    file.read_exact(&mut directory)?;
    let mut at = 0;
    for _ in 0..entries {
        let entry = directory
            .get(at..)
            .ok_or_else(|| invalid("short directory"))?;
        if entry.get(..4) != Some(b"PK\x01\x02") {
            return Err(invalid("a damaged ZIP directory"));
        }
        let field = |offset| u16_at(entry, offset).ok_or_else(|| invalid("short entry"));
        let wide = |offset| u32_at(entry, offset).ok_or_else(|| invalid("short entry"));
        let (method, compressed, unpacked) = (field(10)?, wide(20)?, wide(24)?);
        let (name_len, extra_len, comment_len) = (field(28)?, field(30)?, field(32)?);
        let local = wide(42)?;
        let name = entry
            .get(46..46 + name_len)
            .ok_or_else(|| invalid("short entry"))?;
        if matches(name) {
            if unpacked > max_unpacked {
                return Err(invalid("a manifest too large to read"));
            }
            return entry_bytes(file, local, method, compressed, unpacked, max_unpacked);
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    Err(invalid(missing))
}

fn entry_bytes(
    file: &mut File,
    local: u64,
    method: usize,
    compressed: u64,
    unpacked: u64,
    max_unpacked: u64,
) -> io::Result<Vec<u8>> {
    let mut header = [0; 30];
    file.seek(SeekFrom::Start(local))?;
    file.read_exact(&mut header)?;
    if header[..4] != *b"PK\x03\x04" {
        return Err(invalid("a damaged ZIP entry"));
    }
    let skip = u16_at(&header, 26).unwrap_or(0) + u16_at(&header, 28).unwrap_or(0);
    file.seek(SeekFrom::Current(i64::try_from(skip).unwrap_or(0)))?;
    let data = Read::take(&mut *file, compressed);
    let mut out = Vec::new();
    match method {
        0 => data.take(max_unpacked).read_to_end(&mut out)?,
        8 => DeflateDecoder::new(data)
            .take(max_unpacked)
            .read_to_end(&mut out)?,
        _ => return Err(invalid("a manifest packed in a way this cannot read")),
    };
    if out.len() as u64 != unpacked {
        return Err(invalid("a damaged manifest"));
    }
    Ok(out)
}

/// The string at `key` in the property list's top-level dictionary.
pub(super) fn string(plist: &[u8], key: &str) -> Option<String> {
    if plist.starts_with(b"bplist00") {
        binary::string(plist, key)
    } else {
        xml_string(plist, key)
    }
}

/// An XML property list's `<key>KEY</key><string>VALUE</string>`, entities
/// decoded; enough for the strings Xcode writes.
fn xml_string(plist: &[u8], key: &str) -> Option<String> {
    let text = std::str::from_utf8(plist).ok()?;
    let start = text.find(&format!("<key>{key}</key>"))? + key.len() + 11;
    let rest = text[start..].trim_start();
    let value = rest.strip_prefix("<string>")?;
    let value = &value[..value.find("</string>")?];
    Some(
        value
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

/// Apple's binary property list, `bplist00`: a trailer naming the offset
/// table and the top object, objects that each start with a marker byte.
mod binary {
    const TRAILER: usize = 32;

    struct Plist<'a> {
        bytes: &'a [u8],
        offset_size: usize,
        ref_size: usize,
        objects: usize,
        table: usize,
    }

    fn uint(bytes: &[u8]) -> Option<usize> {
        if bytes.is_empty() || bytes.len() > 8 {
            return None;
        }
        let value = bytes
            .iter()
            .fold(0u64, |value, byte| (value << 8) | u64::from(*byte));
        usize::try_from(value).ok()
    }

    impl Plist<'_> {
        fn offset(&self, object: usize) -> Option<usize> {
            if object >= self.objects {
                return None;
            }
            let at = self
                .table
                .checked_add(object.checked_mul(self.offset_size)?)?;
            uint(self.bytes.get(at..at + self.offset_size)?)
        }

        /// An object's marker, and where its length or contents start:
        /// a low nibble of 15 means the length follows as an integer.
        fn sized(&self, at: usize) -> Option<(u8, usize, usize)> {
            let marker = *self.bytes.get(at)?;
            let low = usize::from(marker & 0x0f);
            if low != 0x0f {
                return Some((marker >> 4, low, at + 1));
            }
            let int = *self.bytes.get(at + 1)?;
            if int >> 4 != 1 {
                return None;
            }
            let width = 1usize << (int & 0x0f);
            let length = uint(self.bytes.get(at + 2..at + 2 + width)?)?;
            Some((marker >> 4, length, at + 2 + width))
        }

        fn text(&self, object: usize) -> Option<String> {
            let (kind, length, start) = self.sized(self.offset(object)?)?;
            match kind {
                // ASCII.
                0x5 => {
                    let bytes = self.bytes.get(start..start.checked_add(length)?)?;
                    bytes
                        .is_ascii()
                        .then(|| String::from_utf8_lossy(bytes).into_owned())
                }
                // UTF-16, big-endian.
                0x6 => {
                    let bytes = self
                        .bytes
                        .get(start..start.checked_add(length.checked_mul(2)?)?)?;
                    let units: Vec<u16> = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_be_bytes(*pair))
                        .collect();
                    String::from_utf16(&units).ok()
                }
                _ => None,
            }
        }

        fn reference(&self, at: usize) -> Option<usize> {
            uint(self.bytes.get(at..at.checked_add(self.ref_size)?)?)
        }
    }

    pub(super) fn string(bytes: &[u8], key: &str) -> Option<String> {
        let trailer = bytes.get(bytes.len().checked_sub(TRAILER)?..)?;
        let plist = Plist {
            bytes,
            offset_size: usize::from(trailer[6]),
            ref_size: usize::from(trailer[7]),
            objects: uint(&trailer[8..16])?,
            table: uint(&trailer[24..32])?,
        };
        if !(1..=8).contains(&plist.offset_size) || !(1..=8).contains(&plist.ref_size) {
            return None;
        }
        let top = uint(&trailer[16..24])?;
        let (kind, count, start) = plist.sized(plist.offset(top)?)?;
        // A dictionary: its key references, then its value references.
        if kind != 0xd {
            return None;
        }
        // Both reference lists must fit in the bytes there are, so a count
        // the file merely claims cannot set how long the search runs.
        let end = count
            .checked_mul(2)?
            .checked_mul(plist.ref_size)?
            .checked_add(start)?;
        if count > plist.objects || end > bytes.len() {
            return None;
        }
        for index in 0..count {
            let key_ref = plist.reference(start + index * plist.ref_size)?;
            // A key that is not text is skipped; a broken reference ends it.
            if plist.text(key_ref).as_deref() == Some(key) {
                let value_ref = plist.reference(start + (count + index) * plist.ref_size)?;
                return plist.text(value_ref);
            }
        }
        None
    }
}

#[cfg(test)]
pub(crate) mod tests;
