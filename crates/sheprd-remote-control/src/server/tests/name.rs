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
