use super::*;
use crate::ssh::mux::shared::signin::SIGN_INS;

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
