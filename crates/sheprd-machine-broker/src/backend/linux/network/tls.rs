//! Restricted tunnels require a complete TLS ClientHello with matching
//! cleartext SNI before sending any guest bytes. Never terminate TLS.

use std::io::{self, ErrorKind};

pub(super) fn hello(
    host: &str,
    mut read: impl FnMut(&mut [u8]) -> io::Result<()>,
) -> io::Result<Vec<u8>> {
    let mut header = [0; 5];
    read(&mut header)?;
    let length = usize::from(u16::from_be_bytes([header[3], header[4]]));
    if !matches!(header, [22, 3, 1..=3, _, _]) || length > 16384 {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut record = header.to_vec();
    record.resize(5 + length, 0);
    read(&mut record[5..])?;
    if !server_name(&record[5..]).is_some_and(|name| name.eq_ignore_ascii_case(host.as_bytes())) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(record)
}

fn take<'a>(data: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = data.split_at_checked(n)?;
    *data = tail;
    Some(head)
}

fn number(data: &mut &[u8]) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(
        take(data, 2)?.try_into().ok()?,
    )))
}

fn vector<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = number(data)?;
    take(data, len)
}

fn short<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = usize::from(*take(data, 1)?.first()?);
    take(data, len)
}

pub(super) fn server_name(mut data: &[u8]) -> Option<&[u8]> {
    // Handshake type and high byte of the three-byte length.
    if take(&mut data, 2)? != [1, 0] || number(&mut data)? != data.len() {
        return None;
    }
    take(&mut data, 34)?; // protocol version and random
    short(&mut data)?; // session id
    vector(&mut data)?; // cipher suites
    short(&mut data)?; // compression methods
    let mut extensions = vector(&mut data)?;
    if !data.is_empty() {
        return None;
    }
    let mut sni = None;
    while !extensions.is_empty() {
        let kind = number(&mut extensions)?;
        let mut value = vector(&mut extensions)?;
        match kind {
            0 if sni.is_none() => {
                let mut names = vector(&mut value)?;
                if !value.is_empty() || take(&mut names, 1)? != [0] {
                    return None;
                }
                sni = Some(vector(&mut names)?);
                if !names.is_empty() {
                    return None;
                }
            }
            0 | 0xfe0d | 0xffce => return None, // duplicate SNI, ECH or ESNI
            _ => {}
        }
    }
    sni
}
