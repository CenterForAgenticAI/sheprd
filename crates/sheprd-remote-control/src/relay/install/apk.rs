//! What an `.apk` says of its app: its application id, version, and title,
//! from its compiled binary `AndroidManifest.xml` (AXML). Just enough of
//! Android's `ResXMLTree` and `ResStringPool` for `<manifest>` and
//! `<application>` attributes, reusing the bounded ZIP reader from `ipa`.

use super::ipa::read_zip_entry;
use sheprd_relay::install::{App, Platform};
use std::{fs::File, io, path::Path};

/// The most an `AndroidManifest.xml` may hold, unpacked.
const MAX_MANIFEST: u64 = 2 * 1024 * 1024;
/// Upper bound on string pool entries to keep parsing bounded.
const MAX_STRINGS: usize = 65_536;

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const UTF8_FLAG: u32 = 1 << 8;
const TYPE_STRING: u8 = 0x03;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const NO_INDEX: u32 = 0xffff_ffff;

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// The app in the `.apk` at `path`, using `fallback_name` (such as the
/// shared file's original filename) when `<application android:label>` is a
/// resource reference rather than a literal string. Blocking.
pub(crate) fn app(path: &Path, fallback_name: Option<&str>) -> io::Result<App> {
    let manifest = read_zip_entry(
        &mut File::open(path)?,
        MAX_MANIFEST,
        |name| name == b"AndroidManifest.xml",
        "no AndroidManifest.xml: not an Android app",
    )?;
    let parsed = parse_manifest(&manifest)?;
    let bundle = parsed
        .package
        .ok_or_else(|| invalid("no package in AndroidManifest.xml"))?;
    let version = parsed
        .version_name
        .or_else(|| parsed.version_code.map(|code| code.to_string()))
        .ok_or_else(|| invalid("no version in AndroidManifest.xml"))?;
    let title = parsed
        .label
        .filter(|value| !value.trim().is_empty())
        .or_else(|| fallback_title(fallback_name))
        .unwrap_or_else(|| bundle.clone());
    let app = App {
        bundle,
        version,
        title,
        platform: Platform::Android,
    };
    if app.is_valid() {
        Ok(app)
    } else {
        Err(invalid(
            "the app's package id, version, or name cannot be installed",
        ))
    }
}

/// A readable title from a shared filename (e.g. `Sheprd-android-1.0.apk`
/// -> `Sheprd-android-1.0`), bounded to 64 characters without control chars.
fn fallback_title(name: Option<&str>) -> Option<String> {
    let name = name?;
    let stem = name
        .strip_suffix(".apk")
        .or_else(|| name.strip_suffix(".APK"))
        .unwrap_or(name)
        .trim();
    if stem.is_empty() || stem.chars().any(char::is_control) {
        return None;
    }
    Some(stem.chars().take(64).collect())
}

#[derive(Default)]
struct ManifestInfo {
    package: Option<String>,
    version_name: Option<String>,
    version_code: Option<u32>,
    label: Option<String>,
}

