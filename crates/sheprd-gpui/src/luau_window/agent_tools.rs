//! The MCP servers Moonframe gives the agents it starts, such as the
//! sparkles': it names this executable for them, as `sheprd mcp app …`.
//! `sheprd mcp` has servers of its own, so only Moonframe's are handed over.

use {
    super::NAME,
    moonframe::Moonframe,
    std::{ffi::OsString, process::ExitCode},
};

/// The servers Moonframe offers with the features this app builds it with:
/// `app`, the running app's own tools, and `plugin`, those of its mods. Its
/// `mcp::offer` lists them.
const SERVERS: [&str; 2] = ["app", "plugin"];

/// Serves one of Moonframe's own over standard input and output when `args`
/// ask for it, before anything of the app starts or prints.
pub(crate) fn run_helper(args: &[OsString]) -> Option<ExitCode> {
    // Moonframe reads the command line itself, and answers it before it
    // takes a name, a lock or a window.
    asked(args).then(|| Moonframe::new(NAME).run())
}

fn asked(args: &[OsString]) -> bool {
    matches!(args, [mcp, server, ..] if mcp == "mcp" && SERVERS.iter().any(|name| server == name))
}

#[cfg(test)]
mod tests {
    use super::asked;

    #[test]
    fn only_moonframes_servers_are_handed_over() {
        let asked = |list: &[&str]| asked(&list.iter().map(Into::into).collect::<Vec<_>>());
        assert!(asked(&["mcp", "app", "--socket", "/tmp/a.sock"]));
        assert!(asked(&["mcp", "plugin", "--mod", "notes"]));
        for sheprds in [
            &[][..],
            &["mcp"],
            &["mcp", "servers"],
            &["mcp", "config", "--client", "codex"],
            &["app"],
        ] {
            assert!(!asked(sheprds), "{sheprds:?}");
        }
    }
}
