//! A machine's hardware, as Virtualization.framework configures it.
//!
//! `objc2-virtualization` marks every call `unsafe`, as it does not check the
//! framework's threading rules. Configurations are plain value objects, built
//! and used on the calling thread.
#![allow(unsafe_code)]

use crate::{
    Error, Result,
    protocol::{Boot, Devices, Spec},
};
use objc2::{AnyThread as _, rc::Retained};
use objc2_foundation::{NSArray, NSData, NSError, NSString, NSURL};
use objc2_virtualization::{
    VZDiskImageStorageDeviceAttachment, VZEFIBootLoader, VZEFIVariableStore,
    VZFileSerialPortAttachment, VZGenericMachineIdentifier, VZGenericPlatformConfiguration,
    VZLinuxBootLoader, VZMACAddress, VZMacAuxiliaryStorage, VZMacGraphicsDeviceConfiguration,
    VZMacGraphicsDisplayConfiguration, VZMacHardwareModel, VZMacMachineIdentifier,
    VZMacOSBootLoader, VZMacPlatformConfiguration, VZNATNetworkDeviceAttachment,
    VZUSBKeyboardConfiguration, VZUSBMassStorageDeviceConfiguration,
    VZUSBScreenCoordinatePointingDeviceConfiguration, VZVirtioBlockDeviceConfiguration,
    VZVirtioConsoleDeviceSerialPortConfiguration, VZVirtioEntropyDeviceConfiguration,
    VZVirtioGraphicsDeviceConfiguration, VZVirtioGraphicsScanoutConfiguration,
    VZVirtioNetworkDeviceConfiguration, VZVirtioSocketDeviceConfiguration,
    VZVirtualMachineConfiguration,
};
use std::path::Path;

/// A 2x Retina mode for macOS displays, so text stays sharp.
pub(crate) const DISPLAY_PPI: isize = 220;

/// Builds and validates the configuration of the machine `spec` describes.
pub fn build(spec: &Spec) -> Result<Retained<VZVirtualMachineConfiguration>> {
    build_with_devices(spec, &Devices::Nat)
}

pub(crate) fn build_with_devices(
    spec: &Spec,
    devices: &Devices,
) -> Result<Retained<VZVirtualMachineConfiguration>> {
    if devices != &Devices::Nat
        && (spec.resume || spec.state_file.is_some() || !matches!(spec.boot, Boot::LinuxEfi { .. }))
    {
        return Err(Error::Unsupported);
    }
    match &spec.boot {
        Boot::Macos {
            hardware,
            identity,
            auxiliary,
            installer,
        } => build_macos_configuration(spec, hardware, identity, auxiliary, installer.as_deref()),
        Boot::LinuxSandbox {
            identity,
            kernel,
            base,
            tools,
            ..
        } => {
            let configuration = build_sandbox(spec, identity, kernel, base, tools)?;
            // SAFETY: the configuration was made on this thread.
            unsafe { configuration.validateWithError() }
                .map_err(|error| Error::Framework(description(&error)))?;
            Ok(configuration)
        }
        Boot::LinuxEfi {
            identity,
            efi_vars,
            seed_iso,
            serial_log,
        } => build_linux_efi_configuration(
            spec,
            identity,
            efi_vars,
            seed_iso.as_deref(),
            serial_log.as_deref(),
            devices,
        ),
    }
}

