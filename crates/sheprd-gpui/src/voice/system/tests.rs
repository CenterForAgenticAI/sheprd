use super::*;
use std::{
    ffi::OsString,
    os::unix::fs::symlink,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

fn make_executable(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    crate::test_executable::write(&path, format!("#!/bin/sh\n{body}\n"), 0o755).unwrap();
    path
}

fn join_paths(dirs: &[&Path]) -> OsString {
    std::env::join_paths(dirs.iter().copied()).unwrap()
}

#[test]
fn prefers_spd_say_over_espeak_ng_and_espeak_across_path_dirs() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    make_executable(first.path(), "espeak", "exit 0");
    make_executable(first.path(), "espeak-ng", "exit 0");
    let spd_say = make_executable(second.path(), "spd-say", "exit 0");

    let path = join_paths(&[first.path(), second.path()]);
    let voice = LinuxVoice::detect_in_path(Some(&path)).unwrap();
    assert_eq!(voice.engine, LinuxEngine::SpdSay);
    assert_eq!(voice.program, spd_say);
}

#[test]
fn falls_back_from_spd_say_to_espeak_ng_then_espeak() {
    let dir = tempfile::tempdir().unwrap();
    let espeak = make_executable(dir.path(), "espeak", "exit 0");
    let path = join_paths(&[dir.path()]);

    let detected = LinuxVoice::detect_in_path(Some(&path)).unwrap();
    assert_eq!(detected.engine, LinuxEngine::Espeak);
    assert_eq!(detected.program, espeak);

    let espeak_ng = make_executable(dir.path(), "espeak-ng", "exit 0");
    let detected = LinuxVoice::detect_in_path(Some(&path)).unwrap();
    assert_eq!(detected.engine, LinuxEngine::EspeakNg);
    assert_eq!(detected.program, espeak_ng);
}

#[test]
fn ignores_missing_non_executable_and_directory_entries() {
    let dir = tempfile::tempdir().unwrap();
    // Directory named like a TTS binary must not match.
    std::fs::create_dir(dir.path().join("spd-say")).unwrap();
    // Non-executable file must not match.
    crate::test_executable::write(dir.path().join("espeak-ng"), "#!/bin/sh\nexit 0\n", 0o644)
        .unwrap();

    let path = join_paths(&[dir.path()]);
    assert_eq!(LinuxVoice::detect_in_path(Some(&path)), None);
    assert_eq!(LinuxVoice::detect_in_path(Some(OsStr::new(""))), None);
    assert_eq!(LinuxVoice::detect_in_path(None), None);
}

#[test]
fn resolves_symlinked_tts_binary() {
    let bin_dir = tempfile::tempdir().unwrap();
    let target_dir = tempfile::tempdir().unwrap();
    let real = make_executable(target_dir.path(), "real-tts", "exit 0");
    let link = bin_dir.path().join("espeak-ng");
    symlink(&real, &link).unwrap();

    let path = join_paths(&[bin_dir.path()]);
    let detected = LinuxVoice::detect_in_path(Some(&path)).unwrap();
    assert_eq!(detected.engine, LinuxEngine::EspeakNg);
    assert_eq!(detected.program, link);
}

#[test]
fn builds_flag_safe_argv_for_every_linux_engine() {
    let dash_text = "-v --help -r 100";
    for (engine, expected) in [
        (LinuxEngine::SpdSay, vec!["--wait", "--", dash_text]),
        (LinuxEngine::EspeakNg, vec!["--", dash_text]),
        (LinuxEngine::Espeak, vec!["--", dash_text]),
    ] {
        let voice = LinuxVoice {
            program: PathBuf::from(format!("/usr/bin/{}", engine.binary_name())),
            engine,
        };
        let command = voice.build_command(dash_text);
        let args: Vec<&OsStr> = command.get_args().collect();
        let expected: Vec<&OsStr> = expected.into_iter().map(OsStr::new).collect();
        assert_eq!(args, expected);
    }
}

