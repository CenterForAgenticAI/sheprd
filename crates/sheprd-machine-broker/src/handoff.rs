//! Read the human capability and approved text from stdin, never argv.
use serde::Deserialize;
use sheprd_machine_broker_client::{
    Client,
    protocol::{HandoffNote, LeaseId, MAX_HANDOFF_BYTES},
};
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    lease_id: LeaseId,
    note: Option<HandoffNote>,
}

fn read(input: impl Read) -> std::io::Result<Input> {
    let mut bytes = Vec::new();
    let limit = (MAX_HANDOFF_BYTES * 6 + 1024) as u64;
    input.take(limit + 1).read_to_end(&mut bytes)?;
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "expected a lease_id and optional valid note on stdin",
        )
    };
    if bytes.len() as u64 > limit {
        return Err(invalid());
    }
    let data: Input = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if data.lease_id.as_str().is_empty()
        || data
            .note
            .as_ref()
            .is_some_and(|note| note.validate().is_err())
    {
        return Err(invalid());
    }
    Ok(data)
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let path = match args {
        [] => super::resolve_socket(&super::Options::default())?,
        [flag, value] if flag == "--socket" => value.into(),
        [flag] if flag == "--help" || flag == "-h" => {
            println!(
                "sheprd-machine-broker hand-back [--socket PATH]\nRead JSON from stdin with lease_id and optional note containing screen_summary and user_note (2,048 UTF-8 bytes combined). Prints the resumed machine and owner as JSON."
            );
            return Ok(());
        }
        _ => return Err("usage: sheprd-machine-broker hand-back [--socket PATH]".into()),
    };
    let data = read(std::io::stdin().lock()).map_err(|e| e.to_string())?;
    let mut client = Client::connect(&path).map_err(|e| e.to_string())?;
    let (machine, owner) = match data.note {
        Some(note) => client.hand_back_with_note(&data.lease_id, note),
        None => client.hand_back(&data.lease_id),
    }
    .map_err(|e| e.to_string())?;
    println!("{}", serde_json::json!({"machine":machine,"owner":owner}));
    Ok(())
}

#[cfg(test)]
mod tests;
