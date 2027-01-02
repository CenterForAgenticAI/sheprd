#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn the_extension_is_written_once_and_kept_current() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().join("pi");
    let path = install_in(&dir).unwrap();
    assert_eq!(path, dir.join(IMAGES_NAME));
    assert_eq!(fs::read_to_string(&path).unwrap(), IMAGES_SOURCE);
    // Another version, or a changed file, is replaced.
    fs::write(&path, "export default () => {}").unwrap();
    assert_eq!(install_in(&dir).unwrap(), path);
    assert_eq!(fs::read_to_string(&path).unwrap(), IMAGES_SOURCE);

    let mcp = install_mcp_in(&dir).unwrap();
    assert_eq!(mcp, dir.join(MCP_NAME));
    assert_eq!(fs::read_to_string(&mcp).unwrap(), MCP_SOURCE);
    let left: Vec<_> = fs::read_dir(&dir).unwrap().collect();
    assert_eq!(left.len(), 2, "no partial file stays");
}

#[test]
fn pi_starts_with_the_extension() {
    let extensions = [
        Path::new("/state/pi/sheprd-images.js"),
        Path::new("/state/pi/sheprd-mcp.js"),
    ];
    let args = crate::pi::args(Some("abc"), &extensions);
    let args: Vec<&str> = args.iter().map(|arg| arg.to_str().unwrap()).collect();
    assert_eq!(
        args,
        [
            "--mode",
            "rpc",
            "--extension",
            "/state/pi/sheprd-images.js",
            "--extension",
            "/state/pi/sheprd-mcp.js",
            "--session",
            "abc"
        ]
    );
}

fn run_node_tests(tests: &str) {
    let Ok(output) = sheprd_client::new_command("node")
        .arg("--test")
        .arg(tests)
        .output()
    else {
        eprintln!("skipped: no node to run {tests}");
        return;
    };
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The extensions' own tests, which need Node.js, as pi does.
#[test]
fn the_extension_passes_its_tests() {
    run_node_tests(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/pi/extension/images.test.mjs"
    ));
    run_node_tests(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/pi/extension/mcp.test.mjs"
    ));
}
