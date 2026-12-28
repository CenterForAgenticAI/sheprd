//! New terminals use Herdr 2 unless the settings choose otherwise, which lets
//! a phone start a core where Herdr 1 is installed: read from the user's overrides first, then Sheprd's file.

use crate::hub::wake::chosen;
use sheprd_backend::TerminalBackend;

#[test]
fn the_overrides_decide_then_the_settings_and_otherwise_herdr_2() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config-gpui.toml");
    let overrides = dir.path().join("config-gpui.local.toml");
    assert_eq!(chosen(&settings), TerminalBackend::Core, "nothing says so");

    // Every settings file was written with the older switch off.
    std::fs::write(&settings, "herdr_2_terminals = false\n").unwrap();
    assert_eq!(chosen(&settings), TerminalBackend::Core);

    // Herdr 1 selected before Herdr 2 became the default.
    std::fs::write(&settings, "terminal_backend = 'herdr'\n").unwrap();
    assert_eq!(chosen(&settings), TerminalBackend::Core);

    std::fs::write(&settings, "terminal_backend = 'herdr-1'\n").unwrap();
    assert_eq!(chosen(&settings), TerminalBackend::Herdr);
    std::fs::write(&overrides, "terminal_backend = 'herdr-core'\n").unwrap();
    assert_eq!(
        chosen(&settings),
        TerminalBackend::Core,
        "the user's overrides win"
    );

    std::fs::write(&overrides, "terminal_backend = [\n").unwrap();
    assert_eq!(
        chosen(&settings),
        TerminalBackend::Herdr,
        "unreadable overrides leave the file"
    );
    std::fs::write(&overrides, "[remote]\nterminal_backend = 'herdr-core'\n").unwrap();
    assert_eq!(
        chosen(&settings),
        TerminalBackend::Herdr,
        "only the top-level setting counts"
    );
}

#[test]
fn a_broken_settings_file_does_not_hide_the_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config-gpui.toml");
    let overrides = dir.path().join("config-gpui.local.toml");
    std::fs::write(&settings, "terminal_backend = [\n").unwrap();
    std::fs::write(
        &overrides,
        "terminal_backend = \"herdr-core\"\nherdr_2_scrollback = 25000\n",
    )
    .unwrap();
    assert_eq!(chosen(&settings), TerminalBackend::Core);
    #[cfg(feature = "tmux")]
    assert_eq!(crate::hub::wake::scrollback(&settings), 25_000);

    // And the other way round: broken overrides leave the file's own choice.
    std::fs::write(&overrides, "terminal_backend = [\n").unwrap();
    std::fs::write(
        &settings,
        "terminal_backend = \"herdr-core\"\nherdr_2_scrollback = 25000\n",
    )
    .unwrap();
    assert_eq!(chosen(&settings), TerminalBackend::Core);
    #[cfg(feature = "tmux")]
    assert_eq!(crate::hub::wake::scrollback(&settings), 25_000);
}

#[test]
fn the_phone_and_desktop_resolve_the_same_backend_setting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.toml");
    std::fs::write(&path, "herdr_2_terminals=true\nterminal_backend='herdr-1'").unwrap();
    assert_eq!(chosen(&path), TerminalBackend::Herdr);
    std::fs::write(
        sheprd_client::settings_files::overrides_path(&path),
        "terminal_backend='tmux'",
    )
    .unwrap();
    assert_eq!(
        chosen(&path),
        if cfg!(feature = "tmux") {
            TerminalBackend::Tmux
        } else {
            TerminalBackend::Core
        }
    );
}

#[cfg(feature = "tmux")]
#[test]
fn scrollback_reads_overrides_then_settings_and_clamps() {
    use crate::hub::wake::{DEFAULT_SCROLLBACK, scrollback};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.toml");
    let overrides = sheprd_client::settings_files::overrides_path(&path);
    assert_eq!(scrollback(&path), DEFAULT_SCROLLBACK);

    std::fs::write(&path, "herdr_2_scrollback = 25000\n").unwrap();
    assert_eq!(scrollback(&path), 25_000);

    std::fs::write(&overrides, "herdr_2_scrollback = 500\n").unwrap();
    assert_eq!(scrollback(&path), 1_000);

    std::fs::write(&overrides, "herdr_2_scrollback = 999999\n").unwrap();
    assert_eq!(scrollback(&path), 100_000);

    std::fs::write(&overrides, "herdr_2_scrollback = -5\n").unwrap();
    assert_eq!(scrollback(&path), DEFAULT_SCROLLBACK);
}

