//! Neither exchange transport may open or populate a disabled host's index.
use std::{fs, process::Stdio};

#[test]
fn disabled_exchange_is_silent_and_leaves_no_database() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config");
    let state = dir.path().join("state");
    fs::create_dir_all(config.join("sheprd"))?;
    for key in ["enabled", "replicate"] {
        fs::write(
            config.join("sheprd/config-gpui.local.toml"),
            format!("[traces]\n{key} = false\n"),
        )?;
        for stream in [false, true] {
            let mut cmd = sheprd_client::new_command(env!("CARGO_BIN_EXE_sheprd-acp"));
            cmd.env_clear()
                .env("HOME", dir.path())
                .env("USERPROFILE", dir.path())
                .env("XDG_CONFIG_HOME", &config)
                .env("XDG_STATE_HOME", &state)
                .stdin(Stdio::null())
                .args(["traces", "exchange"]);
            if stream {
                cmd.arg("--stream");
            }
            let output = cmd.output()?;
            assert!(output.status.success(), "{output:?}");
            assert!(output.stdout.is_empty());
            assert!(!state.join("sheprd/app/traces").exists());
        }
    }
    Ok(())
}
