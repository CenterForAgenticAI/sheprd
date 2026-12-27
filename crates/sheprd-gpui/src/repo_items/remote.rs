//! Bounded Git work on the saved SSH host that owns a picker target.

use super::Item;
use sheprd_client::shell_quote;
use std::time::Instant;

pub(super) fn directory(path: &str) -> crate::Result<&str> {
    if !path.starts_with('/') || path.chars().any(char::is_control) {
        return Err(sheprd_client::Error::InvalidGitDir.into());
    }
    Ok(path)
}

pub(super) fn fetch_script(path: &str, item: &Item) -> crate::Result<String> {
    // Let Git choose the host's configured key or SSH wrapper. Only supply
    // OpenSSH defaults when neither the environment nor Git config names one.
    // The remote command has no TTY; disable graphical SSH prompts as well.
    Ok(format!(
        // i18n: data
        r#"set -eu
export GIT_TERMINAL_PROMPT=0 GCM_INTERACTIVE=never SSH_ASKPASS_REQUIRE=never
directory={}
if [ "${{GIT_SSH_COMMAND+x}}" != x ] && [ "${{GIT_SSH+x}}" != x ]; then
    if git -c core.fsmonitor=false -C "$directory" config --get core.sshCommand >/dev/null; then
        :
    else
        status=$?
        [ "$status" -eq 1 ] || exit "$status"
        export GIT_SSH_COMMAND='ssh -o BatchMode=yes -o StrictHostKeyChecking=yes'
    fi
fi
exec git -c core.fsmonitor=false -C "$directory" fetch --no-tags --quiet {} {}
"#,
        shell_quote(directory(path)?),
        shell_quote(item.remote.name()),
        shell_quote(&item.fetch_refspec()),
    ))
}

#[track_caller]
pub(super) fn run(
    host: &str,
    script: &str,
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> crate::Result<()> {
    if cancelled() {
        return Err(sheprd_github::Error::from(crate::pull_request::Error::Cancelled).into());
    }
    if Instant::now() >= deadline {
        return Err(sheprd_github::Error::from(crate::pull_request::Error::Timeout).into());
    }
    let (mut command, _channel) = sheprd_client::shared_script_command_until(
        host,
        script,
        sheprd_client::SshLane::Quick,
        deadline,
        cancelled,
    )?;
    if cancelled() {
        return Err(sheprd_github::Error::from(crate::pull_request::Error::Cancelled).into());
    }
    if Instant::now() >= deadline {
        return Err(sheprd_github::Error::from(crate::pull_request::Error::Timeout).into());
    }
    let (ok, _) = crate::pull_request::run(&mut command, deadline, cancelled)?;
    if !ok {
        return Err(sheprd_vcs::Error::from(crate::git::Error::Failed {
            operation: "prepare the remote pull request or issue checkout", // i18n: data
            // Stands where Git's output would: the host's own output is not read.
            details: crate::i18n::fl!("repo-items-remote-failed"),
        })
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn run_respects_cancellation_and_deadline_before_waiting_for_shared_ssh() {
        let cancelled = run(
            "penso@r-0123456789abcdef.sheprd.invalid",
            "true",
            Instant::now() + Duration::from_secs(15),
            &|| true,
        );
        assert!(matches!(
            cancelled,
            Err(crate::Error::GitHub(sheprd_github::Error::PullRequest(
                crate::pull_request::Error::Cancelled
            )))
        ));

        let expired = run(
            "penso@r-0123456789abcdef.sheprd.invalid",
            "true",
            Instant::now() - Duration::from_secs(1),
            &|| false,
        );
        assert!(matches!(
            expired,
            Err(crate::Error::GitHub(sheprd_github::Error::PullRequest(
                crate::pull_request::Error::Timeout
            )))
        ));
    }
}
