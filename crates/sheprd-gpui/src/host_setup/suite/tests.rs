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

#[test]
fn blocked_or_failed_core_does_not_skip_chats() {
    use crate::host_setup::{
        install::Failed,
        plan::{Item, Need},
        suite::{Status, install_tools},
        survey::Survey,
    };
    use std::sync::atomic::AtomicBool;

    for curl in [false, true] {
        let mut survey = Survey::default();
        survey.tools.curl = curl;
        let (tx, rx) = async_channel::bounded(1);
        let result = install_tools(
            &survey,
            &AtomicBool::new(false),
            &tx,
            |item, _| match item {
                Item::Core => Err(Failed::Unsupported),
                Item::Chats => Ok(()),
                _ => panic!("unexpected tool"),
            },
        );
        let Err(result) = result else {
            panic!("Core must report a failure")
        };
        assert_eq!(rx.try_recv(), Ok(Status::Chats));
        match result.0.as_slice() {
            [(Item::Core, Failed::Blocked(Need::Curl))] => assert!(!curl),
            [(Item::Core, Failed::Unsupported)] => assert!(curl),
            _ => panic!("unexpected tool failures"),
        }
    }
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
    let marker = root.join(".local/share/sheprd/desktop/marker");
    fs::write(&marker, "original")?;
    fs::remove_file(&app)?;
    fs::remove_file(links.join("sheprd-acp"))?;
    let status = crate::remote_update::script(&["update", "status"]).replace(
        crate::remote_update::APP_CANDIDATES,
        r#""$HOME/.local/bin/sheprd""#,
    );
    let output = Command::new("/bin/sh")
        .env_clear()
        .env("HOME", root)
        .args(["-ec", &status])
        .output()?;
    assert!(output.status.success());
    assert_eq!(output.stdout, b"update status\n");
    assert!(!app.exists());
    assert!(run(&sum)?);
    assert!(run(&sum)?);
    assert!(app.is_file());
    assert!(links.join("sheprd-acp").is_file());
    assert_eq!(fs::read(marker)?, b"original");
    assert_eq!(fs::read(links.join("herdr-core"))?, b"custom");
    Ok(())
}
