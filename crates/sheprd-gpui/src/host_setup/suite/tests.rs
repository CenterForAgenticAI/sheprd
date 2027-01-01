#[cfg(unix)]
use crate::host_setup::suite::script;
use crate::host_setup::suite::{archive, percent};
use sheprd_updater::SuiteArchive;

#[test]
fn suite_uses_a_full_signed_build_and_requires_an_extractor() {
    assert_eq!(
        archive("Darwin arm64", "").ok(),
        Some((SuiteArchive::Mac, "universal-apple-darwin".into()))
    );
    assert_eq!(
        archive("Linux x86_64", "deb").ok(),
        Some((SuiteArchive::Deb, "x86_64-unknown-linux-gnu".into()))
    );
    assert_eq!(
        archive("Linux aarch64", "arch").ok(),
        Some((SuiteArchive::Arch, "aarch64-unknown-linux-gnu".into()))
    );
    assert!(archive("Linux x86_64", "").is_err());
    assert!(archive("Linux mips", "deb").is_err());
    assert_eq!(percent(999, 1000), 99);
    assert_eq!(percent(1, 0), 0);
}

#[cfg(unix)]
#[test]
fn suite_install_verifies_before_publishing_and_preserves_existing_tools() -> anyhow::Result<()> {
    use std::{
        fs,
        process::{Command, Stdio},
    };
    let home = tempfile::tempdir()?;
    let root = home.path();
    let bin = root.join("usr/bin");
    fs::create_dir_all(&bin)?;
    for name in [
        "sheprd",
        "sheprd-acp",
        "sheprd-remote-control",
        "sheprd-automate",
        "sheprd-nearby",
        "sheprd-notify",
        "sheprd-machine-broker",
        "herdr-core",
    ] {
        // macOS can refuse a relocated system executable. Keep it in place.
        std::os::unix::fs::symlink("/bin/echo", bin.join(name))?;
    }
    let package = root.join("package.tar");
    assert!(
        Command::new("tar")
            .current_dir(root)
            .args(["-cf", "package.tar", "usr"])
            .status()?
            .success()
    );
    let (_, sum) = crate::host_build::digest("suite", &package)?;
    let links = root.join(".local/bin");
    fs::create_dir_all(&links)?;
    fs::write(links.join("herdr-core"), "custom")?;
    let run = |sum: &str| -> anyhow::Result<bool> {
        let body = script(SuiteArchive::Arch, sum).replace(
            crate::remote_update::APP_CANDIDATES,
            r#""$HOME/.local/bin/sheprd""#,
        );
        Ok(Command::new("/bin/sh")
            .env_clear()
            .env("HOME", root)
            .env("PATH", "/usr/bin:/bin")
            .args(["-ec", &body])
            .stdin(Stdio::from(fs::File::open(&package)?))
            .stderr(Stdio::inherit())
            .output()?
            .status
            .success())
    };
    assert!(!run(&"0".repeat(64))?);
    assert!(!links.join("sheprd").exists());
    // A dangling custom link at the last command blocks publication.
    let app = links.join("sheprd");
    std::os::unix::fs::symlink("unavailable", &app)?;
    assert!(!run(&sum)?);
    assert_eq!(fs::read_link(&app)?, std::path::Path::new("unavailable"));
    assert!(!root.join(".local/share/sheprd/desktop").exists());
    assert!(!links.join("sheprd-acp").is_symlink());
    assert_eq!(fs::read(links.join("herdr-core"))?, b"custom");
    fs::remove_file(&app)?;
    assert!(run(&sum)?);
    assert!(links.join("sheprd-acp").is_file());
    assert!(links.join("sheprd-remote-control").is_file());
    assert_eq!(fs::read(links.join("herdr-core"))?, b"custom");
    assert!(run(&sum)?);
    Ok(())
}
