//! Opt-in local backend timings. See sheprd-gpui/PERFORMANCE.md.
use sheprd_backend::{
    Backend, ClientPaneInputEvent, Role, Size, Spawn, SurfaceUpdate, Terminal, TerminalId,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const COUNT: usize = 120;
const TIMEOUT: Duration = Duration::from_secs(10);

struct Sessions<'a, B: Backend> {
    backend: &'a B,
    ids: Vec<TerminalId>,
}

impl<B: Backend> Sessions<'_, B> {
    fn cleanup(&mut self) {
        self.ids.retain(|id| match self.backend.kill(id) {
            Ok(()) => false,
            Err(error) => {
                eprintln!("benchmark cleanup failed for {id}: {error}");
                true
            }
        });
    }
}

impl<B: Backend> Drop for Sessions<'_, B> {
    fn drop(&mut self) {
        self.cleanup();
    }
}

fn report(phase: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    let ms = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.;
    eprintln!(
        "{phase} n={} p50={:.2} p95={:.2} p99={:.2} max={:.2} ms",
        samples.len(),
        ms(50),
        ms(95),
        ms(99),
        ms(100)
    );
}

// A blank first frame, a prompt, or the PTY echo of the input is not a result.
enum Goal {
    // An old frame or a patch from before the resize cannot satisfy this.
    NewGrid(Size),
    // A warm view has already delivered a frame at this size.
    Reply(Size),
}

fn wait_for(term: &mut impl Terminal, marker: &str, goal: Goal, start: Instant) -> Duration {
    let (size, mut correct_grid) = match goal {
        Goal::NewGrid(size) => (size, false),
        Goal::Reply(size) => (size, true),
    };
    let mut text = String::new();
    let mut wait = Duration::ZERO;
    while start.elapsed() < TIMEOUT {
        let updates = term.next(wait).unwrap();
        wait = Duration::from_millis(50);
        for update in updates {
            text.clear();
            match update {
                SurfaceUpdate::Frame(frame) => {
                    correct_grid = (frame.width, frame.height) == (size.cols(), size.rows());
                    if !correct_grid {
                        continue;
                    }
                    for cell in frame.cells {
                        text.push_str(&cell.symbol);
                    }
                }
                SurfaceUpdate::Rows { rows, .. } if correct_grid => {
                    for row in rows {
                        for cell in row.cells {
                            text.push_str(&cell.symbol);
                        }
                    }
                }
                SurfaceUpdate::Ended(_) => panic!("terminal exited before {marker}"),
                _ => continue,
            }
            if text.contains(marker) {
                return start.elapsed();
            }
        }
    }
    panic!("timed out waiting for {marker} at {size:?}");
}

pub fn run(backend: impl Backend, dir: &Path) {
    let mut sessions = Sessions {
        backend: &backend,
        ids: Vec::new(),
    };
    for i in 0..COUNT {
        let script = format!(
            r#"set -e
n=0
while [ ! -f start-{i} ]; do
    n=$((n+1))
    [ "$n" -lt 250 ] || exit 1
    sleep 0.02
done
awk 'BEGIN {{for (i=0;i<6000;i++) printf "\033[32m%06d\033[0m build: compiling module with a long filename and dependencies\n",i}}'
printf 'ready-{i:03}\n'
: > done-{i}
while read -r line; do printf 'reply-{i:03}-%s\n' "$line"; done"#
        );
        let pane = backend
            .spawn(&Spawn {
                argv: vec!["/bin/sh".into(), "-c".into(), script],
                cwd: Some(dir.into()),
                ..Spawn::default()
            })
            .unwrap();
        sessions.ids.push(pane.id);
        // Start the output flood only after the daemon owns the PTY.
        std::fs::write(dir.join(format!("start-{i}")), []).unwrap();
    }
    let setup = Instant::now();
    for i in 0..COUNT {
        let done = dir.join(format!("done-{i}"));
        while !done.is_file() {
            assert!(setup.elapsed() < TIMEOUT, "terminal {i} failed to seed");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let small = Size::new(80, 24).unwrap();
    let actual = Size::new(140, 42).unwrap();
    let mut views = Vec::new();
    let mut cold = Vec::new();
    let mut total = Vec::new();
    let mut resize = Vec::new();
    for (i, id) in sessions.ids.iter().enumerate() {
        let marker = format!("ready-{i:03}");
        let start = Instant::now();
        let mut term = backend.attach(id, small, Role::Active).unwrap();
        cold.push(wait_for(&mut term, &marker, Goal::NewGrid(small), start));
        let attach = start;
        let start = Instant::now();
        term.resize(actual).unwrap();
        resize.push(wait_for(&mut term, &marker, Goal::NewGrid(actual), start));
        total.push(attach.elapsed());
        views.push(term);
    }
    report("cold 80x24", cold);
    report("resize to 140x42", resize);
    report("attach + resize", total);
    let mut warm = Vec::new();
    for step in 0..COUNT {
        let i = step * 37 % COUNT;
        let marker = format!("reply-{i:03}-switch");
        let input = ClientPaneInputEvent::TextCommit("switch\r".into());
        let start = Instant::now();
        views[i].focus(true).unwrap();
        views[i].input(&input).unwrap();
        warm.push(wait_for(&mut views[i], &marker, Goal::Reply(actual), start));
        views[i].focus(false).unwrap();
    }
    report("warm focus + input to reply", warm);
    drop(views);
    let mut reattach = Vec::new();
    let mut views = Vec::new();
    for (i, id) in sessions.ids.iter().enumerate() {
        let marker = format!("reply-{i:03}-switch");
        let start = Instant::now();
        let mut term = backend.attach(id, actual, Role::Active).unwrap();
        reattach.push(wait_for(&mut term, &marker, Goal::NewGrid(actual), start));
        views.push(term);
    }
    report("reattach 140x42", reattach);
    drop(views);
    // Keep all views attached through each trial. Compare completion
    // times from a common start, including the wait for an available slot.
    for width in [COUNT, 4] {
        let mut views = Vec::new();
        let mut elapsed = Vec::new();
        let start = Instant::now();
        for offset in (0..COUNT).step_by(width) {
            std::thread::scope(|scope| {
                let jobs: Vec<_> = sessions
                    .ids
                    .iter()
                    .enumerate()
                    .skip(offset)
                    .take(width)
                    .map(|(i, id)| {
                        let backend = &backend;
                        scope.spawn(move || {
                            let marker = format!("reply-{i:03}-switch");
                            let mut term = backend.attach(id, actual, Role::Active).unwrap();
                            wait_for(&mut term, &marker, Goal::NewGrid(actual), Instant::now());
                            (term, start.elapsed())
                        })
                    })
                    .collect();
                for job in jobs {
                    let (term, time) = job.join().unwrap();
                    views.push(term);
                    elapsed.push(time);
                }
            });
        }
        report(
            &format!("restore width={width} first four IDs"),
            elapsed[..4].to_vec(),
        );
        report(&format!("restore width={width} all"), elapsed);
    }
    sessions.cleanup();
    assert!(
        sessions.ids.is_empty(),
        "{} benchmark sessions failed to close",
        sessions.ids.len()
    );
}
