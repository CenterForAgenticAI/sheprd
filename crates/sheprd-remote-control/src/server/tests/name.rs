//! The name paired phones show for the computer.

use super::*;

#[test]
fn the_computer_takes_the_name_given_else_its_host_name() {
    assert_eq!(serve(&["serve", "--state-dir", "/s"]).name, None);
    assert_eq!(
        serve(&["serve", "--state-dir", "/s", "--name", "demo-studio"]).name,
        Some("demo-studio".to_owned())
    );
    assert!(USAGE.contains("--name NAME"));
}

#[test]
fn a_daemon_may_end_with_the_process_that_started_it() {
    assert!(!serve(&["serve", "--state-dir", "/s"]).exit_with_parent);
    assert!(serve(&["serve", "--state-dir", "/s", "--exit-with-parent"]).exit_with_parent);
    assert!(USAGE.contains("--exit-with-parent"));
}

#[test]
fn demo_mode_is_an_explicit_serve_flag() {
    assert!(!serve(&["serve", "--state-dir", "/s"]).demo);
    assert!(serve(&["serve", "--state-dir", "/s", "--demo"]).demo);
    assert!(USAGE.contains("--demo"));
}
