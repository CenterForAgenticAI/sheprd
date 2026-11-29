use crate::{
    RouteId,
    web_share::{
        AcmeValue, HOST_LEN, HostLabel, Zone, decode_visitor, encode_visitor,
        hello::{Hello, MAX_HELLO, read},
        is_label,
    },
};
use std::net::SocketAddr;

fn route(seed: u8) -> RouteId {
    RouteId::from_bytes([seed; 32])
}

#[test]
fn host_label_is_stable_base32_and_parses_back() {
    let label = HostLabel::of(&route(7));
    assert_eq!(label.as_str().len(), HOST_LEN);
    assert!(
        label
            .as_str()
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || (b'2'..=b'7').contains(&byte))
    );
    assert_eq!(HostLabel::of(&route(7)), label);
    assert_ne!(HostLabel::of(&route(8)), label);
    assert_eq!(
        HostLabel::parse(&label.as_str().to_ascii_uppercase()),
        Some(label)
    );
    assert_eq!(HostLabel::parse("short"), None);
    assert_eq!(HostLabel::parse("0000000000000000"), None);
}

#[test]
fn zone_finds_the_host_of_a_share_name_only() {
    let zone = Zone::parse("Fra1.Sheprd-Relay.dev.").unwrap();
    assert_eq!(zone.as_str(), "fra1.sheprd-relay.dev");
    let host = HostLabel::of(&route(1));
    let name = zone.share_name("k7q2m9xw", &host);
    assert_eq!(zone.host_of(&name), Some(host));
    assert_eq!(zone.host_of(&name.to_ascii_uppercase()), Some(host));
    assert_eq!(zone.host_of(&format!("{name}.")), Some(host));
    // The host alone, deeper names, other zones, and lookalikes are not shares.
    assert_eq!(zone.host_of(&format!("{host}.fra1.sheprd-relay.dev")), None);
    assert_eq!(
        zone.host_of(&format!("a.b.{host}.fra1.sheprd-relay.dev")),
        None
    );
    assert_eq!(
        zone.host_of(&format!("a.{host}.ams3.sheprd-relay.dev")),
        None
    );
    assert_eq!(
        zone.host_of(&format!("a.{host}.xfra1.sheprd-relay.dev")),
        None
    );
    assert_eq!(
        zone.host_of(&format!("-a.{host}.fra1.sheprd-relay.dev")),
        None
    );
    assert_eq!(zone.labels_under("fra1.sheprd-relay.dev"), Some(vec![]));
    assert_eq!(zone.labels_under("é.fra1.sheprd-relay.dev"), None);
    assert_eq!(zone.labels_under("ééééééééééééééééééééé.dev"), None);
    assert_eq!(
        zone.wildcard(&host),
        format!("*.{host}.fra1.sheprd-relay.dev")
    );
    assert_eq!(
        zone.acme_name(&host),
        format!("_acme-challenge.{host}.fra1.sheprd-relay.dev")
    );
    assert_eq!(Zone::parse("dev"), None);
    assert_eq!(Zone::parse("a..dev"), None);
    assert_eq!(Zone::parse(&format!("{}.dev", "a".repeat(240))), None);
}

#[test]
fn labels_follow_dns_rules() {
    assert!(is_label("a"));
    assert!(is_label("my-app2"));
    assert!(!is_label(""));
    assert!(!is_label("-a"));
    assert!(!is_label("a-"));
    assert!(!is_label("a_b"));
    assert!(!is_label(&"a".repeat(64)));
}

#[test]
fn acme_values_are_digests_only() {
    let value = "a".repeat(43);
    assert!(AcmeValue::parse(&value).is_some());
    assert!(AcmeValue::parse(&"_-Az09".repeat(8).chars().take(43).collect::<String>()).is_some());
    assert!(AcmeValue::parse(&"a".repeat(42)).is_none());
    assert!(AcmeValue::parse(&format!("{}\"", "a".repeat(42))).is_none());
    assert!(AcmeValue::parse(&format!("{} ", "a".repeat(42))).is_none());
}

#[test]
fn visitors_round_trip_mapped_and_not() {
    for text in ["203.0.113.9:51000", "[2001:db8::7]:443"] {
        let visitor: SocketAddr = text.parse().unwrap();
        assert_eq!(decode_visitor(&encode_visitor(visitor)), visitor);
    }
}

