//! Before and after for one Ports scan on this computer: the `ss`/`lsof`
//! script the section used to start every scan, against [`read`]'s
//! in-process listing, both with the same sockets open.
//!
//! `cargo test --release -p sheprd-gpui --lib local_ports::tests::bench -- --ignored --nocapture`

use crate::local_ports::scan::read;
use std::{
    net::TcpListener,
    process::Command,
    time::{Duration, Instant},
};

/// The script scans ran before, word for word, through `/bin/sh` as
/// `run_script` started it.
// i18n: data
const BEFORE: &str = r#"PATH="$PATH:/usr/sbin:/sbin"
if command -v ss >/dev/null 2>&1; then
    printf 'ss\n'
    ss -ltnp
    exit
elif command -v lsof >/dev/null 2>&1; then
    printf 'lsof\n'
    exec 3>&1
    errors=$(lsof -w -nP -iTCP -sTCP:LISTEN -Fpcn 2>&1 >&3)
    status=$?
    if [ "$status" -eq 1 ] && [ -z "$errors" ]; then
        exit 0
    fi
    if [ "$status" -ne 0 ]; then
        printf '%s\n' "$errors" >&2
    fi
    exit "$status"
else
    printf 'none\n'
fi
"#;

/// Sockets this test holds open, so each scan has listeners to find.
const HELD: usize = 32;
const ROUNDS: usize = 20;

/// Median, 95th percentile, and slowest of `samples`.
fn summary(mut samples: Vec<Duration>) -> (Duration, Duration, Duration) {
    samples.sort_unstable();
    let at = |percent: usize| samples[(samples.len() - 1) * percent / 100];
    (at(50), at(95), at(100))
}

fn time(mut scan: impl FnMut()) -> (Duration, Duration, Duration) {
    scan();
    summary(
        (0..ROUNDS)
            .map(|_| {
                let started = Instant::now();
                scan();
                started.elapsed()
            })
            .collect(),
    )
}

#[test]
#[ignore = "manual performance benchmark: run with --release -- --ignored --nocapture"]
fn bench_one_scan_before_and_after() {
    let _held: Vec<TcpListener> = (0..HELD)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let found = read().unwrap().len();

    let mut tool = String::new();
    let before = time(|| {
        let output = Command::new("/bin/sh")
            .args(["-c", BEFORE])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        let mut lines = text.lines();
        tool = lines.next().unwrap_or_default().to_owned();
        // Without either tool the script only looks one up, which is no scan
        // to compare against.
        assert!(
            matches!(tool.as_str(), "ss" | "lsof"),
            "neither ss nor lsof is installed: {tool:?}"
        );
        assert!(
            lines.count() >= HELD,
            "the old scan missed the held sockets"
        );
    });
    let after = time(|| {
        assert!(read().unwrap().len() >= HELD);
    });

    let ms = |duration: Duration| duration.as_secs_f64() * 1000.;
    println!("\n=== Ports scan, {found} listening sockets, {ROUNDS} rounds ===");
    println!("{:<24} {:>9} {:>9} {:>9}", "", "p50 ms", "p95 ms", "max ms");
    for (name, (p50, p95, max)) in [
        (format!("before ({tool} script)"), before),
        ("after (listeners)".into(), after),
    ] {
        println!(
            "{name:<24} {:>9.1} {:>9.1} {:>9.1}",
            ms(p50),
            ms(p95),
            ms(max)
        );
    }
    println!(
        "speedup at p50: {:.0}x",
        ms(before.0) / ms(after.0).max(f64::EPSILON)
    );
}
