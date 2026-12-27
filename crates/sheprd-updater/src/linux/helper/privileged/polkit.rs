//! The PolicyKit rule that lets one user install Sheprd updates without a
//! password, written by the root helper when that user asked for it while
//! authorizing an update (`crate::authorize`).
//!
//! It covers exactly the command the updater runs: the installed verifier
//! with its install flag and a stage path. That verifier still installs
//! only a release signed by the key it embeds, and only one newer than the
//! installed one, so the rule never lets anything else run as root.
//! PolicyKit before 0.106 reads no rules, and is left as it is.

use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

const RULES: &str = "/etc/polkit-1/rules.d";
/// Before distribution rules (50-) so a stricter one cannot shadow it; one
/// per account, so one account's choice never replaces another's.
fn file(user: &str) -> String {
    format!("49-sheprd-updates-{user}.rules")
}

/// Writes the rule for the user with `uid`.
pub(super) fn allow(uid: u32) -> io::Result<()> {
    let passwd = fs::read_to_string("/etc/passwd")?;
    let user = user_name(&passwd, uid).ok_or_else(|| {
        io::Error::other("No-password Sheprd updates need a plain user name; the prompt stays")
    })?;
    // `directory` proves it and its ancestors root-owned and unwriteable to others.
    super::directory(Path::new(RULES), true).map_err(|_| {
        io::Error::other(
            "No-password Sheprd updates need PolicyKit 0.106 or newer with a root-owned /etc/polkit-1/rules.d",
        )
    })?;
    let name = file(user);
    let temporary = Path::new(RULES).join(format!(".{name}.tmp"));
    let _ = fs::remove_file(&temporary);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&temporary)?;
    file.write_all(rule(user).as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o644))?;
    fs::rename(&temporary, Path::new(RULES).join(name))
}

/// The name of `uid` in `passwd`, when it is a plain one that is safe to
/// quote in the rule.
fn user_name(passwd: &str, uid: u32) -> Option<&str> {
    let name = passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        let found: u32 = fields.nth(1)?.parse().ok()?;
        (found == uid).then_some(name)
    })?;
    let plain = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        && !name.starts_with(['-', '.']);
    plain.then_some(name)
}

fn rule(user: &str) -> String {
    format!(
        r#"// Written by Sheprd when {user} chose to install its updates without a
// password. Delete this file to be asked again.
polkit.addRule(function (action, subject) {{
    if (action.id == "org.freedesktop.policykit.exec" &&
        subject.user == "{user}" &&
        action.lookup("program") == "{program}" &&
        /^\/usr\/bin\/herdr-gpui --herdr-install-package-root \/[^ ]+$/.test(
            action.lookup("command_line") || "")) {{
        return polkit.Result.YES;
    }}
}});
"#,
        program = super::super::super::SYSTEM_EXECUTABLE,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\n\
        penso:x:1000:1000:Penso:/home/penso:/usr/bin/zsh\n\
        evil\":x:1001:1001::/home/e:/bin/sh\n\
        -opt:x:1002:1002::/:/bin/sh\n";

    #[test]
    fn finds_plain_names_only() {
        assert_eq!(user_name(PASSWD, 1000), Some("penso"));
        assert_eq!(user_name(PASSWD, 1001), None);
        assert_eq!(user_name(PASSWD, 1002), None);
        assert_eq!(user_name(PASSWD, 4242), None);
    }

    #[test]
    fn each_account_has_its_own_rule_file() {
        assert_eq!(file("penso"), "49-sheprd-updates-penso.rules");
        assert_ne!(file("penso"), file("other"));
    }

    #[test]
    fn the_rule_names_the_user_and_the_fixed_command() {
        let rule = rule("penso");
        assert!(rule.contains(r#"subject.user == "penso""#));
        assert!(rule.contains(r#"action.lookup("program") == "/usr/bin/herdr-gpui""#));
        assert!(rule.contains("--herdr-install-package-root"));
        // The flag matches the one the helper takes.
        assert!(rule.contains(crate::linux::helper::ROOT_FLAG));
    }
}
