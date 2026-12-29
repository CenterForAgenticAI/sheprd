//! The person's own signing settings, read without Sheprd's: what signs
//! when no device does, and what verifies signatures.

use super::{CONFIG_ENV, Error, output};
use std::{
    ffi::OsString,
    fs,
    io::Write as _,
    path::Path,
    process::{Command, ExitCode, ExitStatus, Stdio},
};

/// `git` or a program it names, without the settings Sheprd added.
fn command(program: &str) -> Command {
    let mut command = sheprd_client::new_command(program);
    if let (Ok(ours), Ok(all)) = (
        std::env::var(CONFIG_ENV),
        std::env::var("GIT_CONFIG_PARAMETERS"),
    ) {
        let own = all.replace(&ours, "");
        if own.trim().is_empty() {
            command.env_remove("GIT_CONFIG_PARAMETERS");
        } else {
            command.env("GIT_CONFIG_PARAMETERS", own.trim());
        }
    }
    command
}

fn config(name: &str) -> Option<String> {
    output(command("git").args(["config", "--get", name]))
}

fn keygen() -> String {
    config("gpg.ssh.program").unwrap_or_else(|| "ssh-keygen".to_owned())
}

/// The program that signs in `format`, any but `ssh`, as Git picks it.
fn signer(format: Option<&str>) -> String {
    let (names, usual) = match format {
        Some("x509") => (r"^gpg\.x509\.program$", "gpgsm"),
        // Two names for one setting: the last one given wins.
        _ => (r"^gpg\.(openpgp\.)?program$", "gpg"),
    };
    output(command("git").args(["config", "--type=path", "--get-regexp", names]))
        .and_then(|all| Some(all.lines().last()?.split_once(' ')?.1.to_owned()))
        .unwrap_or_else(|| usual.to_owned())
}

fn code(status: ExitStatus) -> u8 {
    let code = status.code().and_then(|code| u8::try_from(code).ok());
    code.unwrap_or(1)
}

/// Runs the person's `ssh-keygen` with `args`, on this process's own pipes.
pub(super) fn pass(args: &[OsString]) -> ExitCode {
    match command(&keygen()).args(args).status() {
        Ok(status) => ExitCode::from(code(status)),
        Err(error) => {
            eprintln!("Sheprd: could not run ssh-keygen: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Whether signing every commit was Sheprd's setting, not the person's.
pub(super) fn never_asked() -> bool {
    std::env::var(CONFIG_ENV).is_ok_and(|ours| ours.contains("commit.gpgSign="))
}

/// Whether the person's settings for this repository say not to sign commits.
pub(super) fn declined() -> bool {
    let args = ["config", "--type=bool", "--get", "commit.gpgSign"];
    output(command("git").args(args)).as_deref() == Some("false")
}

/// Signs `buffer` as Git would have without Sheprd.
pub(super) fn sign(args: &[OsString], buffer: &Path, object: &[u8]) -> Result<u8, Error> {
    let key = config("user.signingKey");
    let format = config("gpg.format");
    if format.as_deref() == Some("ssh") {
        return ssh(args, key);
    }
    // Git keeps whatever the signature file holds, so an OpenPGP or X.509
    // one works through its SSH door.
    let key = key.or_else(committer).ok_or(Error::NoKey)?;
    let mut child = command(&signer(format.as_deref()))
        .args(["--status-fd=2", "-bsau", &key])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all(object)?;
    }
    let signed = child.wait_with_output()?;
    if signed.status.success() {
        fs::write(super::signature_file(buffer), signed.stdout)?;
    }
    Ok(code(signed.status))
}

fn committer() -> Option<String> {
    let ident = output(command("git").args(["var", "GIT_COMMITTER_IDENT"]))?;
    ident.rsplit_once("> ").map(|(who, _)| format!("{who}>"))
}

fn ssh(args: &[OsString], key: Option<String>) -> Result<u8, Error> {
    let key = match key {
        Some(key) => key,
        None => default_key().ok_or(Error::NoKey)?,
    };
    let literal = key
        .strip_prefix("key::")
        .or_else(|| key.starts_with("ssh-").then_some(key.as_str()));
    // Dropped, and so deleted, once `ssh-keygen` is done with it.
    let mut held = None;
    let file: OsString = match literal {
        Some(text) => {
            let mut file = tempfile::NamedTempFile::new()?;
            file.write_all(text.as_bytes())?;
            file.flush()?;
            held.insert(file).path().into()
        }
        None => output(command("git").args(["config", "--type=path", "--get", "user.signingKey"]))
            .unwrap_or(key)
            .into(),
    };
    let mut program = command(&keygen());
    program.args(["-Y", "sign", "-n", "git", "-f"]).arg(&file);
    // The agent holds a key given by its public half.
    if held.is_some() {
        program.arg("-U");
    }
    let status = program.args(args.last()).status()?;
    Ok(code(status))
}

/// The first key `gpg.ssh.defaultKeyCommand` prints, as Git reads it.
fn default_key() -> Option<String> {
    let run = config("gpg.ssh.defaultKeyCommand")?;
    output(command("sh").args(["-c", &run]))?
        .lines()
        .find(|line| line.starts_with("key::") || line.starts_with("ssh-"))
        .map(str::to_owned)
}
