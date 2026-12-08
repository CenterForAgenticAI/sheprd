use super::*;
use crate::chat::visual::thumbnail::linux::container::{VideoInspection, inspect_video};

fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let size = u32::try_from(8 + payload.len()).unwrap();
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

fn synthetic_mp4(tkhd_w: u16, tkhd_h: u16, stsd_w: u16, stsd_h: u16, mdat_first: bool) -> Vec<u8> {
    let mut tkhd_payload = vec![0u8; 84];
    tkhd_payload[76..80].copy_from_slice(&(u32::from(tkhd_w) << 16).to_be_bytes());
    tkhd_payload[80..84].copy_from_slice(&(u32::from(tkhd_h) << 16).to_be_bytes());
    let tkhd = mp4_box(b"tkhd", &tkhd_payload);

    let mut hdlr_payload = vec![0u8; 24];
    hdlr_payload[8..12].copy_from_slice(b"vide");
    let hdlr = mp4_box(b"hdlr", &hdlr_payload);

    let mut entry = vec![0u8; 40];
    entry[0..4].copy_from_slice(&40u32.to_be_bytes());
    entry[4..8].copy_from_slice(b"avc1");
    entry[32..34].copy_from_slice(&stsd_w.to_be_bytes());
    entry[34..36].copy_from_slice(&stsd_h.to_be_bytes());
    let mut stsd_payload = vec![0u8; 8];
    stsd_payload[4..8].copy_from_slice(&1u32.to_be_bytes());
    stsd_payload.extend_from_slice(&entry);
    let stsd = mp4_box(b"stsd", &stsd_payload);

    let stbl = mp4_box(b"stbl", &stsd);
    let minf = mp4_box(b"minf", &stbl);
    let mut mdia_body = hdlr;
    mdia_body.extend_from_slice(&minf);
    let mdia = mp4_box(b"mdia", &mdia_body);

    let mut trak_body = tkhd;
    trak_body.extend_from_slice(&mdia);
    let trak = mp4_box(b"trak", &trak_body);
    let moov = mp4_box(b"moov", &trak);
    let ftyp = mp4_box(b"ftyp", b"isom\x00\x00\x02\x00");
    let mdat = mp4_box(b"mdat", &[0u8; 64]);

    let mut file = ftyp;
    if mdat_first {
        file.extend_from_slice(&mdat);
        file.extend_from_slice(&moov);
    } else {
        file.extend_from_slice(&moov);
        file.extend_from_slice(&mdat);
    }
    file
}

fn ebml_vint_size(len: usize) -> Vec<u8> {
    if len < 0x7F {
        vec![0x80 | (len as u8)]
    } else {
        let len = u16::try_from(len).unwrap();
        let high = 0x40 | ((len >> 8) as u8);
        let low = (len & 0xFF) as u8;
        vec![high, low]
    }
}

fn ebml_elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&ebml_vint_size(payload.len()));
    out.extend_from_slice(payload);
    out
}

fn synthetic_mkv(pixel_w: u32, pixel_h: u32, display_w: Option<u32>) -> Vec<u8> {
    let mut video_body = ebml_elem(&[0xB0], &pixel_w.to_be_bytes());
    video_body.extend_from_slice(&ebml_elem(&[0xBA], &pixel_h.to_be_bytes()));
    if let Some(dw) = display_w {
        video_body.extend_from_slice(&ebml_elem(&[0x54, 0xB0], &dw.to_be_bytes()));
    }
    let video = ebml_elem(&[0xE0], &video_body);
    let track_entry = ebml_elem(&[0xAE], &video);
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &track_entry);
    let segment = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &tracks);
    let mut out = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &[0x42, 0x86, 0x81, 0x01]);
    out.extend_from_slice(&segment);
    out
}

fn riff_chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let size = u32::try_from(payload.len()).unwrap();
    let mut out = Vec::with_capacity(8 + payload.len() + 1);
    out.extend_from_slice(id);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(payload);
    if payload.len() & 1 == 1 {
        out.push(0);
    }
    out
}

fn synthetic_avi(avih_w: u32, avih_h: u32, strf_w: i32, strf_h: i32) -> Vec<u8> {
    let mut avih_payload = vec![0u8; 56];
    avih_payload[32..36].copy_from_slice(&avih_w.to_le_bytes());
    avih_payload[36..40].copy_from_slice(&avih_h.to_le_bytes());
    let avih = riff_chunk(b"avih", &avih_payload);

    let mut strh_payload = vec![0u8; 56];
    strh_payload[0..4].copy_from_slice(b"vids");
    let strh = riff_chunk(b"strh", &strh_payload);

    let mut strf_payload = vec![0u8; 40];
    strf_payload[4..8].copy_from_slice(&strf_w.to_le_bytes());
    strf_payload[8..12].copy_from_slice(&strf_h.to_le_bytes());
    let strf = riff_chunk(b"strf", &strf_payload);

    let mut strl_body = b"strl".to_vec();
    strl_body.extend_from_slice(&strh);
    strl_body.extend_from_slice(&strf);
    let strl = riff_chunk(b"LIST", &strl_body);

    let mut hdrl_body = b"hdrl".to_vec();
    hdrl_body.extend_from_slice(&avih);
    hdrl_body.extend_from_slice(&strl);
    let hdrl = riff_chunk(b"LIST", &hdrl_body);

    let mut riff_body = b"AVI ".to_vec();
    riff_body.extend_from_slice(&hdrl);
    riff_chunk(b"RIFF", &riff_body)
}

