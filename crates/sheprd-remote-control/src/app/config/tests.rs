use super::*;

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    remote: RemoteConfig,
}

fn parse(text: &str) -> RemoteConfig {
    toml::from_str::<File>(text).unwrap().remote
}

#[test]
fn settings_without_relays_have_not_decided_and_listen_on_none() {
    for text in ["", "[remote]\nenabled = true\n"] {
        let config = parse(text);
        assert!(config.relays_undecided());
        assert!(config.relays().is_empty());
    }
    assert!(RemoteConfig::default().relays_undecided());
    assert!(sheprd_relays().iter().all(|relay| relay.pin.is_some()));
}

#[test]
fn an_empty_list_is_a_decision_and_one_given_is_used() {
    let off = parse("[remote]\nrelays = []\n");
    assert!(!off.relays_undecided());
    assert!(off.relays().is_empty());
    let own = parse("[remote]\nrelays = [\"https://relay.example.org\"]\n");
    assert_eq!(own.relays(), [Relay::from("https://relay.example.org")]);
    // Declining writes the empty list, which stays a decision.
    let (key, value) = Edit::Relays(Vec::new()).entry().unwrap();
    assert_eq!(key, "relays");
    assert_eq!(value.as_array().map(toml_edit::Array::len), Some(0));
    // Agreeing writes Sheprd's relays with their names and pins.
    let config = RemoteConfig {
        relays: Some(sheprd_relays()),
        ..RemoteConfig::default()
    };
    assert!(config.check().is_ok());
}

/// The relays built in are the ones Sheprd's signed list names now.
#[test]
fn the_built_in_relays_match_the_signed_list() {
    #[derive(Deserialize)]
    struct Listed {
        endpoint: String,
        name: String,
        quic_pin: String,
    }
    #[derive(Deserialize)]
    struct List {
        relays: Vec<Listed>,
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../website/site/relays.json"
    );
    let list: List = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let listed: Vec<(String, String, String)> = list
        .relays
        .into_iter()
        .map(|relay| (relay.endpoint, relay.name, relay.quic_pin))
        .collect();
    let built: Vec<(String, String, String)> = SHEPRD_RELAYS
        .iter()
        .map(|(endpoint, name, pin)| ((*endpoint).into(), (*name).into(), (*pin).into()))
        .collect();
    assert_eq!(built, listed);
}
