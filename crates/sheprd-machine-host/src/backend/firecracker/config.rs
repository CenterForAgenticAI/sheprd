//! What Firecracker is told about a sandbox.

use crate::{Error, Result, Settings};
use serde_json::json;
use std::path::Path;

/// The most virtual processors Firecracker gives a guest.
const MAX_CPUS: u16 = 32;

/// The first partition of the base is Ubuntu's root. `noload` leaves its
/// journal alone, as the disk is read-only. The shell command after `--`
/// unpacks the tools disk and becomes its `init`, so the base is as Ubuntu
/// published it.
const BOOT_PREFIX: &str = "console=ttyS0 loglevel=4 reboot=k panic=1 random.trust_cpu=on \
root=/dev/vda1 ro rootflags=noload init=/bin/sh -- -c \
\"mount -t tmpfs -o mode=755 tmpfs /run && mkdir /run/sheprd && \
tar -xf /dev/vdb -C /run/sheprd && exec /run/sheprd/init";

/// The files a sandbox boots from.
pub struct Disks<'a> {
    pub kernel: &'a Path,
    pub base: &'a Path,
    pub tools: &'a Path,
    pub own: &'a Path,
}

/// Firecracker's configuration file. The order of the drives is the order
/// the guest names them in: `vda`, `vdb`, `vdc`.
pub fn build(disks: &Disks<'_>, settings: &Settings, agent: &Path) -> Result<Vec<u8>> {
    build_with_args(disks, settings, agent, "")
}

pub(super) fn template(disks: &Disks<'_>, settings: &Settings, agent: &Path) -> Result<Vec<u8>> {
    build_with_args(disks, settings, agent, " template")
}

fn build_with_args(
    disks: &Disks<'_>,
    settings: &Settings,
    agent: &Path,
    init_args: &str,
) -> Result<Vec<u8>> {
    let drive = |id: &str, path: &Path, read_only: bool| -> Result<serde_json::Value> {
        Ok(json!({
            "drive_id": id,
            "path_on_host": text(path)?,
            "is_root_device": false,
            "is_read_only": read_only,
        }))
    };
    let config = json!({
        "boot-source": {
            "kernel_image_path": text(disks.kernel)?,
            "boot_args": format!("{BOOT_PREFIX}{init_args}\""),
        },
        "drives": [
            drive("base", disks.base, true)?,
            drive("tools", disks.tools, true)?,
            drive("own", disks.own, false)?,
        ],
        "machine-config": {
            "vcpu_count": settings.cpus.clamp(1, MAX_CPUS),
            "mem_size_mib": u32::from(settings.memory_gib) * 1024,
        },
        // Each guest is alone on its own vsock device, so all have one number.
        "vsock": { "guest_cid": 3, "uds_path": text(agent)? },
        "entropy": {},
    });
    serde_json::to_vec_pretty(&config).map_err(|error| Error::Framework(error.to_string()))
}

pub(super) fn text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| {
        Error::Framework(format!(
            "Firecracker needs a UTF-8 path, not {}",
            path.display()
        ))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn built(settings: &Settings) -> serde_json::Value {
        let disks = Disks {
            kernel: Path::new("/base/kernel"),
            base: Path::new("/base/base.img"),
            tools: Path::new("/run/tools.tar"),
            own: Path::new("/machines/box/disk.img"),
        };
        serde_json::from_slice(&build(&disks, settings, Path::new("/run/agent.sock")).unwrap())
            .unwrap()
    }

    #[test]
    fn only_the_sandboxs_own_disk_is_writable_and_there_is_no_network() {
        let config = built(&Settings::default());
        let writable: Vec<_> = config["drives"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|drive| drive["is_read_only"] == false)
            .map(|drive| drive["path_on_host"].clone())
            .collect();
        assert_eq!(writable, ["/machines/box/disk.img"]);
        assert_eq!(config["drives"][0]["path_on_host"], "/base/base.img");
        assert_eq!(config["drives"][1]["path_on_host"], "/run/tools.tar");
        assert!(config.get("network-interfaces").is_none());
    }

    #[test]
    fn takes_the_machines_settings_within_firecrackers_limit() {
        let settings = Settings {
            cpus: 64,
            memory_gib: 2,
            ..Settings::default()
        };
        let config = built(&settings);
        assert_eq!(config["machine-config"]["vcpu_count"], 32);
        assert_eq!(config["machine-config"]["mem_size_mib"], 2048);
    }

    #[test]
    fn a_path_firecracker_cannot_read_is_refused() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
        assert!(text(Path::new(OsStr::from_bytes(b"/tmp/\xff"))).is_err());
    }
}
