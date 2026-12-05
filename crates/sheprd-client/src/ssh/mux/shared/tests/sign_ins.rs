use super::*;
use crate::ssh::mux::{Wait, shared::signin::SIGN_INS};

#[test]
fn many_hosts_sign_in_a_few_at_a_time() {
    // Each login marks itself signing in, notes how many were at once, and
    // takes a moment, as a key waiting for a touch does.
    let (registry, fixture) = fake(
        "sign-ins",
        r#"mark="$(dirname "$pid")/signing.$$"
: > "$mark"
ls "$(dirname "$pid")" | grep -c '^signing\.' >> "$(dirname "$pid")/peaks"
sleep 0.3
rm -f "$mark"
echo $$ > "$pid"; : > "$socket"; exec sleep 30"#,
    );
    let hosts = 10;
    let channels: Vec<Channel> = thread::scope(|scope| {
        let handles: Vec<_> = (0..hosts)
            .map(|index| {
                let registry = &registry;
                scope.spawn(move || {
                    match registry.open(
                        &format!("build-{index:02}"),
                        Lane::Quick,
                        Instant::now() + WAIT,
                        || false,
                    ) {
                        Open::Shared(channel) => channel,
                        other => panic!("expected a shared channel, got {other:?}"),
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(channels.len(), hosts);
    assert_eq!(fixture.starts(), hosts);
    let peaks = fs::read_to_string(fixture.dir.join("peaks")).unwrap();
    let peak = peaks
        .lines()
        .map(|line| line.trim().parse::<usize>().unwrap())
        .max()
        .unwrap();
    assert!(peak <= SIGN_INS, "{peak} signed in at once");
    assert!(peak > 1, "hosts still sign in side by side");
}

/// Logins that take a moment each, one at a time: the last host's turn
/// comes after its command's whole explicit budget, but not after the usual
/// wait, which does not count the time its login waits for a turn.
#[test]
fn a_login_waiting_for_its_turn_does_not_use_up_the_usual_wait() {
    let (_, fixture) = fake(
        "turns",
        r#"sleep 0.4; echo $$ > "$pid"; : > "$socket"; exec sleep 30"#,
    );
    let program = fixture.dir.join("ssh");
    let open = |registry: &Arc<Registry>, excused: bool| {
        thread::scope(|scope| {
            let handles: Vec<_> = (0..3)
                .map(|index| {
                    scope.spawn(move || {
                        let wait = Wait {
                            until: Instant::now() + Duration::from_millis(1000),
                            turns_excused: excused,
                        };
                        registry.open_with_keys(
                            &format!("turn-{excused}-{index}"),
                            HostKeys::Verify,
                            Lane::Quick,
                            wait,
                            || false,
                        )
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect::<Vec<_>>()
        })
    };

    let strict = Registry::with_sign_ins(&program, IDLE, 1);
    let opened = open(&strict, false);
    assert!(
        opened.iter().any(|open| matches!(open, Open::Timeout)),
        "an explicit budget counts the wait for a turn: {opened:?}"
    );

    let usual = Registry::with_sign_ins(&program, IDLE, 1);
    let opened = open(&usual, true);
    assert!(
        opened.iter().all(|open| matches!(open, Open::Shared(_))),
        "the usual wait does not: {opened:?}"
    );
}