fn build_macos_configuration(
    spec: &Spec,
    hardware: &[u8],
    identity: &[u8],
    auxiliary: &Path,
    installer: Option<&Path>,
) -> Result<Retained<VZVirtualMachineConfiguration>> {
    let hardware = NSData::with_bytes(hardware);
    let identity_data = NSData::with_bytes(identity);
    let auxiliary = file_url(auxiliary);
    // SAFETY: plain configuration objects, built and used on this thread.
    // Each init is given the object its class requires.
    unsafe {
        let hardware =
            VZMacHardwareModel::initWithDataRepresentation(VZMacHardwareModel::alloc(), &hardware)
                .filter(|model| model.isSupported())
                .ok_or(Error::Hardware)?;
        let machine_id = VZMacMachineIdentifier::initWithDataRepresentation(
            VZMacMachineIdentifier::alloc(),
            &identity_data,
        )
        .ok_or(Error::Hardware)?;
        let platform = VZMacPlatformConfiguration::new();
        platform.setHardwareModel(&hardware);
        platform.setMachineIdentifier(&machine_id);
        let auxiliary =
            VZMacAuxiliaryStorage::initWithURL(VZMacAuxiliaryStorage::alloc(), &auxiliary);
        platform.setAuxiliaryStorage(Some(&auxiliary));

        let block = block_device(&spec.disk, false)?;

        let display =
            VZMacGraphicsDisplayConfiguration::initWithWidthInPixels_heightInPixels_pixelsPerInch(
                VZMacGraphicsDisplayConfiguration::alloc(),
                isize::try_from(spec.width).unwrap_or(isize::MAX),
                isize::try_from(spec.height).unwrap_or(isize::MAX),
                DISPLAY_PPI,
            );
        let graphics = VZMacGraphicsDeviceConfiguration::new();
        graphics.setDisplays(&NSArray::from_retained_slice(&[display]));

        let network = build_network(&spec.mac_address)?;

        let configuration = VZVirtualMachineConfiguration::new();
        let boot = VZMacOSBootLoader::new();
        configuration.setBootLoader(Some(&boot));
        configuration.setCPUCount(spec.cpus.into());
        configuration.setMemorySize(u64::from(spec.memory_gib) << 30);
        configuration.setPlatform(&platform);

        let mut storage = vec![Retained::into_super(block)];
        if let Some(installer) = installer {
            // A USB disk, so the guest shows it on the desktop as one plugged
            // in. Read-only: nothing in the guest changes it.
            let attachment = VZDiskImageStorageDeviceAttachment::initWithURL_readOnly_error(
                VZDiskImageStorageDeviceAttachment::alloc(),
                &file_url(installer),
                true,
            )
            .map_err(|error| Error::Framework(description(&error)))?;
            storage.push(Retained::into_super(
                VZUSBMassStorageDeviceConfiguration::initWithAttachment(
                    VZUSBMassStorageDeviceConfiguration::alloc(),
                    &attachment,
                ),
            ));
        }
        configuration.setStorageDevices(&NSArray::from_retained_slice(&storage));
        configuration.setGraphicsDevices(&NSArray::from_retained_slice(&[Retained::into_super(
            graphics,
        )]));
        attach_desktop_devices(&configuration, Some(network));
        configuration
            .validateWithError()
            .map_err(|error| Error::Framework(description(&error)))?;
        configuration
            .validateSaveRestoreSupportWithError()
            .map_err(|error| Error::Framework(description(&error)))?;
        Ok(configuration)
    }
}

fn linux_platform(identity: &[u8]) -> Result<Retained<VZGenericPlatformConfiguration>> {
    // SAFETY: configuration values created and used on the calling thread.
    unsafe {
        let machine_id = VZGenericMachineIdentifier::initWithDataRepresentation(
            VZGenericMachineIdentifier::alloc(),
            &NSData::with_bytes(identity),
        )
        .ok_or(Error::Hardware)?;
        let platform = VZGenericPlatformConfiguration::new();
        platform.setMachineIdentifier(&machine_id);
        Ok(platform)
    }
}

fn block_device(
    path: &Path,
    read_only: bool,
) -> Result<Retained<VZVirtioBlockDeviceConfiguration>> {
    // SAFETY: the file attachment and block device stay on this thread.
    unsafe {
        let attachment = VZDiskImageStorageDeviceAttachment::initWithURL_readOnly_error(
            VZDiskImageStorageDeviceAttachment::alloc(),
            &file_url(path),
            read_only,
        )
        .map_err(|error| Error::Framework(description(&error)))?;
        Ok(VZVirtioBlockDeviceConfiguration::initWithAttachment(
            VZVirtioBlockDeviceConfiguration::alloc(),
            &attachment,
        ))
    }
}

