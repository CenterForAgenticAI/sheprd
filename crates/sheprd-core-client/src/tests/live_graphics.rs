//! A program's kitty graphics support check through a real herdr-core,
//! which hands it to the driving view and waits for its answer before
//! its own reply to the device attributes request that follows. Opt in as
//! `live` does.

use super::live::Sandbox;
use sheprd_backend::{Backend, Role, Size, Spawn, SurfaceUpdate, Terminal as _};
use std::time::{Duration, Instant};

/// What the program read back after asking, with escapes shown as `E` so
/// it prints as plain text on its own screen.
const ASK: &str = "stty raw -echo min 0 time 10; \
    printf '\\033_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\\033\\\\\\033[c'; \
    reply=$(dd bs=1 count=64 2>/dev/null); stty sane; \
    printf '%s' \"$reply\" | tr '\\033' E; printf ' END'; exec sleep 600";

#[test]
#[ignore = "needs HERDR_CORE_TEST_BINARY"]
fn the_driving_view_answers_an_image_support_check() {
    let binary = std::env::var_os("HERDR_CORE_TEST_BINARY").expect("HERDR_CORE_TEST_BINARY");
    let sandbox = Sandbox::start(binary);
    let backend = crate::CoreBackend::new(sandbox.connect(), 1000);
    let info = backend
        .spawn(&Spawn {
            argv: vec!["sh".into(), "-c".into(), format!("sleep 1; {ASK}")],
            ..Spawn::default()
        })
        .unwrap();
    let mut terminal = backend
        .attach(&info.id, Size::new(80, 4).unwrap(), Role::Active)
        .unwrap();
    terminal.cell_pixels(10, 20).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut screen: Vec<String> = Vec::new();
    let mut text = String::new();
    while !text.contains("END") {
        assert!(Instant::now() < deadline, "never answered: {text:?}");
        for update in terminal.next(Duration::from_millis(100)).unwrap() {
            match update {
                SurfaceUpdate::Frame(frame) => {
                    screen = frame.cells.iter().map(|cell| cell.symbol.clone()).collect();
                }
                SurfaceUpdate::Rows { rows, .. } => {
                    for row in rows {
                        let start = usize::from(row.y) * 80 + usize::from(row.x);
                        for (offset, cell) in row.cells.into_iter().enumerate() {
                            if let Some(shown) = screen.get_mut(start + offset) {
                                *shown = cell.symbol;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        text = screen.concat();
    }
    let answer = text.find("E_Gi=31;OK").expect(&text);
    let attributes = text.find("E[?").expect(&text);
    assert!(
        answer < attributes,
        "answered before the attributes: {text}"
    );
    backend.kill(&info.id).unwrap();
}
