//! Masks what looks like a password or key before a command is kept.
//!
//! A backstop, not a promise: it knows common flags, variables, and key
//! formats. Agents are also told to leave secrets out.

use regex::Regex;
use std::sync::LazyLock;

const MASK: &str = "[hidden]";

/// Each pattern, and what replaces a match. `$1` is the part worth keeping.
static PATTERNS: LazyLock<Vec<(Regex, String)>> = LazyLock::new(|| {
    // A quoted value, or one up to the next space.
    const VALUE: &str = r#"(?:"[^"]*"|'[^']*'|[^\s"';&|]+)"#;
    const SECRET: &str = r"(?:pass(?:word|wd|phrase)?|secret|token|api[-_]?key|access[-_]?key|private[-_]?key|credentials?)";
    [
        // Whole key blocks.
        (
            r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)".to_owned(),
            MASK.to_owned(),
        ),
        // `Authorization: Bearer x` and `Basic x`.
        (
            r#"(?i)\b((?:bearer|basic)\s+)[a-z0-9._~+/=-]{8,}"#.to_owned(),
            format!("${{1}}{MASK}"),
        ),
        // `https://user:password@host`.
        (
            r#"(\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s/:@"']*:)[^\s/@"']+@"#.to_owned(),
            format!("${{1}}{MASK}@"),
        ),
        // `--db-password x`, `--token=x`.
        (
            format!(r"(?i)(--?[a-z0-9_-]*{SECRET}(?:\s+|=)){VALUE}"),
            format!("${{1}}{MASK}"),
        ),
        // `PGPASSWORD=x`, `"api_key": "x"`, `X-Api-Key: x`, `password=x`.
        (
            format!(r#"(?i)(\b[a-z0-9_-]*{SECRET}["']?\s*[=:]\s*){VALUE}"#),
            format!("${{1}}{MASK}"),
        ),
        // Keys known by how they start.
        (
            r"\b(?:gh[oprsu]_|github_pat_|glpat-|xox[abprs]-|sk-|shlg_|shvm_|AKIA|ASIA|AIza|npm_|hf_)[A-Za-z0-9_-]{12,}".to_owned(),
            MASK.to_owned(),
        ),
    ]
    .into_iter()
    .filter_map(|(pattern, with)| match Regex::new(&pattern) {
        Ok(regex) => Some((regex, with)),
        Err(error) => {
            tracing::error!(%error, "A pattern that hides secrets is broken");
            None
        }
    })
    .collect()
});

pub(super) fn secrets(text: &str) -> String {
    let mut text = text.to_owned();
    for (pattern, with) in PATTERNS.iter() {
        text = pattern.replace_all(&text, with.as_str()).into_owned();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(PATTERNS.len(), 6);
    }

    #[test]
    fn secrets_are_hidden_and_the_command_stays_readable() {
        for (before, after) in [
            (
                "PGPASSWORD=hunter2 psql -c 'DROP TABLE a'",
                "PGPASSWORD=[hidden] psql -c 'DROP TABLE a'",
            ),
            (
                "mysql --password=\"a b\" --host db",
                "mysql --password=[hidden] --host db",
            ),
            (
                "vault login --token abc && ls",
                "vault login --token [hidden] && ls",
            ),
            (
                "curl -H 'Authorization: Bearer abcdefgh12345' https://x",
                "curl -H 'Authorization: Bearer [hidden]' https://x",
            ),
            (
                "git clone https://me:hunter2@example.com/r.git",
                "git clone https://me:[hidden]@example.com/r.git",
            ),
            (
                "gh auth login ghp_abcdefghijklmnop1234",
                "gh auth login [hidden]",
            ),
            (
                "curl -d '{\"api_key\": \"abc\"}' x",
                "curl -d '{\"api_key\": [hidden]}' x",
            ),
        ] {
            assert_eq!(secrets(before), after);
        }
    }

    #[test]
    fn ordinary_commands_are_untouched() {
        for command in [
            "rm -rf ~/code/forecast/target",
            "find /var/lib/postgresql/archive -mtime +30 -delete",
            "psql relay -c 'DROP TABLE sessions_old'",
            "docker system prune -af --volumes",
            "rm /etc/keys/token.txt",
            "git push git@github.com:me/r.git",
            "passwd penso",
            "dd if=/dev/zero of=/dev/sdb bs=1M",
        ] {
            assert_eq!(secrets(command), command);
        }
    }
}
