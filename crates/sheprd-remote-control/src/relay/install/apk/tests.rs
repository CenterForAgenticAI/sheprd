#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::relay::install::ipa::tests::zip;

/// Encodes a minimal compiled Android binary XML (`AndroidManifest.xml`)
/// with `<manifest>` and `<application>` attributes for testing.
pub(crate) fn axml(
    package: &str,
    version_name: Option<&str>,
    version_code: Option<u32>,
    label: Option<&str>,
    utf8: bool,
) -> Vec<u8> {
    let mut pool: Vec<String> = Vec::new();
    let mut intern = |s: &str| -> u32 {
        if let Some(pos) = pool.iter().position(|existing| existing == s) {
            return u32::try_from(pos).unwrap();
        }
        pool.push(s.to_owned());
        u32::try_from(pool.len() - 1).unwrap()
    };

    let manifest_tag = intern("manifest");
    let app_tag = intern("application");
    let pkg_attr = intern("package");
    let pkg_val = intern(package);
    let ver_name_attr = intern("versionName");
    let ver_name_val = version_name.map(&mut intern);
    let ver_code_attr = intern("versionCode");
    let label_attr = intern("label");
    let label_val = label.map(&mut intern);

    let string_pool_chunk = build_string_pool(&pool, utf8);

    let mut manifest_attrs = vec![(pkg_attr, pkg_val, TYPE_STRING, pkg_val)];
    if let Some(v) = ver_name_val {
        manifest_attrs.push((ver_name_attr, v, TYPE_STRING, v));
    }
    if let Some(code) = version_code {
        manifest_attrs.push((ver_code_attr, NO_INDEX, TYPE_INT_DEC, code));
    }
    let manifest_el = build_start_element(manifest_tag, &manifest_attrs);

    let mut app_attrs = Vec::new();
    if let Some(l) = label_val {
        app_attrs.push((label_attr, l, TYPE_STRING, l));
    } else {
        // Simulate `@string/app_name` resource reference (TYPE_REFERENCE = 0x01).
        app_attrs.push((label_attr, NO_INDEX, 0x01, 0x7f0e_0001));
    }
    let app_el = build_start_element(app_tag, &app_attrs);

    let total_size =
        u32::try_from(8 + string_pool_chunk.len() + manifest_el.len() + app_el.len()).unwrap();
    let mut out = Vec::new();
    out.extend(RES_XML_TYPE.to_le_bytes());
    out.extend(8u16.to_le_bytes());
    out.extend(total_size.to_le_bytes());
    out.extend(string_pool_chunk);
    out.extend(manifest_el);
    out.extend(app_el);
    out
}

