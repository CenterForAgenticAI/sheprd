//! OpenSSH's signature file (`PROTOCOL.sshsig`): the bytes signed for a Git
//! object, and the armored signature Git keeps, for a device's P-256 key and
//! the agents' own Ed25519 one.

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier as _};
use sha2::{Digest as _, Sha256, Sha512};

const ALGORITHM: &[u8] = b"ecdsa-sha2-nistp256";
const ED25519: &[u8] = b"ssh-ed25519";
const MAGIC: &[u8] = b"SSHSIG";
/// Git's own namespace: a signature for it is good for nothing else.
const NAMESPACE: &[u8] = b"git";
const HASH: &[u8] = b"sha512";
/// OpenSSH's own width.
const WIDTH: usize = 70;

fn string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// `bytes` as an SSH integer: no leading zeros but one that keeps it
/// positive.
fn integer(out: &mut Vec<u8>, bytes: &[u8]) {
    let first = bytes.iter().position(|byte| *byte != 0);
    let digits = first.map_or(&[][..], |first| &bytes[first..]);
    if digits.first().is_some_and(|byte| byte & 0x80 != 0) {
        string(out, &[&[0], digits].concat());
    } else {
        string(out, digits);
    }
}

fn key_blob(key: &VerifyingKey) -> Vec<u8> {
    let mut blob = Vec::new();
    string(&mut blob, ALGORITHM);
    string(&mut blob, b"nistp256");
    string(&mut blob, key.to_sec1_point(false).as_bytes());
    blob
}

/// `ecdsa-sha2-nistp256 AAAA…`, as GitHub and `allowed_signers` take it.
pub fn public_key(key: &VerifyingKey) -> String {
    format!("ecdsa-sha2-nistp256 {}", STANDARD.encode(key_blob(key)))
}

/// `SHA256:…` of a public key line, as GitHub lists it.
pub fn fingerprint(line: &str) -> Option<String> {
    let blob = STANDARD.decode(line.split(' ').nth(1)?).ok()?;
    let digest = STANDARD_NO_PAD.encode(Sha256::digest(blob));
    Some(format!("SHA256:{digest}"))
}

/// What a device signs to sign `object` for Git.
pub fn signed_data(object: &[u8]) -> Vec<u8> {
    let mut data = MAGIC.to_vec();
    string(&mut data, NAMESPACE);
    string(&mut data, b"");
    string(&mut data, HASH);
    string(&mut data, &Sha512::digest(object));
    data
}

/// The signature file for `object`, or `None` when `signature` (raw
/// `r || s`) is not `key`'s over it.
pub fn armored(key: &VerifyingKey, object: &[u8], signature: &[u8]) -> Option<String> {
    let parsed = Signature::from_slice(signature).ok()?;
    key.verify(&signed_data(object), &parsed).ok()?;
    let (r, s) = signature.split_at_checked(32)?;
    let mut numbers = Vec::new();
    integer(&mut numbers, r);
    integer(&mut numbers, s);
    Some(envelope(ALGORITHM, &key_blob(key), &numbers))
}

fn ed25519_blob(key: &ed25519_dalek::SigningKey) -> Vec<u8> {
    let mut blob = Vec::new();
    string(&mut blob, ED25519);
    string(&mut blob, key.verifying_key().as_bytes());
    blob
}

/// `ssh-ed25519 AAAA… COMMENT`.
pub(in crate::control) fn ed25519_public(key: &ed25519_dalek::SigningKey, comment: &str) -> String {
    format!(
        "ssh-ed25519 {} {comment}",
        STANDARD.encode(ed25519_blob(key))
    )
}

/// Whether `text` is one such line, which a page or a terminal may show.
pub(in crate::control) fn is_ed25519_public(text: &str) -> bool {
    let mut head = Vec::new();
    string(&mut head, ED25519);
    let mut words = text.split(' ');
    text.len() <= 1024
        // Nor what reorders or hides text without being a control character.
        && text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
        && words.next() == Some("ssh-ed25519")
        && words
            .next()
            .and_then(|key| STANDARD.decode(key).ok())
            .is_some_and(|blob| blob.starts_with(&head) && blob.len() == head.len() + 36)
}

/// The signature file for `signature`, made with `key`.
pub(in crate::control) fn ed25519_armored(
    key: &ed25519_dalek::SigningKey,
    signature: &[u8; 64],
) -> String {
    envelope(ED25519, &ed25519_blob(key), signature)
}

fn envelope(algorithm: &[u8], key: &[u8], signature: &[u8]) -> String {
    let mut inner = Vec::new();
    string(&mut inner, algorithm);
    string(&mut inner, signature);
    let mut blob = MAGIC.to_vec();
    blob.extend_from_slice(&1_u32.to_be_bytes());
    string(&mut blob, key);
    string(&mut blob, NAMESPACE);
    string(&mut blob, b"");
    string(&mut blob, HASH);
    string(&mut blob, &inner);
    let encoded = STANDARD.encode(blob);
    let mut text = "-----BEGIN SSH SIGNATURE-----\n".to_owned();
    let mut rest = encoded.as_str();
    while !rest.is_empty() {
        let (line, after) = rest.split_at(rest.len().min(WIDTH));
        text.push_str(line);
        text.push('\n');
        rest = after;
    }
    text.push_str("-----END SSH SIGNATURE-----\n");
    text
}
