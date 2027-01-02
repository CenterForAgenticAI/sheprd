# Native Sidebar Performance

## Recipes

Run from the repository root on a logged-in desktop (macOS, Windows, or Linux
under X11/XWayland; on Wayland sessions pass `WAYLAND_DISPLAY=""`). These
fixtures do not connect to, start, stop, or send input to a Herdr daemon.

```sh
cargo build --release -p sheprd-gpui --features integration-test
target/release/sheprd --performance-test

# Reference algorithm: per-cell shaping and per-cell backgrounds, same harness.
HERDR_PERF_UNCACHED=1 target/release/sheprd --performance-test

# Debug timings, representative of an unoptimized development build.
cargo build -p sheprd-gpui --features integration-test
target/debug/sheprd --performance-test
HERDR_PERF_UNCACHED=1 HERDR_PERF_P95_MS=5000 target/debug/sheprd --performance-test

# Explicit native regression test with subprocess timeout and exit-status checks.
cargo test -p sheprd-gpui --features integration-test --test performance_gui -- --ignored --nocapture

# Pure/cache correctness tests and the existing native label-width check.
cargo test -p sheprd-gpui --bin sheprd --features integration-test
target/release/sheprd --sidebar-test
cargo clippy -p sheprd-gpui --all-targets --features integration-test -- -D warnings
```

`--performance-test` requires `integration-test` and a desktop on macOS,
Windows, or Linux X11/XWayland (pure Wayland exits with an error directing the
caller to force XWayland with `WAYLAND_DISPLAY=""`). It is mutually
exclusive with the other fixture modes and all connection options. No benchmark
library or external desktop automation service is needed. The native test is
ignored by default; do not enable it on headless CI.

`HERDR_PERF_P95_MS` sets the maximum warm hover/scroll p95 in milliseconds. Defaults
are intentionally loose: 250 ms in release and 1000 ms in debug. Set a calibrated
budget on a dedicated runner, e.g. `HERDR_PERF_P95_MS=30` for this machine's release
build. `HERDR_PERF_P95_MS=inf` disables only the wall-clock gate, not the deterministic
checks. `HERDR_PERF_UNCACHED` is enabled by presence, including a value of `0`; leave
it unset for regression checks. It deliberately bypasses optimized count budgets
and native cache comparisons to permit measuring the old algorithm.

Failures exit nonzero directly. GPUI/AppKit's normal `cx.quit()` can terminate with
status zero before `main` returns, so this daemon-free driver does not rely on it
for reporting success or failure. Closing the fixture early is also a failure.

## Measurement Contract

The fixture contains 160 x 50 cells, 40 workspaces and 40 agents. Transcript rows
include shell commands, Rust, diffs, test output and review text, repeated across
the grid to keep it dense. Styles cover RGB/indexed/default colors, bold, italic,
dim, reverse, hidden, underline and strikethrough. Wide CJK cells have skip cells;
combining graphemes and a visible beam cursor are included.

The adapter creates AppKit mouse-move and pixel-scroll events and invokes the
fixture's `GPUIView` native handlers on the main thread. This traverses GPUI's real
event dispatch and hit testing, not direct sidebar callbacks. It neither posts
global input nor requires Accessibility permission. Mouse coordinates and actual
scroll offsets of **both** lists are asserted. This small macOS adapter is needed
because GPUI 0.2.2's public `Window::dispatch_event` returned an inaccessible private
type; 0.3.6 returns a public `DispatchEventResult`, so the adapter could now be
revisited. Its unsafe Objective-C bridge is restricted to the opt-in test feature.

Each timed sample includes event construction/delivery plus forced full native
`Window::draw` scene construction and arena clearing. Samples run across event-loop
turns, with an untimed 20 ms delay between them. Text goes through the native text
system, `ShapedLine::paint`, glyph rasterization/atlas lookup, and native scene
construction, not `NoopTextSystem`. Terminal paint errors fail the run.

- `first-content`: one initial dense-content draw, including fixture construction
  and the resize request. This is not application-launch latency.
- `cache-cold`: ten draws with the application terminal cache cleared before each
  sample. GPUI/CoreText and the glyph atlas may already be warm.
- Frames 11-20 are warmup, excluded from percentiles.
- `warm-hover`: 60 samples traversing workspace rows with an unchanged terminal.
- `warm-scroll`: 60 samples scrolling workspace and agent lists, with mouse motion.
- Native cached/fresh layout comparisons and changed-cell/popup checks run outside
  timing. All 327 cached layouts are compared, including native glyph IDs,
  positions, font IDs, metrics and decoration colors.

The recorded time does **not** include the separate `Window::present` scene
submission, GPU completion, vsync or display presentation. It is a CPU
event-to-scene-construction cost, not OS pointer-to-photon latency.
Full refresh is deliberate: it measures the reported expensive whole-scene redraw
even if a future idle-frame scheduler would skip some draws.