fn build_string_pool(strings: &[String], utf8: bool) -> Vec<u8> {
    let mut offsets = Vec::new();
    let mut data = Vec::new();
    for s in strings {
        offsets.push(u32::try_from(data.len()).unwrap());
        if utf8 {
            let utf16_len = s.encode_utf16().count();
            data.push(u8::try_from(utf16_len).unwrap());
            data.push(u8::try_from(s.len()).unwrap());
            data.extend(s.as_bytes());
            data.push(0);
        } else {
            let units: Vec<u16> = s.encode_utf16().collect();
            data.extend(u16::try_from(units.len()).unwrap().to_le_bytes());
            for u in units {
                data.extend(u.to_le_bytes());
            }
            data.extend(0u16.to_le_bytes());
        }
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let header_size: u16 = 28;
    let strings_start = u32::from(header_size) + u32::try_from(offsets.len() * 4).unwrap();
    let chunk_size = strings_start + u32::try_from(data.len()).unwrap();
    let mut chunk = Vec::new();
    chunk.extend(RES_STRING_POOL_TYPE.to_le_bytes());
    chunk.extend(header_size.to_le_bytes());
    chunk.extend(chunk_size.to_le_bytes());
    chunk.extend(u32::try_from(strings.len()).unwrap().to_le_bytes());
    chunk.extend(0u32.to_le_bytes()); // style_count
    chunk.extend((if utf8 { UTF8_FLAG } else { 0 }).to_le_bytes());
    chunk.extend(strings_start.to_le_bytes());
    chunk.extend(0u32.to_le_bytes()); // styles_start
    for offset in offsets {
        chunk.extend(offset.to_le_bytes());
    }
    chunk.extend(data);
    chunk
}

fn build_start_element(name: u32, attrs: &[(u32, u32, u8, u32)]) -> Vec<u8> {
    let header_size: u16 = 16;
    let body_size = 20 + attrs.len() * 20;
    let chunk_size = u32::from(header_size) + u32::try_from(body_size).unwrap();
    let mut out = Vec::new();
    out.extend(RES_XML_START_ELEMENT_TYPE.to_le_bytes());
    out.extend(header_size.to_le_bytes());
    out.extend(chunk_size.to_le_bytes());
    out.extend(1u32.to_le_bytes()); // line number
    out.extend(NO_INDEX.to_le_bytes()); // comment
    out.extend(NO_INDEX.to_le_bytes()); // ns
    out.extend(name.to_le_bytes());
    out.extend(20u16.to_le_bytes()); // attr_start
    out.extend(20u16.to_le_bytes()); // attr_size
    out.extend(u16::try_from(attrs.len()).unwrap().to_le_bytes());
    out.extend([0u8; 6]); // id/class/style indices
    for &(attr_name, raw_val, data_type, data) in attrs {
        out.extend(NO_INDEX.to_le_bytes());
        out.extend(attr_name.to_le_bytes());
        out.extend(raw_val.to_le_bytes());
        out.extend(8u16.to_le_bytes()); // typed value size
        out.push(0); // res0
        out.push(data_type);
        out.extend(data.to_le_bytes());
    }
    out
}

/// Builds a minimal valid `.apk` ZIP holding a compiled `AndroidManifest.xml`.
pub(crate) fn apk(
    package: &str,
    version_name: Option<&str>,
    version_code: Option<u32>,
    label: Option<&str>,
    utf8: bool,
) -> Vec<u8> {
    let manifest = axml(package, version_name, version_code, label, utf8);
    zip(&[("AndroidManifest.xml", &manifest, true)])
}

#[test]
fn reads_utf8_and_utf16_android_manifests() {
    let dir = tempfile::tempdir().unwrap();
    for utf8 in [true, false] {
        let bytes = apk(
            "org.sheprd.remote.debug",
            Some("1.0.0-debug"),
            Some(179659900),
            Some("Sheprd"),
            utf8,
        );
        let path = dir.path().join(format!("app-{utf8}.apk"));
        std::fs::write(&path, bytes).unwrap();
        let parsed = app(&path, Some("Sheprd-ignored.apk")).unwrap();
        assert_eq!(
            parsed,
            App {
                bundle: "org.sheprd.remote.debug".into(),
                version: "1.0.0-debug".into(),
                title: "Sheprd".into(),
                platform: Platform::Android,
            }
        );
    }
}

#[test]
fn falls_back_to_filename_and_version_code_when_label_is_a_resource_ref() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = apk("org.sheprd.remote", None, Some(42), None, true);
    let path = dir.path().join("app.apk");
    std::fs::write(&path, bytes).unwrap();
    let parsed = app(&path, Some("Sheprd-android-20261206.apk")).unwrap();
    assert_eq!(parsed.bundle, "org.sheprd.remote");
    assert_eq!(parsed.version, "42");
    assert_eq!(parsed.title, "Sheprd-android-20261206");
    assert_eq!(parsed.platform, Platform::Android);
}

#[test]
fn rejects_non_apk_and_corrupt_manifests() {
    let dir = tempfile::tempdir().unwrap();
    let plain_zip = dir.path().join("other.apk");
    std::fs::write(&plain_zip, zip(&[("README.txt", b"hello", false)])).unwrap();
    assert!(app(&plain_zip, None).is_err());

    let corrupt = dir.path().join("corrupt.apk");
    std::fs::write(
        &corrupt,
        zip(&[("AndroidManifest.xml", b"not axml", false)]),
    )
    .unwrap();
    assert!(app(&corrupt, None).is_err());
}