#[test]
fn mp4_container_inspection_rejects_oversized_dimensions_and_accepts_bounded() {
    let root = tempfile::tempdir().unwrap();

    let bounded = root.path().join("bounded.mp4");
    std::fs::write(&bounded, synthetic_mp4(1920, 1080, 1920, 1080, false)).unwrap();
    assert_eq!(inspect_video(&bounded), VideoInspection::Bounded);

    // Un-faststarted MP4 (`mdat` before `moov`) still locates `moov` cleanly.
    let mdat_first = root.path().join("mdat-first.mov");
    std::fs::write(&mdat_first, synthetic_mp4(1280, 720, 1280, 720, true)).unwrap();
    assert_eq!(inspect_video(&mdat_first), VideoInspection::Bounded);

    // Crafted 30000×30000 resolution in `stsd` is rejected before spawning any tool.
    let bomb_stsd = root.path().join("bomb-stsd.mp4");
    std::fs::write(&bomb_stsd, synthetic_mp4(480, 270, 30_000, 30_000, false)).unwrap();
    assert_eq!(inspect_video(&bomb_stsd), VideoInspection::Oversized);
    assert!(matches!(
        thumbnail::draw(&file(&bomb_stsd)),
        Err(visual::Error::Thumbnail(thumbnail::Error::Limit))
    ));

    // Crafted 30000×30000 resolution in `tkhd` is also rejected.
    let bomb_tkhd = root.path().join("bomb-tkhd.m4v");
    std::fs::write(&bomb_tkhd, synthetic_mp4(30_000, 30_000, 480, 270, false)).unwrap();
    assert_eq!(inspect_video(&bomb_tkhd), VideoInspection::Oversized);
    assert!(matches!(
        thumbnail::draw(&file(&bomb_tkhd)),
        Err(visual::Error::Thumbnail(thumbnail::Error::Limit))
    ));

    // Valid `ftyp` with no `moov` reports UnknownDimensions (skips ffmpegthumbnailer).
    let no_moov = root.path().join("no-moov.mp4");
    std::fs::write(&no_moov, mp4_box(b"ftyp", b"isom\x00\x00\x02\x00")).unwrap();
    assert_eq!(inspect_video(&no_moov), VideoInspection::UnknownDimensions);
}

#[test]
fn mkv_and_webm_container_inspection_rejects_oversized_dimensions() {
    let root = tempfile::tempdir().unwrap();

    let bounded = root.path().join("bounded.mkv");
    std::fs::write(&bounded, synthetic_mkv(1920, 1080, None)).unwrap();
    assert_eq!(inspect_video(&bounded), VideoInspection::Bounded);

    let bomb = root.path().join("bomb.webm");
    std::fs::write(&bomb, synthetic_mkv(30_000, 30_000, None)).unwrap();
    assert_eq!(inspect_video(&bomb), VideoInspection::Oversized);
    assert!(matches!(
        thumbnail::draw(&file(&bomb)),
        Err(visual::Error::Thumbnail(thumbnail::Error::Limit))
    ));

    let display_bomb = root.path().join("display-bomb.mkv");
    std::fs::write(&display_bomb, synthetic_mkv(640, 480, Some(30_000))).unwrap();
    assert_eq!(inspect_video(&display_bomb), VideoInspection::Oversized);
}

#[test]
fn avi_container_inspection_rejects_oversized_dimensions() {
    let root = tempfile::tempdir().unwrap();

    let bounded = root.path().join("bounded.avi");
    std::fs::write(&bounded, synthetic_avi(640, 480, 640, -480)).unwrap();
    assert_eq!(inspect_video(&bounded), VideoInspection::Bounded);

    let bomb_avih = root.path().join("bomb-avih.avi");
    std::fs::write(&bomb_avih, synthetic_avi(30_000, 30_000, 640, 480)).unwrap();
    assert_eq!(inspect_video(&bomb_avih), VideoInspection::Oversized);
    assert!(matches!(
        thumbnail::draw(&file(&bomb_avih)),
        Err(visual::Error::Thumbnail(thumbnail::Error::Limit))
    ));

    let bomb_strf = root.path().join("bomb-strf.avi");
    std::fs::write(&bomb_strf, synthetic_avi(640, 480, 30_000, 30_000)).unwrap();
    assert_eq!(inspect_video(&bomb_strf), VideoInspection::Oversized);
}
