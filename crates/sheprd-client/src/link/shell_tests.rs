use super::*;

#[cfg(unix)]
fn exited(code: i32) -> crate::Error {
    use std::os::unix::process::ExitStatusExt as _;
    crate::Error::ScriptExit {
        status: std::process::ExitStatus::from_raw(code << 8),
        stderr: String::new(),
    }
}

#[cfg(unix)]
#[test]
fn only_a_shell_that_cannot_run_sh_is_tried_as_windows() {
    // `cmd.exe` and PowerShell report a missing `/bin/sh` with 1.
    assert!(may_be_windows(&exited(1)));
    // No program, one too old to know `call`, and `ssh`'s own failure.
    for code in [MISSING, TOO_OLD, 255] {
        assert!(!may_be_windows(&exited(code)), "{code}");
    }
    assert!(!may_be_windows(&crate::Error::ScriptTimeout));
}

#[test]
fn the_windows_script_runs_the_call_and_tells_a_missing_program_apart() {
    let script = windows_script("metrics.history");
    assert!(script.contains("-ArgumentList 'call metrics.history'"));
    assert!(script.contains(r"Programs\Herdr UI\$name"), "{script}");
    assert!(script.contains("exit 44"));
    assert_ne!(WINDOWS_MISSING, NO_SHELL);
    // `cmd.exe` takes 8,191 characters, and base64 of UTF-16 needs 8/3 each.
    let line = crate::ssh::powershell::encoded_command(&script);
    assert!(line.len() < 8_000, "{}", line.len());
}
