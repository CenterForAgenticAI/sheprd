use super::*;

#[test]
fn failed_attempts_back_off_up_to_a_minute() {
    let mut delay = RETRY;
    let mut waits = Vec::new();
    for _ in 0..7 {
        waits.push(delay.as_secs());
        delay = next_retry(delay);
    }
    assert_eq!(waits, [3, 6, 12, 24, 48, 60, 60]);
}

#[cfg(unix)]
#[test]
fn a_missing_herdr_1_socket_is_waited_for_without_connecting() -> std::io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("herdr-client.sock");
    let target = ConnectTarget::Socket(path.clone());
    assert!(socket_absent(&target));
    std::fs::write(&path, b"")?;
    assert!(!socket_absent(&target));
    Ok(())
}

#[test]
fn remote_targets_are_never_treated_as_absent() {
    let target = ConnectTarget::Wsl {
        distro: "Ubuntu".into(),
        session: "default".into(),
    };
    assert!(!socket_absent(&target));
}