/// A ClientHello as a browser sends it, from rustls itself.
#[cfg(feature = "quic-server")]
pub(crate) fn rustls_hello(name: &str) -> Vec<u8> {
    use std::sync::Arc;
    let config = rustls::ClientConfig::builder_with_provider(crate::pin::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(name.to_owned()).unwrap();
    let mut client = rustls::ClientConnection::new(Arc::new(config), name).unwrap();
    let mut bytes = Vec::new();
    while client.wants_write() {
        client.write_tls(&mut bytes).unwrap();
    }
    bytes
}

#[cfg(feature = "quic-server")]
#[test]
fn reads_the_name_of_a_real_client_hello_however_it_arrives() {
    let bytes = rustls_hello("K7.Example.ORG");
    assert_eq!(read(&bytes), Hello::Name("k7.example.org".into()));
    // Every cut short of the whole asks for more.
    for cut in 0..bytes.len() {
        assert_eq!(read(&bytes[..cut]), Hello::Need, "cut at {cut}");
    }
    // Split over two records, as a TLS stack may.
    let body = &bytes[5..];
    let (first, second) = body.split_at(40);
    let mut split = Vec::new();
    for part in [first, second] {
        split.extend_from_slice(&[0x16, 0x03, 0x01]);
        split.extend_from_slice(&u16::try_from(part.len()).unwrap().to_be_bytes());
        split.extend_from_slice(part);
    }
    assert_eq!(read(&split), Hello::Name("k7.example.org".into()));
}

#[cfg(feature = "quic-server")]
#[test]
fn an_address_hello_has_no_name() {
    assert_eq!(read(&rustls_hello("192.0.2.1")), Hello::NoName);
}

#[test]
fn other_protocols_and_garbage_are_not_tls() {
    assert_eq!(read(b"GET / HTTP/1.1\r\n"), Hello::NotTls);
    assert_eq!(read(&[0x16, 0x03, 0x01, 0x00, 0x00]), Hello::NotTls);
    assert_eq!(read(&[0x17, 0x03, 0x03, 0x00, 0x10]), Hello::NotTls);
    // A handshake that is not a ClientHello.
    assert_eq!(
        read(&[0x16, 0x03, 0x03, 0x00, 0x04, 0x02, 0, 0, 0]),
        Hello::NotTls
    );
    // A ClientHello claiming more than the relay reads.
    assert_eq!(
        read(&[0x16, 0x03, 0x01, 0x00, 0x04, 0x01, 0x01, 0, 0]),
        Hello::NotTls
    );
    // Records that never finish a hello stop at the bound.
    let mut endless = Vec::new();
    while endless.len() <= MAX_HELLO {
        endless.extend_from_slice(&[0x16, 0x03, 0x01, 0x00, 0x01, 0x01]);
    }
    assert_eq!(read(&endless), Hello::NotTls);
}

#[test]
fn never_panics_on_truncated_or_flipped_bytes() {
    // A minimal hello with a name, built by hand, then mangled byte by byte.
    let name = b"a.example.org";
    let mut server_name = vec![0];
    server_name.extend_from_slice(&u16::try_from(name.len()).unwrap().to_be_bytes());
    server_name.extend_from_slice(name);
    let mut list = u16::try_from(server_name.len())
        .unwrap()
        .to_be_bytes()
        .to_vec();
    list.extend_from_slice(&server_name);
    let mut extension = vec![0, 0];
    extension.extend_from_slice(&u16::try_from(list.len()).unwrap().to_be_bytes());
    extension.extend_from_slice(&list);
    let mut body = vec![3, 3];
    body.extend_from_slice(&[0; 32]);
    body.extend_from_slice(&[0, 0, 2, 0x13, 0x01, 1, 0]);
    body.extend_from_slice(&u16::try_from(extension.len()).unwrap().to_be_bytes());
    body.extend_from_slice(&extension);
    let mut handshake = vec![1, 0];
    handshake.extend_from_slice(&u16::try_from(body.len()).unwrap().to_be_bytes());
    handshake.extend_from_slice(&body);
    let mut record = vec![0x16, 3, 1];
    record.extend_from_slice(&u16::try_from(handshake.len()).unwrap().to_be_bytes());
    record.extend_from_slice(&handshake);
    assert_eq!(read(&record), Hello::Name("a.example.org".into()));
    for index in 0..record.len() {
        for flip in [0x01, 0x80, 0xff] {
            let mut mangled = record.clone();
            mangled[index] ^= flip;
            let _ = read(&mangled);
        }
    }
}
