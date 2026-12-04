#![cfg(feature = "runtime")]
// `sheprd-relay-agent` sits below `sheprd-client` in the crate graph, so this
// CLI test spawns its own binary directly with `std::process::Command`.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use sheprd_relay_agent::{authorized_keys::fleet_line, fleet};
use std::{fs, process::Command};

fn key(seed: u8) -> String {
    let blob = [
        &11u32.to_be_bytes()[..],
        b"ssh-ed25519",
        &32u32.to_be_bytes(),
        &[seed; 32],
    ]
    .concat();
    format!("ssh-ed25519 {}", STANDARD.encode(blob))
}

#[test]
fn fleet_scrub_removes_keys_from_bare_authorized_keys_filename() {
    let dir = tempfile::tempdir().unwrap();
    let state_dir = dir.path().join("state");
    fs::create_dir_all(&state_dir).unwrap();
    let ak_path = dir.path().join("authorized_keys");
    let keep = format!("{} me@laptop", key(5));
    let fleet_id = "0123456789abcdef";
    let fleet_entry = fleet_line(&format!("{fleet_id}:m1"), &key(1));
    let other_fleet_entry = fleet_line("fedcba9876543210:m2", &key(2));

    // Case 1: known fleet recorded in `lines` -> `set_fleet(Path::new("authorized_keys"), ..., &[])`.
    fs::write(state_dir.join(fleet::LINES), fleet_id).unwrap();
    fs::write(
        &ak_path,
        format!("{keep}\n{fleet_entry}\n{other_fleet_entry}\n"),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sheprd-relay-agent"))
        .current_dir(dir.path())
        .args([
            "--state-dir",
            state_dir.to_str().unwrap(),
            "fleet",
            "scrub",
            "--authorized-keys",
            "authorized_keys",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fleet scrub failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let after = fs::read_to_string(&ak_path).unwrap();
    assert!(after.contains(&keep), "user line lost: {after}");
    assert!(
        !after.contains(&fleet_entry),
        "fleet line left behind by bare-filename scrub: {after}"
    );
    assert!(
        after.contains(&other_fleet_entry),
        "unrelated fleet line should remain: {after}"
    );

    // Case 2: damaged `lines` record -> `clear_fleets(Path::new("authorized_keys"))`.
    fs::write(state_dir.join(fleet::LINES), "unknown").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sheprd-relay-agent"))
        .current_dir(dir.path())
        .args([
            "--state-dir",
            state_dir.to_str().unwrap(),
            "fleet",
            "scrub",
            "--authorized-keys",
            "authorized_keys",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fleet scrub (clear_fleets) failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let after = fs::read_to_string(&ak_path).unwrap();
    assert!(after.contains(&keep), "user line lost: {after}");
    assert!(
        !after.contains(&other_fleet_entry),
        "fleet line left behind by bare-filename clear_fleets: {after}"
    );
}
