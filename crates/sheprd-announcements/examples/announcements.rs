//! Checks an announcements file as clients will: `announcements FILE [--asc
//! FILE] [--sig FILE]`. Prints who signed it and its messages, or why a
//! client would refuse it, and exits non-zero then. `just announce-sign`
//! runs it after signing.

use sheprd_announcements::{Announcements, Signed};
use sheprd_relay_directory::signed::Signatures;
use std::{
    path::PathBuf,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

fn main() -> ExitCode {
    match run() {
        Ok(signed) => {
            let file = &signed.announcements;
            println!(
                "announcements.json: serial {}, expires {}, validated by {}",
                file.serial,
                file.expires,
                signed.signer.describe()
            );
            for message in &file.messages {
                println!(
                    "  {} [{:?}] {} (published {})",
                    message.id, message.level, message.title, message.published
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("announcements.json would be refused: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<Signed> {
    let mut arguments = std::env::args_os().skip(1);
    let path: PathBuf = arguments
        .next()
        .ok_or_else(|| anyhow::anyhow!("usage: announcements FILE [--asc FILE] [--sig FILE]"))?
        .into();
    let (mut asc, mut sig) = (None, None);
    while let Some(flag) = arguments.next() {
        let file: PathBuf = arguments
            .next()
            .ok_or_else(|| anyhow::anyhow!("{} needs a file", flag.to_string_lossy()))?
            .into();
        match flag.to_str() {
            Some("--asc") => asc = Some(std::fs::read(file)?),
            Some("--sig") => sig = Some(std::fs::read(file)?),
            _ => anyhow::bail!("unknown option {}", flag.to_string_lossy()),
        }
    }
    let bytes = std::fs::read(&path)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let signatures = Signatures {
        openpgp: asc.as_deref(),
        ed25519: sig.as_deref(),
    };
    Ok(Announcements::verify(&bytes, signatures, now, None)?)
}