Use the standalone `cargo build` recipes for comparable performance numbers.
`cargo test` unifies GPUI's dev-dependency `test-support` feature into the native
executable. Its text backend is still native, but GPUI adds synchronous redraws
after event dispatch. The harness reports `paints` and validates per-paint budgets
so these additional draws cannot hide work. Their time is included, making the
Cargo test slower than the standalone binary. Rebuild after `cargo test` before
benchmarking `target/debug/sheprd` again.

## Results

Measured on Apple M4 Max, macOS 27.0 (26A428), GPUI 0.2.2, Menlo 14 px, on
2026-09-19. The requested 1640 x 1100 window settled at 1640 x 1007 logical pixels
on this display; the first-content draw was 1200 x 781. The full grid is submitted,
but the terminal content mask clips its bottom rows on this display. Timings below
are standalone native builds, one terminal paint per timed event.

A baseline was run **before** modifying the painter: release warm-hover p50/p95/max
49.195/50.196/50.415 ms and warm-scroll 51.179/55.215/55.970 ms. It made 6,981 terminal
shape calls and 8,000 background quads every draw. The final harness adds cold-cache
sampling, correct indexed-color encoding, a cursor, both-list scrolling and more
complete counters. The same-binary reference/optimized comparison below uses that
final workload; the reference preserves the original cell algorithm, though the
single font-width measurement is now cached in both modes.

| Release Phase | Reference p50 / p95 / max (ms) | Optimized p50 / p95 / max (ms) |
| --- | --- | --- |
| First content, n=1 | 33.789 / 33.789 / 33.789 | 23.459 / 23.459 / 23.459 |
| Cache cold, n=10 | 48.966 / 51.711 / 51.711 | 11.804 / 12.988 / 12.988 |
| Warm hover, n=60 | 48.995 / 50.755 / 53.521 | 11.548 / 12.065 / 12.374 |
| Warm scroll, n=60 | 52.514 / 55.985 / 59.184 | 12.579 / 14.432 / 16.687 |

| Debug Phase | Reference p50 / p95 / max (ms) | Optimized p50 / p95 / max (ms) |
| --- | --- | --- |
| First content, n=1 | 191.716 / 191.716 / 191.716 | 96.544 / 96.544 / 96.544 |
| Cache cold, n=10 | 461.866 / 467.543 / 467.543 | 147.089 / 149.076 / 149.076 |
| Warm hover, n=60 | 464.894 / 469.803 / 473.115 | 146.685 / 147.877 / 148.432 |
| Warm scroll, n=60 | 474.810 / 509.026 / 515.519 | 154.524 / 172.107 / 175.671 |

Release p95 improved approximately 76% for hover and 74% for scrolling. Debug is
substantially better but still slow; this change does not make an unoptimized
whole-window paint a 60 Hz workload. Another optimized release run measured hover
p95 12.176 ms and scroll p95 14.259 ms; another had scroll max 20.529 ms. Treat
elapsed times as machine/load-specific, not universal guarantees. The final run
also passed an explicitly tightened `HERDR_PERF_P95_MS=30` gate.

| Terminal Work Per Warm Paint | Reference | Optimized |
| --- | ---: | ---: |
| Cell `shape_line` calls | 6,981 | 0 |
| Font-width `shape_line` calls | 0 | 0 |
| Background quads (`quads`) | 8,000 | 50 |
| Underline/strike/cursor quads (`decorations`) | 1,677 | 1,677 |
| Total terminal quads | 9,677 | 1,727 |
| Glyphs passed through text painting | 6,981 | 6,981 |
| Paint errors | 0 | 0 |

Optimized cold shaping is 327 unique symbol/style combinations, below a 400-call
budget. Every warm sample must have zero cell **and** metric shaping. Per-paint
quad, decoration and glyph counts are exact, independent of timing budgets.

## Implementation And Limits

`terminal_painter::TerminalPainter` is owned per window and retained by its canvas.
`cell_width` caches the Menlo metric; `paint_frame` caches shaped symbols keyed by
resolved foreground and bold/italic flags, with the full base `Font` as cache
configuration. Font size and cell height remain compile-time constants. A changed
base font clears both caches. Backgrounds are coalesced by resolved color within
each row, not across rows, and recomputed from current cells on every paint.

No terminal strings are concatenated: wide glyphs, combining marks and all other
symbols are painted at the original `column * cell_width`, `row * CELL_HEIGHT`
positions. Backgrounds still precede all glyphs; cell decorations and cursors keep
their old ordering/geometry. Popup centering and input handling are unchanged.
The sidebar's fixed label-width workaround is unchanged; its native four-size
regression check passed after this change.

