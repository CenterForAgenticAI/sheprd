use crate::chat::{remote_program_script, remote_sheprd_acp_locate_script};

#[cfg(unix)]
#[test]
fn chats_reuse_the_exact_acp_build_installed_for_phone_pairing() {
    let home = tempfile::tempdir().unwrap();
    let directory = home
        .path()
        .join(".local/share/herdr-remote-control/bin")
        .join(crate::APP_VERSION);
    std::fs::create_dir_all(&directory).unwrap();
    let program = directory.join("sheprd-acp");
    crate::test_executable::write(
        &program,
        "#!/bin/sh\nprintf 'paired ACP %s\\n' \"$1\"\n",
        0o755,
    )
    .unwrap();
    for line in [
        remote_program_script("agents"),
        crate::chat::start::remote_command_line(
            sheprd_chat_protocol::Agent::Codex,
            None,
            sheprd_chat_protocol::PiProgram::default(),
        ),
    ] {
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &line])
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).starts_with("paired ACP "));
    }
}

#[test]
fn remote_chats_prefer_the_suite_over_older_user_commands() -> anyhow::Result<()> {
    use std::{fs, os::unix::fs::symlink, process::Command};

    for suite in [
        ".local/share/sheprd/desktop/bin",
        "Applications/Sheprd.app/Contents/MacOS",
    ] {
        let home = tempfile::tempdir()?;
        for dir in [".herdr/bin", ".cargo/bin", ".local/bin", suite] {
            let bin = home.path().join(dir);
            fs::create_dir_all(&bin)?;
            symlink(
                if dir == suite {
                    "/bin/echo"
                } else {
                    "/usr/bin/false"
                },
                bin.join("sheprd-acp"),
            )?;
        }
        let locate = format!(
            r#"{}; printf '%s' "$sheprd_acp""#,
            remote_sheprd_acp_locate_script()
        );
        for (script, expected) in [
            (
                locate,
                home.path()
                    .join(suite)
                    .join("sheprd-acp")
                    .to_string_lossy()
                    .into_owned(),
            ),
            (remote_program_script("agents"), "agents\n".to_owned()),
        ] {
            let result = Command::new("/bin/sh")
                .args(["-c", &script])
                .env_clear()
                .env("HOME", home.path())
                .env("PATH", "/usr/bin:/bin")
                .output()?;
            assert!(result.status.success(), "{result:?}");
            assert_eq!(String::from_utf8(result.stdout)?, expected);
        }
    }
    Ok(())
}
