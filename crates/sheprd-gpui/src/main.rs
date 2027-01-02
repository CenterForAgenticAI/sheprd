#[cfg(sheprd_linked_release)]
#[path = "../../release_stamp.rs"]
mod release_stamp;

fn main() -> std::process::ExitCode {
    sheprd_gpui::run()
}
