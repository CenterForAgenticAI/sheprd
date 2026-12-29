//! Making headless Linux sandboxes. Every sandbox shares one read-only base,
//! made once from pinned files: Ubuntu's cloud image, which desktop machines
//! start from too, the kernel Ubuntu publishes beside it, and, on Linux, Firecracker.
//! A sandbox of its own is then little more than an empty disk.

use super::{
    Error, STAGING,
    download::{self, Counter, file_error},
    downloads, forget_abandoned, linux, lock, qcow2,
};
use crate::{
    Display, Limits, Name, Result, Settings,
    configuration::new_identity_for,
    metadata::{self, BootMetadata, GuestArch, GuestMetadata, GuestOs, ImageIdentity},
    progress::Stage,
    store::{self, DISK, IDENTITY},
};
use flate2::read::MultiGzDecoder;
use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

/// What a sandbox's disk can grow to. The file is sparse.
const DISK_BYTES: u64 = 16 << 30;
/// Room kept free for a downloaded kernel or Firecracker.
const SMALL_ROOM: u64 = 200_000_000;
/// More than any kernel or Firecracker takes once unpacked.
const MAX_UNPACKED: u64 = 256 << 20;

#[cfg(target_os = "linux")]
const FIRECRACKER: &str = "firecracker";
const KERNEL: &str = "kernel";
const BASE_DISK: &str = "base.img";

/// A file with a digest known when Sheprd was built.
#[derive(Debug)]
struct Pinned {
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
}

/// The pinned files one base is made from. A sandbox records `version`, and
/// needs the same base for as long as it exists: its disk holds only what
/// differs from it. To update any file, add an entry rather than change one.
#[derive(Debug)]
struct Release {
    version: &'static str,
    ubuntu: &'static linux::CatalogEntry,
    kernel: Pinned,
    #[cfg(target_os = "linux")]
    firecracker: Pinned,
    /// Firecracker's path within its archive.
    #[cfg(target_os = "linux")]
    program: &'static str,
}

/// Newest first for each architecture.
const RELEASES: &[Release] = &[
    #[cfg(target_os = "linux")]
    Release {
        version: "24.04.5-20261017-fc1.19.0",
        ubuntu: &linux::UBUNTU_WAYLAND_AMD64,
        kernel: Pinned {
            file: "sandbox-kernel-x86_64-24.04.5-20261017",
            url: "https://cloud-images.ubuntu.com/noble/20261017/unpacked/noble-server-cloudimg-amd64-vmlinuz-generic",
            sha256: "41ba36d860aa0b0cd995f4ca8856d80249b244577e704929b55be13fbd1ebd2f",
        },
        firecracker: Pinned {
            file: "firecracker-v1.19.0-x86_64.tgz",
            url: "https://github.com/firecracker-microvm/firecracker/releases/download/v1.19.0/firecracker-v1.19.0-x86_64.tgz",
            sha256: "400ed33374acad0ab938d0462bfcc4b86a972ea0ae36c8caaab2cf9dc9df5d4a",
        },
        program: "release-v1.19.0-x86_64/firecracker-v1.19.0-x86_64",
    },
    Release {
        #[cfg(target_os = "linux")]
        version: "24.04.5-20261017-fc1.19.0",
        #[cfg(target_os = "macos")]
        version: "24.04.5-20261017-vz",
        ubuntu: &linux::UBUNTU_WAYLAND_ARM64,
        kernel: Pinned {
            file: "sandbox-kernel-arm64-24.04.5-20261017",
            url: "https://cloud-images.ubuntu.com/noble/20261017/unpacked/noble-server-cloudimg-arm64-vmlinuz-generic",
            sha256: "353bab8eeaad9caf931dd85fd7a7bf8800d2669d759c0369ffaba7abc03a7aff",
        },
        #[cfg(target_os = "linux")]
        firecracker: Pinned {
            file: "firecracker-v1.19.0-aarch64.tgz",
            url: "https://github.com/firecracker-microvm/firecracker/releases/download/v1.19.0/firecracker-v1.19.0-aarch64.tgz",
            sha256: "73ff6d342a3a318c8c233325dbcbc422ee40713ea174d53c190bf76cd2f6d19d",
        },
        #[cfg(target_os = "linux")]
        program: "release-v1.19.0-aarch64/firecracker-v1.19.0-aarch64",
    },
];

/// The catalog ID that asks for a sandbox instead of a desktop machine.
pub const IMAGE_ID: &str = "sandbox";

impl Release {
    fn newest() -> Result<&'static Self> {
        RELEASES
            .iter()
            .find(|release| release.ubuntu.arch == GuestArch::host())
            .ok_or_else(|| Error::UnknownImage(IMAGE_ID.to_owned()).into())
    }

    fn identity(&self) -> ImageIdentity {
        ImageIdentity {
            id: IMAGE_ID.to_owned(),
            version: Some(self.version.to_owned()),
            sha256: None,
        }
    }
}

