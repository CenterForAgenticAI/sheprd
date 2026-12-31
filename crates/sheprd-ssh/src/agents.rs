//! Optional coding-agent installation script generator for Linux and macOS hosts.
//!
//! Every selected agent checks whether its executable is already on `PATH` before
//! installing, so existing installations are never downgraded or overwritten.
//! Direct downloads verify compile-time pinned SHA-256 checksums, and any missing
//! requested agent at the end of the step fails explicitly instead of succeeding silently.

use crate::scripts::{CodingAgent, RemoteArch, RemoteOs};
use moonkit_agents::{Adapter, Agent, Arch, Binary, Catalog, Libc, Npm, Recipe, Target};

/// Generates an idempotent POSIX shell script that installs only missing selected agents
/// on both Linux and macOS, verifying SHA-256 checksums and failing if a selected agent
/// cannot be installed.
#[must_use]
pub fn install_agents_script(os: RemoteOs, arch: RemoteArch, agents: &[CodingAgent]) -> String {
    if agents.is_empty() {
        return "echo 'No coding agents selected'\n".to_owned();
    }
    render(os, arch, agents)
        .unwrap_or_else(|| "echo 'Missing pinned agent metadata' >&2; exit 7\n".into())
}

fn render(os: RemoteOs, arch: RemoteArch, agents: &[CodingAgent]) -> Option<String> {
    let cpu = match arch {
        RemoteArch::X86_64 => Arch::X64,
        RemoteArch::Aarch64 => Arch::Arm64,
    };
    let target = match os {
        RemoteOs::Linux => Target::Linux(cpu, Libc::Glibc),
        RemoteOs::Macos => Target::Darwin(cpu),
    };
    let mut script = String::from(
        "set -eu\n\
         export PATH=\"$HOME/.local/bin:$HOME/.opencode/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:$PATH\"\n\
         mkdir -p \"$HOME/.local/bin\"\n\
         if command -v sha256sum >/dev/null 2>&1; then check_file() { sha256sum \"$1\" | cut -d' ' -f1; }\n\
         elif command -v shasum >/dev/null 2>&1; then check_file() { shasum -a 256 \"$1\" | cut -d' ' -f1; }\n\
         else echo 'sha256sum or shasum is required' >&2; exit 6; fi\n\
         npm_pkgs=\"\"\n",
    );

    let mut needs_npm_check = false;
    let mut required_bins: Vec<&'static str> = Vec::new();

    // Check each npm-backed binary individually so existing versions are never replaced.
    for agent in agents {
        let identity = match agent {
            CodingAgent::Claude => Agent::Claude,
            CodingAgent::Codex => Agent::Codex,
            CodingAgent::Copilot => Agent::Copilot,
            CodingAgent::Gemini => Agent::Gemini,
            CodingAgent::Pi => Agent::Pi,
            CodingAgent::Opencode => Agent::Opencode,
            CodingAgent::Kimi => Agent::Kimi,
        };
        required_bins.push(identity.program());
        let entry = Catalog::Sheprd.entry(identity)?;
        // SSH installs Codex through npm and checks adapters separately.
        let mut add = |program: &str, package: moonkit_agents::Package| {
            needs_npm_check = true;
            script.push_str(&format!(
                "if ! command -v {program} >/dev/null 2>&1; then npm_pkgs=\"$npm_pkgs {}@{}\"; fi\n",
                package.name, package.version
            ));
        };
        match agent {
            CodingAgent::Claude => {
                let Recipe::Native {
                    adapter: Some(Adapter::BestEffort(package)),
                    ..
                } = entry.unix_recipe()?
                else {
                    return None;
                };
                add(entry.candidates().next()?.program, package);
            }
            CodingAgent::Codex | CodingAgent::Copilot | CodingAgent::Gemini | CodingAgent::Pi => {
                let Recipe::Npm { packages, .. } = entry.windows_recipe()? else {
                    return None;
                };
                let (cli, adapters) = packages.split_first()?;
                add(identity.program(), *cli);
                for adapter in adapters {
                    add(entry.candidates().next()?.program, *adapter);
                }
            }
            CodingAgent::Opencode | CodingAgent::Kimi => {}
        }
    }

    if needs_npm_check {
        let (node_url, node_sha) = match os {
            RemoteOs::Linux => {
                let file = Binary::Node.download(target)?;
                (file.url, file.sha256)
            }
            // SSH also bootstraps Node on Macs, outside Moonkit's Linux recipe.
            RemoteOs::Macos => {
                let sha = match arch {
                    RemoteArch::X86_64 => {
                        "c53383238206b9ae4db23c5d8a63645e2e753bec8ab51a49cc81939aa64e9422"
                    }
                    RemoteArch::Aarch64 => {
                        "e7131995759b61a0170b646010d2ad35a5d37b4cb0d471f3e8317eac6f742f3d"
                    }
                };
                (
                    format!(
                        "https://nodejs.org/dist/v22.23.5/node-v22.23.5-darwin-{}.tar.gz",
                        arch.node_arch()
                    ),
                    sha,
                )
            }
        };
        let args = Npm::INSTALL_ARGS.join(" ");
        script.push_str(&format!(
            "if [ -n \"$npm_pkgs\" ]; then\n\
               if ! command -v npm >/dev/null 2>&1; then\n\
                 echo 'Installing Node.js 22 for coding agents...'\n\
                 tmp=$(mktemp)\n\
                 curl -fsSL '{node_url}' -o \"$tmp\"\n\
                 if [ \"$(check_file \"$tmp\")\" != '{node_sha}' ]; then\n\
                   rm -f \"$tmp\"; echo 'Checksum mismatch for Node.js archive' >&2; exit 7\n\
                 fi\n\
                 tar -xzf \"$tmp\" -C \"$HOME/.local\" --strip-components=1\n\
                 rm -f \"$tmp\"\n\
               fi\n\
               echo \"Installing missing agent packages:$npm_pkgs\"\n\
               # shellcheck disable=SC2086\n\
               npm {args} --prefix \"$HOME/.local\" $npm_pkgs\n\
             fi\n"
        ));
    }

    for agent in agents {
        match agent {
            CodingAgent::Claude => {
                let file = Binary::Claude.download(target)?;
                let (url, sha) = (file.url, file.sha256);
                script.push_str(&format!(
                    "if ! command -v claude >/dev/null 2>&1; then\n\
                       echo 'Installing Claude Code...'\n\
                       tmp=$(mktemp)\n\
                       curl -fsSL '{url}' -o \"$tmp\"\n\
                       if [ \"$(check_file \"$tmp\")\" != '{sha}' ]; then\n\
                         rm -f \"$tmp\"; echo 'Checksum mismatch for Claude Code' >&2; exit 7\n\
                       fi\n\
                       chmod 755 \"$tmp\" && mv -f \"$tmp\" \"$HOME/.local/bin/claude\"\n\
                     fi\n"
                ));
            }
            CodingAgent::Opencode => match os {
                RemoteOs::Linux => {
                    let file = Binary::Opencode.download(target)?;
                    let (url, sha) = (file.url, file.sha256);
                    script.push_str(&format!(
                        "if ! command -v opencode >/dev/null 2>&1; then\n\
                           echo 'Installing OpenCode...'\n\
                           tmp=$(mktemp)\n\
                           curl -fsSL '{url}' -o \"$tmp\"\n\
                           if [ \"$(check_file \"$tmp\")\" != '{sha}' ]; then\n\
                             rm -f \"$tmp\"; echo 'Checksum mismatch for OpenCode' >&2; exit 7\n\
                           fi\n\
                           tar -xzf \"$tmp\" -C \"$HOME/.local/bin\" opencode\n\
                           chmod 755 \"$HOME/.local/bin/opencode\"\n\
                           rm -f \"$tmp\"\n\
                         fi\n"
                    ));
                }
                RemoteOs::Macos => {
                    let file = Binary::Opencode.download(target)?;
                    let (url, sha) = (file.url, file.sha256);
                    script.push_str(&format!(
                        "if ! command -v opencode >/dev/null 2>&1; then\n\
                           echo 'Installing OpenCode for macOS...'\n\
                           tmp=$(mktemp)\n\
                           curl -fsSL '{url}' -o \"$tmp\"\n\
                           if [ \"$(check_file \"$tmp\")\" != '{sha}' ]; then\n\
                             rm -f \"$tmp\"; echo 'Checksum mismatch for OpenCode' >&2; exit 7\n\
                           fi\n\
                           unzip -oq \"$tmp\" opencode -d \"$HOME/.local/bin\"\n\
                           chmod 755 \"$HOME/.local/bin/opencode\"\n\
                           rm -f \"$tmp\"\n\
                         fi\n"
                    ));
                }
            },
            CodingAgent::Kimi => {
                let Recipe::UvTool { python, package } =
                    Catalog::Sheprd.entry(Agent::Kimi)?.unix_recipe()?
                else {
                    return None;
                };
                let spec = format!("{}=={}", package.name, package.version);
                let file = Binary::Uv.download(target)?;
                let (url, sha) = (file.url, file.sha256);
                script.push_str(&format!(
                    "if ! command -v kimi >/dev/null 2>&1; then\n\
                       if ! command -v uv >/dev/null 2>&1; then\n\
                         echo 'Installing uv for Kimi...'\n\
                         tmp=$(mktemp)\n\
                         curl -fsSL '{url}' -o \"$tmp\"\n\
                         if [ \"$(check_file \"$tmp\")\" != '{sha}' ]; then\n\
                           rm -f \"$tmp\"; echo 'Checksum mismatch for uv' >&2; exit 7\n\
                         fi\n\
                         tar -xzf \"$tmp\" -C \"$HOME/.local/bin\" --strip-components=1\n\
                         rm -f \"$tmp\"\n\
                       fi\n\
                       echo 'Installing Kimi...'\n\
                       uv tool install --python {python} '{spec}'\n\
                     fi\n"
                ));
            }
            CodingAgent::Codex | CodingAgent::Copilot | CodingAgent::Gemini | CodingAgent::Pi => {}
        }
    }

    // Fail explicitly if any selected agent is still missing after installation.
    script.push_str("missing=\"\"\n");
    for bin in required_bins {
        script.push_str(&format!(
            "command -v {bin} >/dev/null 2>&1 || missing=\"$missing {bin}\"\n"
        ));
    }
    script.push_str(
        "if [ -n \"$missing\" ]; then\n\
           echo \"Failed to install requested coding agents:$missing\" >&2\n\
           exit 8\n\
         fi\n\
         echo 'Coding agents step complete'\n",
    );
    Some(script)
}