/// Keep this in step with the three disks expected by sandbox/init. The
/// kernel mounts Ubuntu without journal replay and runs the tools from RAM.
/// Leave out the Linux-only relays so the agent does not advertise a proxy
/// for which this host deliberately has no listener.
const SANDBOX_ARGS: &str = "loglevel=4 panic=1 random.trust_cpu=on \
root=/dev/vda1 rootwait ro rootflags=noload init=/bin/sh -- -c \
\"mount -t tmpfs -o mode=755 tmpfs /run && mkdir /run/sheprd && \
tar -xf /dev/vdb --exclude=agent/network.py --exclude=agent/forward.py \
-C /run/sheprd && exec /run/sheprd/init\"";

fn build_sandbox(
    spec: &Spec,
    identity: &[u8],
    kernel: &Path,
    base: &Path,
    tools: &Path,
) -> Result<Retained<VZVirtualMachineConfiguration>> {
    if !cfg!(target_arch = "aarch64") {
        return Err(Error::Hardware);
    }
    if spec.resume || spec.state_file.is_some() {
        return Err(Error::Refused(
            "A sandbox must boot from its kernel".to_owned(),
        ));
    }
    let platform = linux_platform(identity)?;
    let storage = [
        Retained::into_super(block_device(base, true)?),
        Retained::into_super(block_device(tools, true)?),
        Retained::into_super(block_device(&spec.disk, false)?),
    ];
    // SAFETY: configuration objects never leave this thread. Only the two
    // devices needed by init are added to the disks. No desktop defaults.
    unsafe {
        let boot =
            VZLinuxBootLoader::initWithKernelURL(VZLinuxBootLoader::alloc(), &file_url(kernel));
        boot.setCommandLine(&NSString::from_str(SANDBOX_ARGS));
        let configuration = VZVirtualMachineConfiguration::new();
        configuration.setPlatform(&platform);
        configuration.setBootLoader(Some(&boot));
        configuration.setCPUCount(spec.cpus.into());
        configuration.setMemorySize(u64::from(spec.memory_gib) << 30);
        configuration.setStorageDevices(&NSArray::from_retained_slice(&storage));
        attach_entropy_and_socket(&configuration);
        Ok(configuration)
    }
}