fn u16_le(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn parse_manifest(bytes: &[u8]) -> io::Result<ManifestInfo> {
    if bytes.len() < 8 {
        return Err(invalid("AndroidManifest.xml is too short"));
    }
    let root_type = u16_le(bytes, 0).ok_or_else(|| invalid("short header"))?;
    let root_header = usize::from(u16_le(bytes, 2).ok_or_else(|| invalid("short header"))?);
    let root_size = u32_le(bytes, 4).ok_or_else(|| invalid("short header"))? as usize;
    if root_type != RES_XML_TYPE
        || root_header < 8
        || root_size > bytes.len()
        || root_header > root_size
    {
        return Err(invalid("AndroidManifest.xml is not compiled binary XML"));
    }

    let mut strings: Vec<String> = Vec::new();
    let mut info = ManifestInfo::default();
    let mut at = root_header;

    while at + 8 <= root_size {
        let chunk_type = u16_le(bytes, at).ok_or_else(|| invalid("short chunk"))?;
        let header_size = usize::from(u16_le(bytes, at + 2).ok_or_else(|| invalid("short chunk"))?);
        let chunk_size = u32_le(bytes, at + 4).ok_or_else(|| invalid("short chunk"))? as usize;
        if header_size < 8 || chunk_size < header_size || at.saturating_add(chunk_size) > root_size
        {
            return Err(invalid("damaged AndroidManifest.xml chunk"));
        }
        let chunk = &bytes[at..at + chunk_size];
        match chunk_type {
            RES_STRING_POOL_TYPE if strings.is_empty() => {
                strings = parse_string_pool(chunk, header_size)?;
            }
            RES_XML_START_ELEMENT_TYPE => {
                parse_start_element(chunk, header_size, &strings, &mut info)?;
                if info.package.is_some()
                    && (info.version_name.is_some() || info.version_code.is_some())
                    && info.label.is_some()
                {
                    break;
                }
            }
            _ => {}
        }
        at += chunk_size;
    }

    Ok(info)
}

fn parse_string_pool(chunk: &[u8], header_size: usize) -> io::Result<Vec<String>> {
    if header_size < 28 || chunk.len() < header_size {
        return Err(invalid("damaged string pool header"));
    }
    let count = u32_le(chunk, 8).ok_or_else(|| invalid("short string pool"))? as usize;
    if count > MAX_STRINGS {
        return Err(invalid("string pool too large"));
    }
    let flags = u32_le(chunk, 16).ok_or_else(|| invalid("short string pool"))?;
    let strings_start = u32_le(chunk, 20).ok_or_else(|| invalid("short string pool"))? as usize;
    if strings_start > chunk.len() {
        return Err(invalid("string pool starts outside chunk"));
    }
    let utf8 = (flags & UTF8_FLAG) != 0;
    let offsets_end = header_size
        .checked_add(count.checked_mul(4).ok_or_else(|| invalid("overflow"))?)
        .ok_or_else(|| invalid("overflow"))?;
    if offsets_end > chunk.len() {
        return Err(invalid("string offsets outside chunk"));
    }

    let mut out = Vec::with_capacity(count);
    for index in 0..count {
        let rel = u32_le(chunk, header_size + index * 4)
            .ok_or_else(|| invalid("short string offset"))? as usize;
        let pos = strings_start
            .checked_add(rel)
            .ok_or_else(|| invalid("string offset overflow"))?;
        let text = if utf8 {
            read_utf8_string(chunk, pos)
        } else {
            read_utf16_string(chunk, pos)
        }
        .ok_or_else(|| invalid("damaged string pool entry"))?;
        out.push(text);
    }
    Ok(out)
}

fn read_utf8_string(chunk: &[u8], mut pos: usize) -> Option<String> {
    // First length is UTF-16 code units (1 or 2 bytes); skip it.
    let first = *chunk.get(pos)?;
    pos += if first & 0x80 != 0 { 2 } else { 1 };
    // Second length is UTF-8 byte count (1 or 2 bytes).
    let b0 = *chunk.get(pos)?;
    pos += 1;
    let len = if b0 & 0x80 != 0 {
        let b1 = *chunk.get(pos)?;
        pos += 1;
        ((usize::from(b0 & 0x7f)) << 8) | usize::from(b1)
    } else {
        usize::from(b0)
    };
    let slice = chunk.get(pos..pos.checked_add(len)?)?;
    Some(String::from_utf8_lossy(slice).into_owned())
}

fn read_utf16_string(chunk: &[u8], mut pos: usize) -> Option<String> {
    let first = u16_le(chunk, pos)?;
    pos += 2;
    let units = if first & 0x8000 != 0 {
        let second = u16_le(chunk, pos)?;
        pos += 2;
        ((usize::from(first & 0x7fff)) << 16) | usize::from(second)
    } else {
        usize::from(first)
    };
    let byte_len = units.checked_mul(2)?;
    let slice = chunk.get(pos..pos.checked_add(byte_len)?)?;
    let code_units: Vec<u16> = slice
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    Some(String::from_utf16_lossy(&code_units))
}

fn parse_start_element(
    chunk: &[u8],
    header_size: usize,
    strings: &[String],
    info: &mut ManifestInfo,
) -> io::Result<()> {
    let body = chunk
        .get(header_size..)
        .ok_or_else(|| invalid("short XML element"))?;
    if body.len() < 20 {
        return Err(invalid("short XML element body"));
    }
    let name_idx = u32_le(body, 4).ok_or_else(|| invalid("short element"))?;
    let Some(element_name) = string_at(strings, name_idx) else {
        return Ok(());
    };
    if element_name != "manifest" && element_name != "application" {
        return Ok(());
    }
    let attr_start = usize::from(u16_le(body, 8).ok_or_else(|| invalid("short element"))?);
    let attr_size = usize::from(u16_le(body, 10).ok_or_else(|| invalid("short element"))?);
    let attr_count = usize::from(u16_le(body, 12).ok_or_else(|| invalid("short element"))?);
    if attr_size < 20 {
        return Err(invalid("damaged XML attribute size"));
    }
    for index in 0..attr_count {
        let offset = attr_start
            .checked_add(
                index
                    .checked_mul(attr_size)
                    .ok_or_else(|| invalid("overflow"))?,
            )
            .ok_or_else(|| invalid("overflow"))?;
        let attr = body
            .get(offset..offset + 20)
            .ok_or_else(|| invalid("XML attribute outside chunk"))?;
        let attr_name_idx = u32_le(attr, 4).ok_or_else(|| invalid("short attribute"))?;
        let Some(attr_name) = string_at(strings, attr_name_idx) else {
            continue;
        };
        let raw_value = u32_le(attr, 8).ok_or_else(|| invalid("short attribute"))?;
        let data_type = attr[15];
        let data = u32_le(attr, 16).ok_or_else(|| invalid("short attribute"))?;
        let as_string = || {
            string_at(strings, raw_value)
                .or_else(|| {
                    (data_type == TYPE_STRING)
                        .then(|| string_at(strings, data))
                        .flatten()
                })
                .map(str::to_owned)
        };
        match (element_name, attr_name) {
            ("manifest", "package") if info.package.is_none() => {
                info.package = as_string();
            }
            ("manifest", "versionName") if info.version_name.is_none() => {
                info.version_name = as_string();
            }
            ("manifest", "versionCode") if info.version_code.is_none() => {
                if data_type == TYPE_INT_DEC || data_type == TYPE_INT_HEX {
                    info.version_code = Some(data);
                }
            }
            ("application", "label") if info.label.is_none() => {
                info.label = as_string();
            }
            _ => {}
        }
    }
    Ok(())
}

fn string_at(strings: &[String], index: u32) -> Option<&str> {
    if index == NO_INDEX {
        return None;
    }
    strings.get(index as usize).map(String::as_str)
}

#[cfg(test)]
pub(crate) mod tests;
