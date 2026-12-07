//! Bounded, safe-Rust container header and video track dimension inspection.
//!
//! Runs before any external thumbnailer probes a file so:
//! - Disguised text playlists (HLS `#EXTM3U`, DASH `<MPD`, `ffconcat`, SDP)
//!   are rejected before `ffmpegthumbnailer` or `ffmpeg` can fetch URLs.
//! - Crafted MP4/M4V/MOV, MKV/WebM, and AVI files declaring huge video frame
//!   dimensions (e.g. 30,000 × 30,000) are rejected before decoder allocation.

use crate::chat::visual;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MAX_SIDE: u64 = visual::MAX_IMAGE_SIDE as u64;
const MAX_PIXELS: u64 = MAX_SIDE * MAX_SIDE;
const MAX_BOXES: usize = 128;
const MAX_EBML_ELEMENTS: usize = 256;
const MAX_MOOV_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TRACKS_BYTES: u64 = 1024 * 1024;
const MAX_HDRL_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat::visual::thumbnail) enum VideoInspection {
    /// Valid container header and all declared video tracks are within bounds.
    Bounded,
    /// Valid container header, but track dimensions could not be confirmed
    /// within the metadata budget (skip `ffmpegthumbnailer`; use capped `ffmpeg`).
    UnknownDimensions,
    /// File header does not match its extension (e.g. disguised playlist).
    InvalidHeader,
    /// A declared video track exceeds the pixel/dimension limits.
    Oversized,
}

fn dimensions_ok(width: u64, height: u64) -> bool {
    width > 0
        && height > 0
        && width <= MAX_SIDE
        && height <= MAX_SIDE
        && width.saturating_mul(height) <= MAX_PIXELS
}

pub(in crate::chat::visual::thumbnail) fn has_valid_pdf_header(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 5];
    file.read_exact(&mut header).is_ok() && &header == b"%PDF-"
}

pub(in crate::chat::visual::thumbnail) fn header_matches_extension(
    ext: &str,
    bytes: &[u8],
) -> bool {
    if ext.eq_ignore_ascii_case("pdf") {
        // Require `%PDF-` at offset 0 so a PostScript file starting with `%!PS`
        // cannot smuggle `%PDF-` in a comment past this gate into Ghostscript.
        return bytes.starts_with(b"%PDF-");
    }
    if ext.eq_ignore_ascii_case("mkv") || ext.eq_ignore_ascii_case("webm") {
        return bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]);
    }
    if ext.eq_ignore_ascii_case("avi") {
        return bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI ";
    }
    if ext.eq_ignore_ascii_case("mp4")
        || ext.eq_ignore_ascii_case("m4v")
        || ext.eq_ignore_ascii_case("mov")
    {
        if bytes.len() < 8 {
            return false;
        }
        let size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let atom = &bytes[4..8];
        return match atom {
            b"ftyp" => (8..=4096).contains(&size),
            b"moov" | b"mdat" | b"free" | b"skip" | b"wide" => size == 0 || size == 1 || size >= 8,
            b"pnot" if ext.eq_ignore_ascii_case("mov") => size == 0 || size == 1 || size >= 8,
            _ => false,
        };
    }
    false
}

pub(in crate::chat::visual::thumbnail) fn inspect_video(path: &Path) -> VideoInspection {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return VideoInspection::InvalidHeader;
    };
    let Ok(mut file) = File::open(path) else {
        return VideoInspection::InvalidHeader;
    };
    let Ok(file_len) = file.metadata().map(|meta| meta.len()) else {
        return VideoInspection::InvalidHeader;
    };
    let mut prefix = [0u8; 16];
    let read_len = read_prefix(&mut file, &mut prefix);
    if !header_matches_extension(ext, &prefix[..read_len]) {
        return VideoInspection::InvalidHeader;
    }
    if file.seek(SeekFrom::Start(0)).is_err() {
        return VideoInspection::UnknownDimensions;
    }
    if ext.eq_ignore_ascii_case("mp4")
        || ext.eq_ignore_ascii_case("m4v")
        || ext.eq_ignore_ascii_case("mov")
    {
        inspect_isobmff(&mut file, file_len)
    } else if ext.eq_ignore_ascii_case("mkv") || ext.eq_ignore_ascii_case("webm") {
        inspect_ebml(&mut file, file_len)
    } else if ext.eq_ignore_ascii_case("avi") {
        inspect_avi(&mut file, file_len)
    } else {
        VideoInspection::InvalidHeader
    }
}

