#![allow(clippy::unwrap_used)]
use super::*;
use flate2::{Compression, write::GzEncoder};
use std::io::Write as _;

fn folders(root: &Path) -> Folders {
    Folders {
        machines: root.join("machines"),
        downloads: root.join("downloads"),
        bases: root.join("bases"),
    }
}

fn name(text: &str) -> Name {
    Name::try_from(text.to_owned()).unwrap()
}

fn fake_base(folders: &Folders, release: &Release) {
    let folder = folders.bases.join(release.version);
    fs::create_dir_all(&folder).unwrap();
    for file in [
        #[cfg(target_os = "linux")]
        FIRECRACKER,
        KERNEL,
        BASE_DISK,
    ] {
        fs::write(folder.join(file), b"x").unwrap();
    }
}

#[test]
fn with_a_base_a_sandbox_needs_no_download() {
    let root = tempfile::tempdir().unwrap();
    let folders = folders(root.path());
    let release = Release::newest().unwrap();
    fake_base(&folders, release);
    let mut stages = Vec::new();
    let folder = provision_in(
        &folders,
        release,
        &name("box"),
        &Counter::default(),
        |stage| {
            stages.push(stage);
        },
    )
    .unwrap();
    assert_eq!(stages, [Stage::Preparing]);

    let guest = metadata::read_in(&folder).unwrap();
    assert_eq!(guest.boot, BootMetadata::LinuxFirecracker);
    assert_eq!(guest.os, GuestOs::Linux);
    assert_eq!(
        Base::find_in(&folders.bases, guest.image.as_ref()).unwrap(),
        Base::in_folder(&folders.bases.join(release.version))
    );
    assert_eq!(fs::metadata(folder.join(DISK)).unwrap().len(), DISK_BYTES);
    assert!(store::disk_bytes(&folder) < 1 << 20);
    // It has no firmware to boot a desktop with, and says so.
    let opened = crate::configuration::Bundle::read_in(&folder, false);
    assert!(opened.err().unwrap().to_string().contains("sandbox"));
}

#[test]
fn a_taken_name_or_a_stopped_install_makes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let folders = folders(root.path());
    let release = Release::newest().unwrap();
    fs::create_dir_all(folders.machines.join("box")).unwrap();
    let counter = Counter::default();
    let taken = provision_in(&folders, release, &name("box"), &counter, |_| {});
    assert!(matches!(taken, Err(crate::Error::Exists(_))));
    counter.cancel.store(true, Ordering::Relaxed);
    let stopped = provision_in(&folders, release, &name("other"), &counter, |_| {});
    assert!(matches!(
        stopped,
        Err(crate::Error::Install(Error::Cancelled))
    ));
    assert!(!folders.downloads.exists() && !folders.bases.exists());
}

#[test]
fn only_a_known_whole_base_is_used() {
    let root = tempfile::tempdir().unwrap();
    let folders = folders(root.path());
    let release = Release::newest().unwrap();
    let identity = release.identity();
    assert!(matches!(
        Base::find_in(&folders.bases, Some(&identity)),
        Err(crate::Error::NotInstalled(_))
    ));
    fake_base(&folders, release);
    assert!(Base::find_in(&folders.bases, Some(&identity)).is_ok());
    for version in [None, Some("../../elsewhere".to_owned())] {
        let other = ImageIdentity {
            version,
            ..identity.clone()
        };
        assert!(Base::find_in(&folders.bases, Some(&other)).is_err());
    }
    assert!(Base::find_in(&folders.bases, None).is_err());
}

#[test]
fn a_kernel_is_unpacked_only_when_compressed() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = (root.path().join("vmlinuz"), root.path().join("kernel"));
    fs::write(&source, b"MZ plain").unwrap();
    unpack_kernel(&source, &target).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"MZ plain");

    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(b"MZ packed").unwrap();
    fs::write(&source, packed.finish().unwrap()).unwrap();
    unpack_kernel(&source, &target).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"MZ packed");
}

#[cfg(target_os = "linux")]
#[test]
fn only_the_named_program_leaves_the_archive() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("release.tgz");
    let packed = GzEncoder::new(File::create(&archive).unwrap(), Compression::fast());
    let mut builder = tar::Builder::new(packed);
    for (file, bytes) in [("release/jailer", b"no"), ("release/firecracker", b"it")] {
        let mut header = tar::Header::new_gnu();
        header.set_size(2);
        header.set_mode(0o755);
        builder.append_data(&mut header, file, &bytes[..]).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap();
    let target = root.path().join("firecracker");
    unpack_program(&archive, "release/firecracker", &target).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"it");
    assert!(unpack_program(&archive, "release/other", &target).is_err());
}