fn build_linux_efi_configuration(
    spec: &Spec,
    identity: &[u8],
    efi_vars: &Path,
    seed_iso: Option<&Path>,
    serial_log: Option<&Path>,
    devices: &Devices,
) -> Result<Retained<VZVirtualMachineConfiguration>> {
    let platform = linux_platform(identity)?;
    let efi_url = file_url(efi_vars);
    // SAFETY: plain configuration objects, built and used on this thread.
    unsafe {
        let variable_store = VZEFIVariableStore::initWithURL(VZEFIVariableStore::alloc(), &efi_url);
        let boot = VZEFIBootLoader::new();
        boot.setVariableStore(Some(&variable_store));

        let mut storage = vec![Retained::into_super(block_device(&spec.disk, false)?)];
        if let Some(seed_path) = seed_iso {
            storage.push(Retained::into_super(block_device(seed_path, true)?));
        }

        let scanout = VZVirtioGraphicsScanoutConfiguration::initWithWidthInPixels_heightInPixels(
            VZVirtioGraphicsScanoutConfiguration::alloc(),
            isize::try_from(spec.width).unwrap_or(isize::MAX),
            isize::try_from(spec.height).unwrap_or(isize::MAX),
        );
        let graphics = VZVirtioGraphicsDeviceConfiguration::new();
        graphics.setScanouts(&NSArray::from_retained_slice(&[scanout]));

        let configuration = VZVirtualMachineConfiguration::new();
        let network = match devices {
            Devices::Nat => Some(build_network(&spec.mac_address)?),
            Devices::Offline(project) => {
                if let Some(project) = project {
                    use objc2_virtualization::{
                        VZSharedDirectory, VZSingleDirectoryShare,
                        VZVirtioFileSystemDeviceConfiguration,
                    };
                    use std::os::unix::fs::MetadataExt;
                    if !project.root.is_absolute()
                        || project.root.to_str().is_none()
                        || project.root.canonicalize().ok().as_ref() != Some(&project.root)
                        || !project.root.symlink_metadata().is_ok_and(|m| {
                            m.is_dir() && (m.dev(), m.ino()) == (project.device, project.inode)
                        })
                    {
                        return Err(Error::Framework("invalid project directory".into()));
                    }
                    let directory = VZSharedDirectory::initWithURL_readOnly(
                        VZSharedDirectory::alloc(),
                        &file_url(&project.root),
                        !project.writable,
                    );
                    let share = VZSingleDirectoryShare::initWithDirectory(
                        VZSingleDirectoryShare::alloc(),
                        &directory,
                    );
                    let device = VZVirtioFileSystemDeviceConfiguration::initWithTag(
                        VZVirtioFileSystemDeviceConfiguration::alloc(),
                        &NSString::from_str("sheprd-project"),
                    );
                    device.setShare(Some(&share));
                    configuration.setDirectorySharingDevices(&NSArray::from_retained_slice(&[
                        Retained::into_super(device),
                    ]));
                }
                None
            }
        };
        configuration.setBootLoader(Some(&boot));
        configuration.setCPUCount(spec.cpus.into());
        configuration.setMemorySize(u64::from(spec.memory_gib) << 30);
        configuration.setPlatform(&platform);
        configuration.setStorageDevices(&NSArray::from_retained_slice(&storage));
        configuration.setGraphicsDevices(&NSArray::from_retained_slice(&[Retained::into_super(
            graphics,
        )]));
        if let Some(serial_path) = serial_log {
            let attachment = VZFileSerialPortAttachment::initWithURL_append_error(
                VZFileSerialPortAttachment::alloc(),
                &file_url(serial_path),
                true,
            )
            .map_err(|error| Error::Framework(description(&error)))?;
            let serial = VZVirtioConsoleDeviceSerialPortConfiguration::new();
            serial.setAttachment(Some(&attachment));
            configuration.setSerialPorts(&NSArray::from_retained_slice(&[Retained::into_super(
                serial,
            )]));
        }
        attach_desktop_devices(&configuration, network);
        configuration
            .validateWithError()
            .map_err(|error| Error::Framework(description(&error)))?;
        Ok(configuration)
    }
}

/// # Safety
/// Must be called on the configuration-building thread with valid objects.
unsafe fn build_network(address: &str) -> Result<Retained<VZVirtioNetworkDeviceConfiguration>> {
    // SAFETY: plain configuration objects created and configured on this thread.
    unsafe {
        let network = VZVirtioNetworkDeviceConfiguration::new();
        let address = NSString::from_str(address);
        let address =
            VZMACAddress::initWithString(VZMACAddress::alloc(), &address).ok_or(Error::Hardware)?;
        network.setMACAddress(&address);
        let nat = VZNATNetworkDeviceAttachment::new();
        network.setAttachment(Some(&nat));
        Ok(network)
    }
}

/// # Safety
/// Must be called on the configuration-building thread with valid objects.
unsafe fn attach_desktop_devices(
    configuration: &VZVirtualMachineConfiguration,
    network: Option<Retained<VZVirtioNetworkDeviceConfiguration>>,
) {
    // SAFETY: plain configuration objects created and attached on this thread.
    unsafe {
        configuration.setKeyboards(&NSArray::from_retained_slice(&[Retained::into_super(
            VZUSBKeyboardConfiguration::new(),
        )]));
        configuration.setPointingDevices(&NSArray::from_retained_slice(&[Retained::into_super(
            VZUSBScreenCoordinatePointingDeviceConfiguration::new(),
        )]));
        if let Some(network) = network {
            configuration.setNetworkDevices(&NSArray::from_retained_slice(&[
                Retained::into_super(network),
            ]));
        }
        attach_entropy_and_socket(configuration);
    }
}