fn read_prefix(file: &mut File, buf: &mut [u8]) -> usize {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => return 0,
        }
    }
    filled
}

fn inspect_isobmff(file: &mut File, file_len: u64) -> VideoInspection {
    let mut pos = 0u64;
    for _ in 0..MAX_BOXES {
        if pos.saturating_add(8) > file_len {
            break;
        }
        if file.seek(SeekFrom::Start(pos)).is_err() {
            return VideoInspection::UnknownDimensions;
        }
        let mut header = [0u8; 8];
        if file.read_exact(&mut header).is_err() {
            return VideoInspection::UnknownDimensions;
        }
        let raw_size = u64::from(u32::from_be_bytes([
            header[0], header[1], header[2], header[3],
        ]));
        let kind = [header[4], header[5], header[6], header[7]];
        let (box_size, header_len) = match raw_size {
            0 => (file_len.saturating_sub(pos), 8u64),
            1 => {
                let mut ext_size = [0u8; 8];
                if file.read_exact(&mut ext_size).is_err() {
                    return VideoInspection::UnknownDimensions;
                }
                (u64::from_be_bytes(ext_size), 16u64)
            }
            size => (size, 8u64),
        };
        if box_size < header_len || pos.checked_add(box_size).is_none_or(|end| end > file_len) {
            return VideoInspection::UnknownDimensions;
        }
        if &kind == b"moov" {
            let payload_len = box_size - header_len;
            if payload_len > MAX_MOOV_BYTES {
                return VideoInspection::UnknownDimensions;
            }
            let Ok(len) = usize::try_from(payload_len) else {
                return VideoInspection::UnknownDimensions;
            };
            let mut buf = vec![0u8; len];
            if file.read_exact(&mut buf).is_err() {
                return VideoInspection::UnknownDimensions;
            }
            return parse_moov(&buf);
        }
        pos += box_size;
    }
    VideoInspection::UnknownDimensions
}

fn iter_boxes(buf: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        if pos.checked_add(8)? > buf.len() {
            return None;
        }
        let raw_size = u64::from(u32::from_be_bytes([
            buf[pos],
            buf[pos + 1],
            buf[pos + 2],
            buf[pos + 3],
        ]));
        let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let (size, header_len) = match raw_size {
            0 => (buf.len() - pos, 8usize),
            1 => {
                if pos.checked_add(16)? > buf.len() {
                    return None;
                }
                let ext = u64::from_be_bytes([
                    buf[pos + 8],
                    buf[pos + 9],
                    buf[pos + 10],
                    buf[pos + 11],
                    buf[pos + 12],
                    buf[pos + 13],
                    buf[pos + 14],
                    buf[pos + 15],
                ]);
                (usize::try_from(ext).ok()?, 16usize)
            }
            size => (usize::try_from(size).ok()?, 8usize),
        };
        if size < header_len || pos.checked_add(size)? > buf.len() {
            return None;
        }
        let payload = &buf[pos + header_len..pos + size];
        pos += size;
        Some((kind, payload))
    })
}

fn parse_moov(moov: &[u8]) -> VideoInspection {
    let mut verified_video = false;
    for (kind, payload) in iter_boxes(moov) {
        if &kind != b"trak" {
            continue;
        }
        match parse_trak(payload) {
            TrackResult::VideoBounded => verified_video = true,
            TrackResult::NonVideo => {}
            TrackResult::Unknown => return VideoInspection::UnknownDimensions,
            TrackResult::Oversized => return VideoInspection::Oversized,
        }
    }
    if verified_video {
        VideoInspection::Bounded
    } else {
        VideoInspection::UnknownDimensions
    }
}

enum TrackResult {
    VideoBounded,
    NonVideo,
    Unknown,
    Oversized,
}

