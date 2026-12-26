//! The install scripts of the agents that must not need Node.js, run on a
//! `PATH` with no npm, for each system, with downloads that are made up.
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Output,
};

use sheprd_chat_protocol::Agent;

use super::super::{find_program, install::unix_install_script};

/// `uname -s` and `uname -m`, for each system there is a build for.
const SYSTEMS: [(&str, &str); 4] = [
    ("Darwin", "arm64"),
    ("Darwin", "x86_64"),
    ("Linux", "aarch64"),
    ("Linux", "x86_64"),
];

/// The agents, the program each installs, and part of the address of its
/// download on each of [`SYSTEMS`].
const AGENTS: [(Agent, &str, [&str; 4]); 3] = [
    (
        Agent::Antigravity,
        "agy",
        [
            "darwin-arm/cli_mac_arm64",
            "darwin-x64/cli_mac_x64",
            "linux-arm/cli_linux_arm64",
            "linux-x64/cli_linux_x64",
        ],
    ),
    (
        Agent::Claude,
        "claude",
        ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"],
    ),
    (
        Agent::Codex,
        "codex",
        [
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "aarch64-unknown-linux-musl",
            "x86_64-unknown-linux-musl",
        ],
    ),
];

/// Writes what the address names: a program, alone or in an archive under the
/// name the real one has.
const CURL: &str = r#"#!/bin/sh
echo "$2" >> "$HOME/downloads"
case "$2" in
  *.tar.gz)
    case "$2" in
      *codex-*) name="${2##*/}"; name="${name%.tar.gz}" ;;
      *) name=antigravity ;;
    esac
    printf '#!/bin/sh\necho installed\n' > "$HOME/$name"
    tar -czf "$4" -C "$HOME" "$name"
    ;;
  *) printf '#!/bin/sh\necho installed\n' > "$4" ;;
esac
"#;

/// Takes every digest, or none.
const DIGEST: &str = r#"#!/bin/sh
cat >> "$HOME/digests"
[ ! -e "$HOME/bad" ]
"#;

fn program(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs `agent`'s script in `home` as on the system `(os, arch)`.
fn install(home: &Path, agent: Agent, (os, arch): (&str, &str)) -> Output {
    let bin = home.join("bin");
    fs::create_dir(&bin).unwrap();
    for tool in ["cat", "gzip", "install", "mkdir", "mktemp", "rm", "tar"] {
        let real = find_program(tool, Some("/usr/bin:/bin".as_ref())).unwrap();
        symlink(real, bin.join(tool)).unwrap();
    }
    program(
        &bin.join("uname"),
        &format!("#!/bin/sh\n[ \"$1\" = -s ] && echo {os} || echo {arch}\n"),
    );
    program(&bin.join("curl"), CURL);
    program(&bin.join("sha256sum"), DIGEST);
    let script = unix_install_script(agent).unwrap();
    // This computer's own npm, codex or claude may be in these.
    let system = ":/opt/homebrew/bin:/usr/local/bin:";
    assert!(script.contains(system));
    crate::new_command("/bin/sh")
        .args(["-c", &script.replace(system, ":")])
        .env_clear()
        .env("HOME", home)
        .env("PATH", &bin)
        .output()
        .unwrap()
}

#[test]
fn the_big_agents_install_with_no_npm_on_every_system() {
    for (agent, name, builds) in AGENTS {
        for (system, build) in SYSTEMS.into_iter().zip(builds) {
            let case = format!("{} on {system:?}", agent.name());
            let home = tempfile::tempdir().unwrap();
            let output = install(home.path(), agent, system);
            assert!(output.status.success(), "{case}: {output:?}");
            let installed = home.path().join(".local/bin").join(name);
            let ran = crate::new_command(&installed).output().unwrap();
            assert_eq!(ran.stdout, b"installed\n", "{case}");
            let read = |file: &str| fs::read_to_string(home.path().join(file)).unwrap();
            let downloads = read("downloads");
            assert_eq!(downloads.lines().count(), 1, "{case}: {downloads}");
            assert!(downloads.contains(build), "{case}: {downloads}");
            // A whole SHA-256 was asked about.
            let digests = read("digests");
            let digest = digests.split_whitespace().next().unwrap_or_default();
            assert_eq!(digest.len(), 64, "{case}: {digests}");
        }
    }
}

#[test]
fn a_download_that_is_not_the_pinned_one_is_not_installed() {
    for (agent, name, _) in AGENTS {
        for system in SYSTEMS {
            let case = format!("{} on {system:?}", agent.name());
            let home = tempfile::tempdir().unwrap();
            fs::write(home.path().join("bad"), "").unwrap();
            let output = install(home.path(), agent, system);
            assert!(!output.status.success(), "{case}");
            let installed = home.path().join(".local/bin").join(name);
            assert!(!installed.exists(), "{case}");
        }
    }
}
