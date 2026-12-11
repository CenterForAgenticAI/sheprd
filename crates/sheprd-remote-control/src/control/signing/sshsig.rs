//! OpenSSH's signature file (`PROTOCOL.sshsig`) for a P-256 key: the bytes
//! a device signs for a Git object, and the armored signature Git keeps.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier as _};
use sha2::{Digest as _, Sha512};

const ALGORITHM: &[u8] = b"ecdsa-sha2-nistp256";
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
    let mut inner = Vec::new();
    string(&mut inner, ALGORITHM);
    string(&mut inner, &numbers);
    let mut blob = MAGIC.to_vec();
    blob.extend_from_slice(&1_u32.to_be_bytes());
    string(&mut blob, &key_blob(key));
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
    Some(text)
}