fn parse_trak(trak: &[u8]) -> TrackResult {
    let mut tkhd_dims = None;
    let mut is_video = false;
    let mut has_hdlr = false;
    let mut stsd_dims = Vec::new();
    for (kind, payload) in iter_boxes(trak) {
        if &kind == b"tkhd" {
            tkhd_dims = parse_tkhd_dimensions(payload);
        } else if &kind == b"mdia" {
            for (mdia_kind, mdia_payload) in iter_boxes(payload) {
                if &mdia_kind == b"hdlr" && mdia_payload.len() >= 12 {
                    has_hdlr = true;
                    is_video = &mdia_payload[8..12] == b"vide";
                } else if &mdia_kind == b"minf" {
                    for (minf_kind, minf_payload) in iter_boxes(mdia_payload) {
                        if &minf_kind == b"stbl" {
                            for (stbl_kind, stbl_payload) in iter_boxes(minf_payload) {
                                if &stbl_kind == b"stsd" {
                                    parse_stsd_video_dimensions(stbl_payload, &mut stsd_dims);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if !has_hdlr {
        if let Some((w, h)) = tkhd_dims
            && (w > 0 || h > 0)
            && !dimensions_ok(w, h)
        {
            return TrackResult::Oversized;
        }
        return TrackResult::Unknown;
    }
    if !is_video {
        return TrackResult::NonVideo;
    }
    let mut any_valid = false;
    for (w, h) in stsd_dims {
        if !dimensions_ok(w, h) {
            return TrackResult::Oversized;
        }
        any_valid = true;
    }
    if let Some((w, h)) = tkhd_dims
        && (w > 0 || h > 0)
    {
        if !dimensions_ok(w, h) {
            return TrackResult::Oversized;
        }
        any_valid = true;
    }
    if any_valid {
        TrackResult::VideoBounded
    } else {
        TrackResult::Unknown
    }
}

fn parse_tkhd_dimensions(payload: &[u8]) -> Option<(u64, u64)> {
    let version = *payload.first()?;
    let offset = match version {
        0 => 76,
        1 => 88,
        _ => return None,
    };
    let slice = payload.get(offset..offset + 8)?;
    let width = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) >> 16;
    let height = u32::from_be_bytes([slice[4], slice[5], slice[6], slice[7]]) >> 16;
    Some((u64::from(width), u64::from(height)))
}

fn parse_stsd_video_dimensions(payload: &[u8], out: &mut Vec<(u64, u64)>) {
    if payload.len() < 8 {
        return;
    }
    let count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let mut pos = 8usize;
    for _ in 0..count.min(16) {
        if pos.saturating_add(8) > payload.len() {
            break;
        }
        let Ok(entry_size) = usize::try_from(u32::from_be_bytes([
            payload[pos],
            payload[pos + 1],
            payload[pos + 2],
            payload[pos + 3],
        ])) else {
            break;
        };
        if entry_size < 36
            || pos
                .checked_add(entry_size)
                .is_none_or(|e| e > payload.len())
        {
            break;
        }
        let width = u16::from_be_bytes([payload[pos + 32], payload[pos + 33]]);
        let height = u16::from_be_bytes([payload[pos + 34], payload[pos + 35]]);
        out.push((u64::from(width), u64::from(height)));
        pos += entry_size;
    }
}

fn inspect_ebml(file: &mut File, file_len: u64) -> VideoInspection {
    let Ok((ebml_id, Some(ebml_size))) = read_ebml_header(file) else {
        return VideoInspection::UnknownDimensions;
    };
    if ebml_id != 0x1A45_DFA3 {
        return VideoInspection::InvalidHeader;
    }
    if skip_bytes(file, ebml_size, file_len).is_err() {
        return VideoInspection::UnknownDimensions;
    }
    let Ok((seg_id, seg_size)) = read_ebml_header(file) else {
        return VideoInspection::UnknownDimensions;
    };
    if seg_id != 0x1853_8067 {
        return VideoInspection::UnknownDimensions;
    }
    let seg_start = file.stream_position().unwrap_or(file_len);
    let seg_end = seg_size
        .and_then(|size| seg_start.checked_add(size))
        .map_or(file_len, |end| end.min(file_len));
    for _ in 0..MAX_EBML_ELEMENTS {
        let Ok(pos) = file.stream_position() else {
            return VideoInspection::UnknownDimensions;
        };
        if pos >= seg_end {
            break;
        }
        let Ok((id, size)) = read_ebml_header(file) else {
            return VideoInspection::UnknownDimensions;
        };
        if id == 0x1654_AE6B {
            let Some(tracks_size) = size else {
                return VideoInspection::UnknownDimensions;
            };
            if tracks_size > MAX_TRACKS_BYTES {
                return VideoInspection::UnknownDimensions;
            }
            let Ok(len) = usize::try_from(tracks_size) else {
                return VideoInspection::UnknownDimensions;
            };
            let mut buf = vec![0u8; len];
            if file.read_exact(&mut buf).is_err() {
                return VideoInspection::UnknownDimensions;
            }
            return parse_ebml_tracks(&buf);
        }
        let Some(skip) = size else {
            return VideoInspection::UnknownDimensions;
        };
        if skip_bytes(file, skip, seg_end).is_err() {
            return VideoInspection::UnknownDimensions;
        }
    }
    VideoInspection::UnknownDimensions
}

fn skip_bytes(file: &mut File, count: u64, limit: u64) -> std::io::Result<()> {
    let pos = file.stream_position()?;
    let next = pos
        .checked_add(count)
        .filter(|&end| end <= limit)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "out of bounds"))?;
    file.seek(SeekFrom::Start(next))?;
    Ok(())
}

fn read_ebml_header(file: &mut File) -> std::io::Result<(u32, Option<u64>)> {
    let id = read_ebml_id_from_reader(file)?;
    let size = read_ebml_size_from_reader(file)?;
    Ok((id, size))
}

fn read_ebml_id_from_reader(reader: &mut impl Read) -> std::io::Result<u32> {
    let mut first = [0u8; 1];
    reader.read_exact(&mut first)?;
    let width = first[0].leading_zeros() as usize + 1;
    if width == 0 || width > 4 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid ebml id",
        ));
    }
    let mut id = u32::from(first[0]);
    for _ in 1..width {
        let mut next = [0u8; 1];
        reader.read_exact(&mut next)?;
        id = (id << 8) | u32::from(next[0]);
    }
    Ok(id)
}

fn read_ebml_size_from_reader(reader: &mut impl Read) -> std::io::Result<Option<u64>> {
    let mut first = [0u8; 1];
    reader.read_exact(&mut first)?;
    let width = first[0].leading_zeros() as usize + 1;
    if width == 0 || width > 8 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid ebml size",
        ));
    }
    let mask = if width == 8 {
        0u8
    } else {
        (1u8 << (8 - width)) - 1
    };
    let mut value = u64::from(first[0] & mask);
    let mut all_ones = (first[0] & mask) == mask;
    for _ in 1..width {
        let mut next = [0u8; 1];
        reader.read_exact(&mut next)?;
        all_ones &= next[0] == 0xFF;
        value = (value << 8) | u64::from(next[0]);
    }
    Ok((!all_ones).then_some(value))
}

