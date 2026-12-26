//! Tells a session file that grew from another file that took its name.
use crate::store::Cursor;
use std::fs::{File, Metadata};

/// What a file is known by without opening it.
#[cfg(unix)]
pub(super) fn ident(metadata: &Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!("{}:{}", metadata.dev(), metadata.ino())
}

/// What a file is known by without opening it. NTFS gives a file that takes
/// over a name within about 15 seconds the creation time of the one before,
/// so [`file_id`] settles it for a file that has to be read anyway.
#[cfg(not(unix))]
pub(super) fn ident(metadata: &Metadata) -> String {
    // Without inodes, a file is known by when it was created.
    metadata
        .created()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(String::new, |time| time.as_nanos().to_string())
}

/// The volume and the file's number on it, or `None` where the file system
/// has no lasting numbers, as FAT and some network drives do not.
#[cfg(windows)]
pub(super) fn file_id(file: &File) -> Option<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
    };
    let mut info = FILE_ID_INFO::default();
    // std has no stable way to read this.
    // SAFETY: `file` keeps its handle open for the call, and `info` is a
    // writable FILE_ID_INFO of the size passed, which FileIdInfo fills.
    #[allow(unsafe_code)]
    let read = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    let number = u128::from_le_bytes(info.FileId.Identifier);
    // Both mean that the file system could not give one.
    (read != 0 && number != 0 && number != u128::MAX)
        .then(|| format!("{:x}:{number:x}", info.VolumeSerialNumber))
}

/// [`ident`] already holds the inode, or this system has no file numbers.
#[cfg(not(windows))]
pub(super) fn file_id(_: &File) -> Option<String> {
    None
}

/// Whether the file is not the one `cursor` stopped in. An ID missing on
/// either side proves nothing: cursors from before IDs were kept have none.
pub(super) fn replaced(cursor: &Cursor, ident: &str, file_id: Option<&str>) -> bool {
    cursor.ident != ident
        || matches!((cursor.file_id.as_deref(), file_id), (Some(old), Some(new)) if old != new)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::parse::Parser;

    #[test]
    fn only_a_known_and_different_id_tells_files_of_one_age_apart() {
        let cursor = |file_id: Option<&str>| Cursor {
            session_id: "s".into(),
            ident: "100".into(),
            file_id: file_id.map(Into::into),
            offset: 1,
            parser: Parser::new(),
            counted: true,
        };
        for (saved, found, expected) in [
            (Some("1:2"), Some("1:3"), true),
            (Some("1:2"), Some("1:2"), false),
            (None, Some("1:2"), false),
            (Some("1:2"), None, false),
            (None, None, false),
        ] {
            assert_eq!(replaced(&cursor(saved), "100", found), expected);
            assert!(replaced(&cursor(saved), "200", found));
        }
    }

    #[cfg(windows)]
    #[test]
    fn an_id_follows_the_file_and_not_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b] = ["a", "b"].map(|name| dir.path().join(name));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let id = |path| file_id(&File::open(path).unwrap()).unwrap();
        let (first, second) = (id(&a), id(&b));
        assert_ne!(first, second);
        std::fs::write(&a, "longer").unwrap();
        assert_eq!(id(&a), first);
        std::fs::rename(&b, &a).unwrap();
        assert_eq!(id(&a), second);
    }
}
