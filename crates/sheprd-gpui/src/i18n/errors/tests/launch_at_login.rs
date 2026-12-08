use super::*;
use crate::launch_at_login::Error;
use std::path::PathBuf;

#[cfg(windows)]
#[test]
fn every_launch_at_login_variant_has_a_message() {
    let registry = |operation| Error::Registry {
        operation,
        source: windows_result::Error::empty(),
    };
    assert_localized(&[
        Error::NoLauncher {
            path: PathBuf::from(r"C:\Program Files\Sheprd\herdr-gpui-launcher.exe"),
        },
        Error::CurrentExe(std::io::Error::other("disk on fire")),
        registry("open"),
        registry("read"),
        registry("write"),
        registry("remove"),
    ]);
}

#[cfg(target_os = "linux")]
#[test]
fn every_launch_at_login_variant_has_a_message() {
    let autostart = |operation| Error::Autostart {
        operation,
        path: PathBuf::from("/home/me/.config/autostart/org.sheprd.Sheprd.desktop"),
        source: std::io::Error::other("disk on fire"),
    };
    assert_localized(&[
        Error::CurrentExe(std::io::Error::other("disk on fire")),
        Error::ConfigRoot(sheprd_client::local_path::PathError::MissingHome),
        Error::ConfigRoot(sheprd_client::local_path::PathError::RelativeConfigRoot),
        Error::InvalidExecutablePath {
            path: PathBuf::from("/opt/sheprd\nbad"),
        },
        Error::UnsafePath {
            path: PathBuf::from("/home/me/.config/autostart/org.sheprd.Sheprd.desktop"),
        },
        Error::AutostartDir {
            path: PathBuf::from("/home/me/.config/autostart"),
            source: std::io::Error::other("disk on fire"),
        },
        autostart("read"),
        autostart("write"),
        autostart("remove"),
    ]);
}