fn iter_ebml(mut buf: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || {
        if buf.is_empty() {
            return None;
        }
        let id = read_ebml_id_from_reader(&mut buf).ok()?;
        let size = usize::try_from(read_ebml_size_from_reader(&mut buf).ok()??).ok()?;
        if size > buf.len() {
            return None;
        }
        let (payload, rest) = buf.split_at(size);
        buf = rest;
        Some((id, payload))
    })
}

fn parse_ebml_uint(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    let mut value = 0u64;
    for &byte in bytes {
        value = (value << 8) | u64::from(byte);
    }
    Some(value)
}

fn parse_ebml_tracks(tracks: &[u8]) -> VideoInspection {
    let mut verified_video = false;
    for (entry_id, entry_payload) in iter_ebml(tracks) {
        if entry_id != 0xAE {
            continue;
        }
        for (field_id, field_payload) in iter_ebml(entry_payload) {
            if field_id != 0xE0 {
                continue;
            }
            let mut pixel_w = None;
            let mut pixel_h = None;
            let mut display_w = None;
            let mut display_h = None;
            for (video_id, video_payload) in iter_ebml(field_payload) {
                match video_id {
                    0xB0 => pixel_w = parse_ebml_uint(video_payload),
                    0xBA => pixel_h = parse_ebml_uint(video_payload),
                    0x54B0 => display_w = parse_ebml_uint(video_payload),
                    0x54BA => display_h = parse_ebml_uint(video_payload),
                    _ => {}
                }
            }
            let (Some(pw), Some(ph)) = (pixel_w, pixel_h) else {
                return VideoInspection::UnknownDimensions;
            };
            if !dimensions_ok(pw, ph) {
                return VideoInspection::Oversized;
            }
            if display_w.is_some_and(|w| w > MAX_SIDE) || display_h.is_some_and(|h| h > MAX_SIDE) {
                return VideoInspection::Oversized;
            }
            verified_video = true;
        }
    }
    if verified_video {
        VideoInspection::Bounded
    } else {
        VideoInspection::UnknownDimensions
    }
}