fn attach_entropy_and_socket(configuration: &VZVirtualMachineConfiguration) {
    // SAFETY: plain configuration objects created and attached on this thread.
    unsafe {
        configuration.setEntropyDevices(&NSArray::from_retained_slice(&[Retained::into_super(
            VZVirtioEntropyDeviceConfiguration::new(),
        )]));
        // Sheprd Agent answers on this, with no network between.
        configuration.setSocketDevices(&NSArray::from_retained_slice(&[Retained::into_super(
            VZVirtioSocketDeviceConfiguration::new(),
        )]));
    }
}

pub fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

pub fn description(error: &NSError) -> String {
    error.localizedDescription().to_string()
}

#[cfg(all(test, target_arch = "aarch64"))]
#[test]
#[allow(clippy::unwrap_used, clippy::disallowed_methods)]
fn sandbox_has_only_its_three_disks_entropy_and_agent_socket() {
    use std::fs;
    let folder = std::env::temp_dir().join(format!("sheprd-vz-sandbox-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let kernel = folder.join("kernel");
    let base = folder.join("base.img");
    let tools = folder.join("tools.tar");
    let disk = folder.join("disk.img");
    for path in [&kernel, &base, &tools, &disk] {
        fs::write(path, [0; 4096]).unwrap();
    }
    // SAFETY: only configuration values are created. No entitlement, VM,
    // display or nested virtualization support is required.
    let identity = unsafe { VZGenericMachineIdentifier::new().dataRepresentation() }.to_vec();
    let spec = Spec {
        name: "box".into(),
        cpus: 2,
        memory_gib: 2,
        width: 0,
        height: 0,
        fit: false,
        disk,
        mac_address: String::new(),
        boot: Boot::LinuxSandbox {
            identity: identity.clone(),
            kernel: kernel.clone(),
            base: base.clone(),
            tools: tools.clone(),
            agent_port: 7470,
        },
        state_file: None,
        resume: false,
    };
    let config = build_sandbox(&spec, &identity, &kernel, &base, &tools).unwrap();
    // SAFETY: inspect these configuration objects on the thread that made them.
    unsafe {
        let loader = config
            .bootLoader()
            .unwrap()
            .downcast::<VZLinuxBootLoader>()
            .unwrap();
        assert_eq!(loader.kernelURL(), file_url(&kernel));
        assert!(loader.commandLine().to_string().contains("root=/dev/vda1"));
        assert!(
            loader
                .commandLine()
                .to_string()
                .contains("tar -xf /dev/vdb")
        );
        assert!(
            loader
                .commandLine()
                .to_string()
                .contains("--exclude=agent/network.py")
        );
        assert_eq!(config.storageDevices().len(), 3);
        for (i, (path, read_only)) in [(&base, true), (&tools, true), (&spec.disk, false)]
            .into_iter()
            .enumerate()
        {
            let attachment = config
                .storageDevices()
                .objectAtIndex(i)
                .attachment()
                .downcast::<VZDiskImageStorageDeviceAttachment>()
                .unwrap();
            assert_eq!(attachment.URL(), file_url(path));
            assert_eq!(attachment.isReadOnly(), read_only);
        }
        assert_eq!(config.entropyDevices().len(), 1);
        assert_eq!(config.socketDevices().len(), 1);
        assert!(config.networkDevices().is_empty());
        assert!(config.graphicsDevices().is_empty());
        assert!(config.keyboards().is_empty());
        assert!(config.pointingDevices().is_empty());
        assert!(config.directorySharingDevices().is_empty());
        assert!(config.serialPorts().is_empty());
    }
    fs::remove_dir_all(folder).unwrap();
}
