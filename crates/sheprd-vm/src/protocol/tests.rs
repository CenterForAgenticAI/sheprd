#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use super::*;

fn round_trip<T>(value: T)
where
    T: Serialize + for<'a> Deserialize<'a> + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_vec(&value).unwrap();
    assert_eq!(serde_json::from_slice::<T>(&json).unwrap(), value);
}

#[test]
fn messages_survive_the_trip() {
    round_trip(Request::Start {
        spec: Spec {
            name: "default".to_owned(),
            cpus: 4,
            memory_gib: 8,
            width: 2560,
            height: 1600,
            fit: true,
            disk: "/machines/default/disk.img".into(),
            mac_address: "02:00:00:00:00:01".to_owned(),
            boot: Boot::Macos {
                hardware: vec![1],
                identity: vec![2],
                auxiliary: "/machines/default/auxiliary.bin".into(),
                installer: None,
            },
            state_file: Some("/machines/default/state.vzsave".into()),
            resume: true,
        },
    });
    round_trip(Request::GrantViewer {
        name: "sandbox".into(),
        ticket: "one-use".into(),
    });
    round_trip(Request::WatchOffline {
        name: "sandbox".into(),
        ticket: "one-use".into(),
    });
    round_trip(Request::Input {
        name: "default".to_owned(),
        input: Input::Pointer {
            pointer: Pointer::Down(Button::Left),
            x: 0.25,
            y: 0.75,
            modifiers: 0,
            clicks: 2,
        },
    });
    round_trip(Event::Changed {
        machine: Machine {
            name: "default".to_owned(),
            guest: Guest::Linux,
            fit: false,
            revision: 7,
            state: State::Failed {
                message: "no".to_owned(),
            },
        },
    });
}

#[test]
fn an_older_service_is_known_not_to_install_macos() {
    let old = r#"{"reply":"hello","protocol":1,"machines":[]}"#;
    assert_eq!(
        serde_json::from_str::<Reply>(old).unwrap(),
        Reply::Hello {
            protocol: 1,
            machines: Vec::new(),
            installs: false,
            sandboxes: false,
        }
    );
    round_trip(Request::InstallProgress {
        name: "mac".to_owned(),
    });
    round_trip(Reply::Installing { percent: 42 });
    round_trip(Reply::Macos {
        release: Release {
            url: "https://updates.cdn-apple.com/macos.ipsw".to_owned(),
            build: "26C91".to_owned(),
            version: "27.3.1".to_owned(),
            hardware: vec![1, 2],
            min_cpus: 2,
            min_memory_bytes: 4 << 30,
        },
    });
}

/// An older service may hear from a newer app, and the other way round.
#[test]
fn a_field_this_version_does_not_know_is_ignored() {
    let request: Request =
        serde_json::from_str(r#"{"request":"stop","name":"default","later":1}"#).unwrap();
    assert_eq!(
        request,
        Request::Stop {
            name: "default".to_owned()
        }
    );
}

#[test]
fn a_screen_is_even_and_within_bounds() {
    assert_eq!(screen_size(1001.7, 801.), (1000, 800));
    assert_eq!(screen_size(1., f64::NAN), (MIN_SIDE, MIN_SIDE));
    assert_eq!(screen_size(1e9, 1e9), (MAX_SIDE, MAX_SIDE));
}

#[test]
fn sandbox_boot_is_distinct_from_efi_and_only_exposes_its_agent() {
    let spec = Spec {
        name: "box".to_owned(),
        cpus: 2,
        memory_gib: 2,
        width: 0,
        height: 0,
        fit: false,
        disk: "/box/disk.img".into(),
        mac_address: String::new(),
        boot: Boot::LinuxSandbox {
            identity: vec![1, 2],
            kernel: "/shared/kernel".into(),
            base: "/shared/base.img".into(),
            tools: "/box/tools.tar".into(),
            agent_port: 7470,
        },
        state_file: None,
        resume: false,
    };
    assert!(spec.is_sandbox());
    assert_eq!(spec.guest(), Guest::Linux);
    assert!(spec.allows_port(7470));
    assert!(!spec.allows_port(7471));
    assert!(!spec.allows_port(22));
    round_trip(Request::Start { spec });
}

fn sandbox_spec() -> Spec {
    Spec {
        name: "sandbox".into(),
        cpus: 2,
        memory_gib: 2,
        width: 1280,
        height: 800,
        fit: false,
        disk: "/test/disk.img".into(),
        mac_address: "02:00:00:00:00:01".into(),
        boot: Boot::LinuxEfi {
            identity: vec![1],
            efi_vars: "/test/efi".into(),
            seed_iso: None,
            serial_log: None,
        },
        state_file: None,
        resume: false,
    }
}

#[test]
fn offline_requests_cannot_decode_as_normal_start_or_connect() {
    let spec = sandbox_spec();
    let boot = Request::StartOffline {
        spec: spec.clone(),
        project: Some(Project {
            root: "/checkout".into(),
            device: 1,
            inode: 2,
            writable: false,
        }),
    };
    assert_eq!(
        serde_json::to_value(&boot).unwrap()["request"],
        "start_offline_owned"
    );
    round_trip(boot);
    let connect = Request::ConnectOffline {
        name: spec.name.clone(),
        port: 7470,
    };
    assert_eq!(
        serde_json::to_value(&connect).unwrap()["request"],
        "connect_offline_owned"
    );
    round_trip(connect);
}

#[cfg(target_os = "macos")]
#[test]
fn offline_devices_reject_resume_and_macos_guests() {
    let mut spec = sandbox_spec();
    spec.resume = true;
    assert!(matches!(
        crate::configuration::build_with_devices(&spec, &Devices::Offline(None)),
        Err(crate::Error::Unsupported)
    ));
    spec.resume = false;
    spec.boot = Boot::Macos {
        hardware: vec![],
        identity: vec![],
        auxiliary: "/test/aux".into(),
        installer: None,
    };
    assert!(matches!(
        crate::configuration::build_with_devices(&spec, &Devices::Offline(None)),
        Err(crate::Error::Unsupported)
    ));
}