fn inspect_avi(file: &mut File, file_len: u64) -> VideoInspection {
    let mut pos = 12u64;
    for _ in 0..MAX_BOXES {
        if pos.saturating_add(8) > file_len {
            break;
        }
        if file.seek(SeekFrom::Start(pos)).is_err() {
            return VideoInspection::UnknownDimensions;
        }
        let mut header = [0u8; 8];
        if file.read_exact(&mut header).is_err() {
            return VideoInspection::UnknownDimensions;
        }
        let id = [header[0], header[1], header[2], header[3]];
        let size = u64::from(u32::from_le_bytes([
            header[4], header[5], header[6], header[7],
        ]));
        let Some(payload_end) = pos.checked_add(8).and_then(|p| p.checked_add(size)) else {
            return VideoInspection::UnknownDimensions;
        };
        if payload_end > file_len {
            return VideoInspection::UnknownDimensions;
        }
        if &id == b"LIST" && size >= 4 {
            let mut list_type = [0u8; 4];
            if file.read_exact(&mut list_type).is_err() {
                return VideoInspection::UnknownDimensions;
            }
            if &list_type == b"hdrl" {
                let body_len = size - 4;
                if body_len > MAX_HDRL_BYTES {
                    return VideoInspection::UnknownDimensions;
                }
                let Ok(len) = usize::try_from(body_len) else {
                    return VideoInspection::UnknownDimensions;
                };
                let mut buf = vec![0u8; len];
                if file.read_exact(&mut buf).is_err() {
                    return VideoInspection::UnknownDimensions;
                }
                return parse_avi_hdrl(&buf);
            }
        }
        let padded = size + (size & 1);
        pos = match pos.checked_add(8).and_then(|p| p.checked_add(padded)) {
            Some(next) => next,
            None => return VideoInspection::UnknownDimensions,
        };
    }
    VideoInspection::UnknownDimensions
}

fn iter_riff(buf: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        if pos.checked_add(8)? > buf.len() {
            return None;
        }
        let id = [buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]];
        let size = usize::try_from(u32::from_le_bytes([
            buf[pos + 4],
            buf[pos + 5],
            buf[pos + 6],
            buf[pos + 7],
        ]))
        .ok()?;
        let payload_start = pos.checked_add(8)?;
        let payload_end = payload_start.checked_add(size)?;
        if payload_end > buf.len() {
            return None;
        }
        pos = payload_end.saturating_add(size & 1);
        Some((id, &buf[payload_start..payload_end]))
    })
}

fn parse_avi_hdrl(hdrl: &[u8]) -> VideoInspection {
    let mut verified_video = false;
    for (id, payload) in iter_riff(hdrl) {
        if &id == b"avih" && payload.len() >= 40 {
            let width = u64::from(u32::from_le_bytes([
                payload[32],
                payload[33],
                payload[34],
                payload[35],
            ]));
            let height = u64::from(u32::from_le_bytes([
                payload[36],
                payload[37],
                payload[38],
                payload[39],
            ]));
            if !dimensions_ok(width, height) {
                return VideoInspection::Oversized;
            }
            verified_video = true;
        } else if &id == b"LIST" && payload.len() >= 4 && &payload[..4] == b"strl" {
            let mut is_video = false;
            for (sub_id, sub_payload) in iter_riff(&payload[4..]) {
                if &sub_id == b"strh" && sub_payload.len() >= 4 {
                    is_video = &sub_payload[..4] == b"vids";
                } else if is_video && &sub_id == b"strf" && sub_payload.len() >= 12 {
                    let width = u64::from(
                        i32::from_le_bytes([
                            sub_payload[4],
                            sub_payload[5],
                            sub_payload[6],
                            sub_payload[7],
                        ])
                        .unsigned_abs(),
                    );
                    let height = u64::from(
                        i32::from_le_bytes([
                            sub_payload[8],
                            sub_payload[9],
                            sub_payload[10],
                            sub_payload[11],
                        ])
                        .unsigned_abs(),
                    );
                    if !dimensions_ok(width, height) {
                        return VideoInspection::Oversized;
                    }
                    verified_video = true;
                }
            }
        }
    }
    if verified_video {
        VideoInspection::Bounded
    } else {
        VideoInspection::UnknownDimensions
    }
}