The cache holds at most 4,096 symbol/style entries. Once full, additional entries
are shaped without insertion; existing entries remain valid until a font change
or window destruction. Highly diverse long-lived transcripts can therefore miss
the zero-reshaping property beyond that working set. There is no row cache or
entity-level scene caching, no daemon/protocol changes, and no new handling of
terminal graphics/hyperlinks. Native checks exercise changed foregrounds, centered
popup drawing, beam and underline cursors, and fresh/cached glyph equality; they
are not a screenshot pixel-diff test or exhaustive Unicode/font-fallback suite.

## Scrollback Cadence

Scroll judder is not paint cost: a release `--performance-test` warm scroll paints
at p50/p95 5.62/7.85 ms. It is the daemon's cadence. Herdr renders at most once per
16 ms (`MIN_RENDER_INTERVAL`), so 1-line wheel events at 120 Hz against Herdr 0.9.3
arrive as 116 surfaces for 240 inputs, gaps p50/p95 17.44/18.50 ms, mostly 2-row
(1: 6, 2: 94, 3: 15) jumps out of phase with the display.

`smooth_scroll` draws a pane where the OS's wheel deltas put it, rather than
timing the daemon's jumps. Each delta slides in over 48 ms, which covers that
cadence plus transport, and the wheel asks the daemon for each row as the motion
enters it, so the rows to draw are normally on screen already. They are filled
from the presented surface and up to four earlier ones. The OS's own momentum
easing therefore reaches the screen unchanged, and the drawing trails it by about
24 ms. When the gesture stops part-way into a row, the pane rests there, and hit
testing follows the drawn offset. Rows that no surface has shown yet are never
drawn; the drawing waits for them. Scrollbar drags, keyboard scrolling, and
scrolling by other clients land on the daemon's row.

Cost: only the moving pane's region repaints, every display frame while the
gesture lasts and for 48 ms after it. Other panes replay their cached scene, and
a resting pane keeps its cached paint. The extra main-thread time is mostly Metal
drawing and presenting those frames, not terminal painting.

## Switching among 120 terminals

These opt-in Unix tests start real backends in private sandboxes. Pick absolute
paths to the three executables, use a machine with room for 120 PTYs and their
workers, and run one test at a time. Keep the binary versions, build profile,
machine load and scrollback setting fixed for comparisons.

```sh
HERDR_CORE_TEST_BINARY=/path/to/herdr-core cargo test --locked --release -p sheprd-core-client --lib bench_terminal_switch -- --ignored --nocapture
HERDR_TEST_BINARY=/path/to/sheprd-acp cargo test --locked --release -p sheprd-daemon --lib bench_terminal_switch -- --ignored --nocapture
HERDR_TEST_BINARY=/path/to/tmux cargo test --locked --release -p sheprd-tmux --features integration-test --lib bench_terminal_switch -- --ignored --nocapture
```

The [shared workload](../test-support/terminal_switch.rs) seeds each PTY with
6,000 colored rows and a unique marker before timing. Each client requests
10,000 lines of scrollback. Backend history limits still apply. The test checks
the visible marker on the requested grid. A resize requires a new full frame
at the target size before row updates count. History depth can differ by backend.
The test reports median, p95, p99 and maximum elapsed milliseconds.

- Attach at 80×24, resize to 140×42 and report both phases and their sum.
- Keep all 120 views attached. Visit each once in a fixed permutation and time
  focus and input through the program's reply. A PTY echo cannot pass this check.
- Drop the views, keep the shells and time individual reattachments at 140×42.
- Reattach all 120 at once, then repeat in groups of four. Measure from the
  start of each trial, including queueing. Compare the maximum for the same
  first four IDs as well as the time to finish all 120. The desktop admits
  another pane as a slot opens and prioritizes drawn panes on every poll.
  Background retries go behind panes still waiting on the same host.
  Fixed groups approximate that policy without requiring a display.

The desktop worker holds commands in its bounded queue during replay. A
native holder must send scrollback EOF and tmux must complete its cursor
reply within 15 seconds of attachment. Herdr 2 lacks an explicit replay
boundary, so it waits for the first output or 150 ms for a silent shell.
Dropping a link cancels queued commands. A reconnected view keeps its
previous frame until it receives a replacement.

The [native daemon](../sheprd-daemon/README.md) persists inventory in SQLite.
Each independent PTY holder keeps two rotating 4 MiB logs. A local view connects
to the holder directly. A remote one uses the multiplexed connection. A fresh
attachment requests up to 512 KiB, sanitizes the replay and rebuilds the emulator
in the client. A warm tab keeps its emulator. A byte offset alone cannot restore
a terminal's screen, modes or parser state. Any incremental restore design must
also handle rotation, resize, alternate screens and output during attachment.

For end-to-end validation, repeat on a desktop with 12 workspaces of 10 panes,
first locally and then with 40 panes per host on three hosts. Include continuous
output and a reconnect while switching. Record selection to first presented
correct frame, input to displayed reply, peak memory and total restore time.
Check for blank frames, lost output, and scroll position changes. Target visible
feedback within 50 ms and flag delays over 200 ms. The backend tests exclude
desktop scheduling, painting and network latency.