/// The files every sandbox of one release shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    #[cfg(target_os = "linux")]
    pub firecracker: PathBuf,
    pub kernel: PathBuf,
    pub disk: PathBuf,
}

impl Base {
    /// The base a machine made from `image` needs.
    pub fn find(image: Option<&ImageIdentity>) -> Result<Self> {
        Self::find_in(&bases()?, image)
    }

    /// The version becomes a path only once it matches a known release, as a
    /// machine's metadata may come from elsewhere.
    fn find_in(bases: &Path, image: Option<&ImageIdentity>) -> Result<Self> {
        let release = image.and_then(|image| {
            RELEASES.iter().find(|release| {
                release.ubuntu.arch == GuestArch::host()
                    && image.id == IMAGE_ID
                    && image.version.as_deref() == Some(release.version)
            })
        });
        let Some(release) = release else {
            let label = image.map_or_else(|| IMAGE_ID.to_owned(), ImageIdentity::label);
            return Err(Error::UnknownImage(label).into());
        };
        let folder = bases.join(release.version);
        let base = Self::in_folder(&folder);
        if base.is_whole() {
            Ok(base)
        } else {
            Err(crate::Error::NotInstalled(folder))
        }
    }

    fn in_folder(folder: &Path) -> Self {
        Self {
            #[cfg(target_os = "linux")]
            firecracker: folder.join(FIRECRACKER),
            kernel: folder.join(KERNEL),
            disk: folder.join(BASE_DISK),
        }
    }

    fn is_whole(&self) -> bool {
        [
            #[cfg(target_os = "linux")]
            &self.firecracker,
            &self.kernel,
            &self.disk,
        ]
        .iter()
        .all(|file| file.is_file())
    }
}

/// The folder that holds every base, beside the machines.
fn bases() -> Result<PathBuf> {
    let state = sheprd_client::local_path::state_dir().ok_or(crate::Error::NoStateDir)?;
    Ok(state.join("machine-sandbox-bases"))
}

/// Makes sandbox `name`, and first the base if this computer has none yet.
/// Blocks until done; set `counter.cancel` to stop it, which leaves no machine
/// and keeps what was downloaded.
pub fn provision(name: &Name, counter: &Counter, on_stage: impl FnMut(Stage)) -> Result<PathBuf> {
    let folders = Folders {
        machines: store::root()?,
        downloads: downloads()?,
        bases: bases()?,
    };
    provision_in(&folders, Release::newest()?, name, counter, on_stage)
}

struct Folders {
    machines: PathBuf,
    downloads: PathBuf,
    bases: PathBuf,
}

fn provision_in(
    folders: &Folders,
    release: &Release,
    name: &Name,
    counter: &Counter,
    mut on_stage: impl FnMut(Stage),
) -> Result<PathBuf> {
    if folders.machines.join(name.as_str()).exists() {
        return Err(crate::Error::Exists(name.clone()));
    }
    cancelled(counter)?;
    // Desktop machines start from the same Ubuntu download.
    let _lock = lock(&folders.downloads, linux::LOCK)?;
    let folder = folders.bases.join(release.version);
    if !Base::in_folder(&folder).is_whole() {
        make_base(folders, release, counter, &mut on_stage)?;
    }
    cancelled(counter)?;
    on_stage(Stage::Preparing);
    let staging = prepare(&folders.machines, release)?;
    linux::publish_in(staging, &folders.machines, name)
}

/// Downloads and checks the pinned files, and puts the base together in a
/// folder that appears whole or not at all.
fn make_base(
    folders: &Folders,
    release: &Release,
    counter: &Counter,
    on_stage: &mut impl FnMut(Stage),
) -> Result<()> {
    let ubuntu = folders
        .downloads
        .join(linux::download_filename(release.ubuntu));
    let kernel = folders.downloads.join(release.kernel.file);
    #[cfg(target_os = "linux")]
    let archive = folders.downloads.join(release.firecracker.file);
    let files = [
        #[cfg(target_os = "linux")]
        (
            &archive,
            release.firecracker.url,
            release.firecracker.sha256,
            SMALL_ROOM,
        ),
        (
            &kernel,
            release.kernel.url,
            release.kernel.sha256,
            SMALL_ROOM,
        ),
        (
            &ubuntu,
            release.ubuntu.url,
            release.ubuntu.sha256,
            download::LINUX_INSTALL_ROOM,
        ),
    ];
    on_stage(Stage::Downloading);
    let agent = download::agent();
    for (file, url, _, room) in files {
        download::fetch(&agent, url, file, room, counter)?;
        cancelled(counter)?;
    }
    on_stage(Stage::Verifying);
    for (file, _, sha256, _) in files {
        download::verify_sha256(file, sha256, &counter.cancel)?;
    }

    on_stage(Stage::Preparing);
    fs::create_dir_all(&folders.bases)
        .map_err(|source| store::write_error(&folders.bases, source))?;
    forget_abandoned(&folders.bases);
    let staging = staging_in(&folders.bases)?;
    let base = Base::in_folder(staging.path());
    #[cfg(target_os = "linux")]
    unpack_program(&archive, release.program, &base.firecracker)?;
    unpack_kernel(&kernel, &base.kernel)?;
    qcow2::convert_to_raw(&ubuntu, &base.disk, 0, &counter.cancel)?;
    #[cfg(target_os = "linux")]
    set_mode(&base.firecracker, 0o555)?;
    set_mode(&base.kernel, 0o444)?;
    set_mode(&base.disk, 0o444)?;
    cancelled(counter)?;

    let target = folders.bases.join(release.version);
    // One that lost a file is no use to any sandbox.
    store::delete_folder(&target)?;
    fs::rename(staging.path(), &target).map_err(|source| store::write_error(&target, source))?;
    let _ = staging.keep();
    // The Ubuntu image stays for the next desktop machine.
    #[cfg(target_os = "linux")]
    let _ = fs::remove_file(archive);
    let _ = fs::remove_file(kernel);
    Ok(())
}