#[test]
fn passes_dash_prefixed_and_shell_metacharacter_text_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = dir.path().join("argv.txt");
    let pwned = dir.path().join("pwned");
    let script = format!(
        "for arg in \"$@\"; do printf '%s\\0' \"$arg\"; done > '{}'",
        recorded.display()
    );
    make_executable(dir.path(), "spd-say", &script);

    let path = join_paths(&[dir.path()]);
    let voice = LinuxVoice::detect_in_path(Some(&path)).unwrap();
    let hostile = format!("-v --help $(touch '{}') `id` ; rm -rf /", pwned.display());

    voice.speak(&hostile, || false).unwrap();

    assert!(
        !pwned.exists(),
        "spoken text must never be interpreted by a shell"
    );
    let raw = std::fs::read(&recorded).unwrap();
    let argv: Vec<&[u8]> = raw
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .collect();
    assert_eq!(
        argv,
        vec![b"--wait".as_slice(), b"--".as_slice(), hostile.as_bytes()]
    );
}

#[test]
fn strips_nul_bytes_and_skips_empty_text() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = dir.path().join("argv.txt");
    let script = format!(
        "for arg in \"$@\"; do printf '%s\\n' \"$arg\"; done > '{}'",
        recorded.display()
    );
    make_executable(dir.path(), "espeak-ng", &script);

    let path = join_paths(&[dir.path()]);
    let voice = LinuxVoice::detect_in_path(Some(&path)).unwrap();

    // Empty / NUL-only text should not spawn the executable at all.
    voice.speak("\0", || false).unwrap();
    assert!(!recorded.exists());

    // Embedded NUL bytes are stripped so execve never fails with InvalidInput.
    voice.speak("hello\0-world", || false).unwrap();
    let content = std::fs::read_to_string(&recorded).unwrap();
    assert_eq!(content, "--\nhello-world\n");
}

#[test]
fn cancellation_kills_and_reaps_the_running_tts_process() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("tts.pid");
    let tmp_file = dir.path().join("tts.pid.tmp");
    let script = format!(
        "printf '%s\\n' \"$$\" > '{tmp}'\nmv '{tmp}' '{pid}'\nexec sleep 60",
        tmp = tmp_file.display(),
        pid = pid_file.display()
    );
    make_executable(dir.path(), "spd-say", &script);

    let path = join_paths(&[dir.path()]);
    let voice = LinuxVoice::detect_in_path(Some(&path)).unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancelled = cancelled.clone();

    let worker = std::thread::spawn(move || {
        voice.speak("long sentence", || worker_cancelled.load(Ordering::Acquire))
    });

    // Wait deterministically for the fake TTS process to publish its PID.
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid: u32 = loop {
        if let Ok(contents) = std::fs::read_to_string(&pid_file)
            && let Ok(parsed) = contents.trim().parse()
        {
            break parsed;
        }
        assert!(Instant::now() < deadline, "fake TTS process did not start");
        std::thread::sleep(Duration::from_millis(10));
    };

    let cancel_started = Instant::now();
    cancelled.store(true, Ordering::Release);
    let result = worker.join().unwrap();
    assert!(
        result.is_ok(),
        "cancelled speech should not report an error: {result:?}"
    );
    assert!(
        cancel_started.elapsed() < Duration::from_secs(2),
        "cancellation took too long: {:?}",
        cancel_started.elapsed()
    );

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let dead_deadline = Instant::now() + Duration::from_secs(2);
        while !crate::test_process::is_dead(pid).unwrap() {
            assert!(
                Instant::now() < dead_deadline,
                "TTS child {pid} survived cancellation"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn already_cancelled_session_never_spawns_tts_process() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ran");
    make_executable(dir.path(), "espeak", &format!(": > '{}'", marker.display()));

    let path = join_paths(&[dir.path()]);
    let voice = LinuxVoice::detect_in_path(Some(&path)).unwrap();
    voice.speak("should not run", || true).unwrap();
    assert!(!marker.exists());
}
