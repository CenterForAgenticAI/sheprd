use super::*;

mod desktop;
mod env_remove;
mod file_dest;
#[cfg(unix)]
mod git;
mod receipts;

#[cfg(unix)]
#[allow(dead_code, clippy::disallowed_methods)]
#[path = "../../../test-support/sandbox.rs"]
mod sandbox;

const SECRET: &str = "sk_test_super_secret_999";

/// Roots for a worktree and a private credentials directory, with the file
/// store so no test reaches the system keyring.
fn roots<'a>(workspace: &'a Path, credentials: &'a Path, env: Option<&'a Path>) -> Roots<'a> {
    Roots {
        workspace: Some(workspace),
        credentials,
        store: Store::File,
        env,
    }
}

fn secret() -> SecretValue {
    SecretValue::new(SECRET.to_owned()).unwrap()
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}