/// Lays out a sandbox's own files: a blank disk, which the guest formats the
/// first time it boots, and who the machine is.
fn prepare(machines: &Path, release: &Release) -> Result<tempfile::TempDir> {
    fs::create_dir_all(machines).map_err(|source| store::write_error(machines, source))?;
    forget_abandoned(machines);
    let staging = staging_in(machines)?;
    let folder = staging.path();
    let identity = folder.join(IDENTITY);
    fs::write(&identity, new_identity_for(&BootMetadata::LinuxFirecracker))
        .map_err(|source| store::write_error(&identity, source))?;
    metadata::write_in(
        folder,
        &GuestMetadata::linux_sandbox(release.ubuntu.arch, release.identity()),
    )?;
    store::write_settings(
        folder,
        &first_settings(&Limits::host_for_guest(GuestOs::Linux)),
    )?;
    let disk = folder.join(DISK);
    File::create(&disk)
        .and_then(|file| file.set_len(DISK_BYTES))
        .map_err(|source| store::write_error(&disk, source))?;
    Ok(staging)
}

/// The least a Linux machine takes, so that many fit. The guest only takes
/// the memory it uses from the host.
fn first_settings(limits: &Limits) -> Settings {
    Settings {
        cpus: *limits.cpus.start(),
        memory_gib: *limits.memory_gib.start(),
        display: Display::Fit,
    }
}

fn staging_in(root: &Path) -> Result<tempfile::TempDir> {
    tempfile::Builder::new()
        .prefix(STAGING)
        .tempdir_in(root)
        .map_err(|source| store::write_error(root, source))
}

/// Takes Firecracker alone out of its release archive.
#[cfg(target_os = "linux")]
fn unpack_program(archive: &Path, program: &str, target: &Path) -> Result<(), Error> {
    let unreadable = |source| file_error(archive, source);
    let file = File::open(archive).map_err(unreadable)?;
    let mut archive = tar::Archive::new(MultiGzDecoder::new(file));
    for entry in archive.entries().map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        if entry.header().entry_type().is_file()
            && entry.path().map_err(unreadable)? == Path::new(program)
        {
            return write_bounded(entry, target);
        }
    }
    Err(Error::ImageFormat(format!("no {program} in the archive")))
}

/// Copies the kernel, unpacked if it is compressed: Ubuntu compresses the
/// ARM one as a whole. Both hosts need the uncompressed kernel image.
fn unpack_kernel(source: &Path, target: &Path) -> Result<(), Error> {
    let unreadable = |error| file_error(source, error);
    let mut start = Vec::new();
    File::open(source)
        .map_err(unreadable)?
        .take(2)
        .read_to_end(&mut start)
        .map_err(unreadable)?;
    let file = File::open(source).map_err(unreadable)?;
    if start == [0x1f, 0x8b] {
        write_bounded(MultiGzDecoder::new(file), target)
    } else {
        write_bounded(file, target)
    }
}

fn write_bounded(source: impl Read, target: &Path) -> Result<(), Error> {
    let failed = |error| file_error(target, error);
    let mut file = File::create(target).map_err(failed)?;
    let written = io::copy(&mut source.take(MAX_UNPACKED + 1), &mut file).map_err(failed)?;
    if written > MAX_UNPACKED {
        return Err(Error::ImageFormat("unpacked file is too large".to_owned()));
    }
    Ok(())
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|source| store::write_error(path, source))
}

fn cancelled(counter: &Counter) -> Result<()> {
    match counter.cancel.load(Ordering::Relaxed) {
        true => Err(Error::Cancelled.into()),
        false => Ok(()),
    }
}

#[cfg(all(test, any(target_os = "linux", target_arch = "aarch64")))]
mod tests;