#[test]
fn unmigrated_herdr_settings_apply_until_sheprd_settings_exist() {
    let dir = tempfile::tempdir().unwrap();
    let legacy_dir = dir.path().join("herdr");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    std::fs::write(
        legacy_dir.join("config-gpui.local.toml"),
        "terminal_backend = 'herdr-1'\n",
    )
    .unwrap();

    let sheprd_path = dir.path().join("sheprd/config-gpui.toml");
    assert_eq!(chosen(&sheprd_path), TerminalBackend::Herdr);

    std::fs::create_dir_all(dir.path().join("sheprd")).unwrap();
    std::fs::write(
        dir.path().join("sheprd/config-gpui.local.toml"),
        "terminal_backend = 'herdr-core'\n",
    )
    .unwrap();
    assert_eq!(chosen(&sheprd_path), TerminalBackend::Core);
}

#[test]
fn pi_program_reads_the_chat_setting_overrides_then_settings() {
    use sheprd_chat_protocol::PiProgram;
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config-gpui.toml");
    let overrides = dir.path().join("config-gpui.local.toml");
    assert_eq!(
        sheprd_client::settings_files::chat_pi_program_at(&settings).unwrap(),
        None,
        "nothing says so"
    );

    std::fs::write(&settings, "[chat]\npi_program = \"pi-bolt\"\n").unwrap();
    assert_eq!(
        sheprd_client::settings_files::chat_pi_program_at(&settings).unwrap(),
        Some(PiProgram::PiBolt)
    );

    std::fs::write(&overrides, "[chat]\npi_program = \"pig\"\n").unwrap();
    assert_eq!(
        sheprd_client::settings_files::chat_pi_program_at(&settings).unwrap(),
        Some(PiProgram::Pig),
        "overrides win"
    );

    std::fs::write(&settings, "[chat]\npi_program = \"nope\"\n").unwrap();
    std::fs::remove_file(&overrides).unwrap();
    assert_eq!(
        sheprd_client::settings_files::chat_pi_program_at(&settings).unwrap(),
        None,
        "an unknown program starts the default"
    );
}

#[test]
fn pi_program_reports_settings_that_cannot_be_read_or_parsed() {
    use sheprd_client::settings_files::{SettingsError, chat_pi_program_at};
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config-gpui.toml");

    std::fs::write(&settings, "[chat\npi_program = \"pig\"").unwrap();
    let error = chat_pi_program_at(&settings).unwrap_err();
    assert!(matches!(error, SettingsError::Parse { .. }));
    assert!(std::error::Error::source(&error).is_some());

    // A directory where the settings file belongs fails to read as text.
    std::fs::remove_file(&settings).unwrap();
    std::fs::create_dir(&settings).unwrap();
    let error = chat_pi_program_at(&settings).unwrap_err();
    assert!(matches!(error, SettingsError::Read { .. }));
    assert!(std::error::Error::source(&error).is_some());
    // "Unset" stays distinguishable: a missing file is `Ok(None)`.
    assert_eq!(
        chat_pi_program_at(&dir.path().join("unset.toml")).unwrap(),
        None
    );
}

/// The hub (launcher, new-workspace landing) and the isolated bots resolve
/// the pi program through `sheprd_client::settings_files::chat_pi_program`,
/// so one file, overrides-wins, and the legacy directory behave the same
/// for both.
#[test]
fn hub_and_bots_resolve_the_same_pi_program_from_one_file() {
    use sheprd_chat_protocol::PiProgram;
    use sheprd_client::settings_files::chat_pi_program_at;
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("sheprd").join("config-gpui.toml");
    let legacy = dir.path().join("herdr").join("config-gpui.toml");
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();

    // Neither exists: unset for both readers.
    assert_eq!(chat_pi_program_at(&settings).unwrap(), None);

    // A legacy personal config stands in until Sheprd's own files exist.
    std::fs::write(&legacy, "[chat]\npi_program = \"pi-bolt\"\n").unwrap();
    assert_eq!(
        chat_pi_program_at(&settings).unwrap(),
        Some(PiProgram::PiBolt),
        "legacy file"
    );

    // The overrides beside Sheprd's file win over the legacy one.
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(
        sheprd_client::settings_files::overrides_path(&settings),
        "[chat]\npi_program = \"pig\"\n",
    )
    .unwrap();
    assert_eq!(
        chat_pi_program_at(&settings).unwrap(),
        Some(PiProgram::Pig),
        "overrides win"
    );

    // The bots and the hub both enter through `chat_pi_program`, which is
    // this same resolver over the machine's settings directory; there is no
    // second reader to diverge from it.
}
