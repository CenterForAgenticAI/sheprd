//! Credentials an agent's reply hands the owner in an interaction block
//! (`docs/rich-chat.md`), taken out before the reply reaches a guest: a
//! sign-in block's `url:` and `code:`, and a secret block's `key:` and
//! `dest:`. Every guest-facing copy of a reply, live, paged, static, or
//! drawn on a link card, is built from the projection that calls this, so
//! no guest's browser ever holds them.
//!
//! [`secrets`] is the second pass: interaction blocks only cover credentials
//! the agent deliberately surfaced, but a tool's arguments or output can carry
//! one a command happened to print (an exported `TOKEN`, an `Authorization`
//! header, a pasted key). It masks well-known credential shapes and
//! `key = value` pairs whose key names a secret, in tool output and in the
//! messages themselves, so a share never leaks a live credential.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use sheprd_chat_protocol::directive::{self, Directive, Interaction};

/// Written in place of a detected secret in a guest-facing copy.
const MASK: &str = "[redacted]";

/// `text` without the private fields of its sign-in, 2FA, and secret
/// blocks; borrowed when it has none. Inside such a block a field is
/// dropped wherever it is written, after prose, under another block's
/// opening, or in a code fence, as no reader may show it; the block ends
/// where every reader ends it, at a bare `:::` outside code.
pub(super) fn private_fields(text: &str) -> Cow<'_, str> {
    if !text.contains(":::") {
        return Cow::Borrowed(text);
    }
    let mut kept = String::with_capacity(text.len());
    let mut dropped = false;
    let mut fence: Option<Fence> = None;
    let mut private = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        match fence {
            Some(open) if open.closes(bare) => fence = None,
            Some(_) => {}
            None if private && directive::closes(bare) => private = false,
            None => {
                fence = Fence::open(bare);
                if !private
                    && fence.is_none()
                    && let Some(Directive::Interaction { kind, .. }) = directive::line(bare)
                {
                    private = matches!(
                        kind,
                        Interaction::Oauth | Interaction::Otp | Interaction::Secret
                    );
                }
            }
        }
        if private && is_private_field(bare) {
            dropped = true;
            continue;
        }
        kept.push_str(line);
    }
    if dropped {
        Cow::Owned(kept)
    } else {
        Cow::Borrowed(text)
    }
}

/// Whether `line` sets a field that names a credential or where one goes.
fn is_private_field(line: &str) -> bool {
    line.trim()
        .split_once(':')
        .is_some_and(|(key, _)| matches!(key.trim(), "url" | "code" | "key" | "dest"))
}

/// A code fence: its marker, backtick or tilde, and how long a run of it
/// opened the fence, as Markdown readers of a reply see it.
#[derive(Clone, Copy)]
pub(super) struct Fence {
    marker: char,
    length: usize,
}

impl Fence {
    /// The fence `line` opens: three or more backticks or tildes, indented
    /// by three spaces at most. A backtick run with another backtick after
    /// it is inline code, not a fence.
    pub(super) fn open(line: &str) -> Option<Self> {
        let trimmed = line.trim_start_matches(' ');
        if line.len() - trimmed.len() > 3 {
            return None;
        }
        let marker = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let length = trimmed.chars().take_while(|c| *c == marker).count();
        let info = &trimmed[length..];
        (length >= 3 && !(marker == '`' && info.contains('`'))).then_some(Self { marker, length })
    }

    /// Whether `line` closes the fence as the desktop chat reads it
    /// (`chat/rich/fence.rs`): at most three spaces, then at least as many
    /// of its marker, then only spaces or tabs. Reading a fence as closed
    /// where the owner's chat does not would end a private block early.
    pub(super) fn closes(self, line: &str) -> bool {
        let close = line.trim_end_matches([' ', '\t', '\r', '\n']);
        let run = close.trim_start_matches(' ');
        close.len() - run.len() <= 3
            && run.chars().count() >= self.length
            && run.chars().all(|c| c == self.marker)
    }
}

/// Credential shapes masked whole: provider token prefixes, JWTs, and PEM
/// private-key blocks. Each alternative is a self-contained secret, so the
/// entire match is replaced. The leading `(?s)` lets the PEM branch's `.`
/// span the body's newlines, as the PuTTY branch's does. A PEM block with no
/// `END` marker (truncated or still streaming) is masked to end of text, so a
/// cut key body cannot leak.
// A constant pattern exercised by this module's tests, so it always compiles;
// keeping it infallible means the share filter is never silently absent.
#[allow(clippy::expect_used)]
static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?s)-----BEGIN[A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----",
        r".*?(?:-----END[A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|\z)",
        r"|gh[opsur]_[A-Za-z0-9]{36,}",               // GitHub tokens
        r"|github_pat_[A-Za-z0-9_]{40,}",             // GitHub fine-grained PAT
        r"|(?:xox[baprs]|xapp)-[A-Za-z0-9-]{10,}",    // Slack
        r"|sk-[A-Za-z0-9_-]{20,}",                    // OpenAI / Anthropic
        r"|(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{10,}", // Stripe secret keys
        r"|glpat-[A-Za-z0-9_-]{20}",                  // GitLab PAT
        r"|AIza[A-Za-z0-9_-]{35}",                    // Google API key
        r"|A(?:KIA|SIA|GPA|IDA|ROA)[A-Z0-9]{16}",     // AWS access-key id
        r"|hf_[A-Za-z0-9]{30,}",                      // Hugging Face
        r"|npm_[A-Za-z0-9]{36,}",                     // npm
        r"|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}", // SendGrid
        r"|PuTTY-User-Key-File-[0-9].*?(?:Private-MAC:[^\r\n]*|\z)", // PuTTY .ppk
        r"|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", // JWT
    ))
    .expect("static token regex compiles")
});

/// `key = value`, `Authorization:`, and `scheme://user:pass@host` pairs whose
/// value is a credential. The surrounding text is kept and only the value is
/// masked, so a guest still sees that a secret was set, not its value. The
/// value is whichever capture group matched; each branch has exactly one. An
/// `Authorization` value is the token after `Bearer` or `Basic`, else the whole
/// value with its quoted parameters (`Token token="a"`, Digest), to the end of
/// the quotes around the header or value, or of the line. A value may sit on
/// the line after its key; [`mask_pairs`] handles another key found there.
///
/// The key branch matches a credential word even inside a longer identifier
/// (`PGPASSWORD`, `AWS_SECRET_ACCESS_KEY`), tolerates an optional quote
/// (JSON/dict forms) and `:`, `=`, `:=`, or `=>` separators, and a quoted value
/// may hold spaces (a passphrase) and need no closing quote
/// (truncated/streaming); an unquoted value keeps a length floor to stay off
/// ordinary words. `pass`, `pwd`, and `key` are too common to match anywhere
/// (`--- PASS: TestFoo`, `PWD=/src`, `cache_key: a`), so they count only as
/// `_pass`, `_pwd` or a connection string's `;Pwd`, an upper-case `X_KEY`, or a
/// key named for a secret use.
// Constant, test-covered pattern; see the note on `TOKENS`.
#[allow(clippy::expect_used)]
static PAIRS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?i)\\?["']?(?:proxy-)?authorization\\?["']?\s*[:=]\s*\\?["']?"#,
        r#"(?:bearer|basic)\s+([A-Za-z0-9._~+/=-]{8,})"#,
        r#"|(?i)[a-z0-9_]*(?:(?:password|passwd|pass[_-]?phrase|secret|token|api[_-]?key"#,
        r#"|access[_-]?key|client[_-]?secret|private[_-]?key|credentials?"#,
        r#"|auth[_-]?token)[a-z0-9_]*"#,
        r#"|_pass|_pwd|;\s*pwd|(?-i:[A-Z0-9]_KEY)"#,
        r#"|(?:signing|encryption|master|account|shared|service|webhook|hmac|jwt)[_-]?key)"#,
        r#"\\?["']?\s*(?::=|=>|[:=])\s*\\?"#,
        r#"(?:"((?:(?s:\\.)|[^"\\])+\\?)|'((?:(?s:\\.)|[^'\\])+\\?)|([^\s"']{6,}))"#,
        r#"|[a-z][a-z0-9+.-]*://[^\s/:@]*:([^\s/]+)@"#,
        r#"|"(?:proxy-)?authorization\s*[:=]\s*((?:\\.|[^"\\\r\n]){8,})"#,
        r#"|'(?:proxy-)?authorization\s*[:=]\s*([^'\r\n]{8,})"#,
        r#"|(?:proxy-)?authorization\\?["']?\s*[:=]\s*\\?"#,
        r#"(?:"((?:(?s:\\.)|[^"\\])+\\?)|'((?:(?s:\\.)|[^'\\])+\\?)|([^\r\n]{8,}))"#,
    ))
    .expect("static pair regex compiles")
});

/// `text` with anything that looks like a live credential masked: provider
/// tokens, JWTs, and PEM keys as [`MASK`], and the value of a secret-named
/// `key = value`, `Authorization`, or URL-credentials pair likewise. Borrowed
/// unchanged when it holds none. Conservative by design — it keys off known
/// shapes and secret-named keys rather than entropy, so ordinary output
/// (hashes, base64 blobs, ids) is left intact and the rare false positive only
/// over-masks. `TOKENS` runs first so a whole key/token is masked before the
/// pair pass could otherwise mask only its first word and strand the rest.
pub(super) fn secrets(text: &str) -> Cow<'_, str> {
    let tokens = TOKENS.replace_all(text, MASK);
    match mask_pairs(&tokens) {
        // The pair pass changed nothing: return the token pass as is, which is
        // still borrowed from `text` when neither pass matched.
        None => tokens,
        Some(out) => Cow::Owned(out),
    }
}

/// `text` with the value of each [`PAIRS`] match replaced by [`MASK`], keeping
/// the text around it (key, separator, and any closing quote or `@`), or `None`
/// when there is nothing to mask. An empty or obvious non-secret literal stays.
///
/// What reads as one key's value can hold another key whose own value runs past
/// it: the line after an empty `A_KEY=`, or shell quotes read as escaped ones
/// (`password='a\' API_TOKEN='b'`). So each search resumes at the start of the
/// value just found, not its end, and overlapping values are masked as one.
fn mask_pairs(text: &str) -> Option<String> {
    let mut out = String::new();
    // Everything before `copied` is already in `out`, as written or masked.
    let mut copied = 0;
    let mut from = 0;
    // Text built of nested unfinished quotes would rescan its tail for every
    // key. Past this many bytes the rest is masked unread.
    let mut budget = text.len().saturating_mul(16).saturating_add(64 * 1024);
    while let Some(caps) = PAIRS.captures_at(text, from) {
        let Some(whole) = caps.get(0) else { break };
        // Exactly one value group matches; if none somehow did, mask the whole
        // pair rather than leak it.
        let value = (1..caps.len()).find_map(|group| caps.get(group));
        let (start, mut end) = value.map_or((whole.start(), whole.end()), |v| (v.start(), v.end()));
        let scanned = whole.end() - from;
        let exhausted = scanned > budget;
        budget = budget.saturating_sub(scanned);
        if exhausted {
            end = text.len();
        }
        if exhausted || !is_benign(&text[start..end]) {
            if start >= copied {
                out.push_str(&text[copied..start]);
                out.push_str(MASK);
            }
            copied = copied.max(end);
        }
        if exhausted {
            break;
        }
        from = if value.is_some() { start } else { end };
    }
    if copied == 0 {
        return None;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// Whether a captured value is a literal common enough that masking it would
/// only add noise, or is itself already the mask. Equality, not containment:
/// a value that merely *contains* `MASK` (a token masked by the first pass
/// with secret material still around it) must be masked in full, not kept.
fn is_benign(value: &str) -> bool {
    value == MASK
        || matches!(
            value.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "none" | "nil" | "yes" | "no" | "undefined" | "disabled"
        )
}

#[cfg(test)]
mod tests {
    use super::private_fields;

    #[test]
    fn drops_sign_in_and_secret_fields_anywhere_in_their_blocks() {
        let reply = "Sign in to continue.\n\
            :::oauth Sign in\n\
            url: https://login.example.test/device\n\
            Open the page, then type the code.\n\
            code: ABCD-EFGH\n\
            :::\n\
            :::secret API key\n\
            key: STRIPE_KEY\n\
            dest: env-file:.env.local\n\
            Paste it here.\n\
            :::\n\
            :::otp Code\n\
            code: 123456\n\
            :::\n\
            Done.";
        let shared = private_fields(reply);
        for private in [
            "login.example.test",
            "ABCD-EFGH",
            "STRIPE_KEY",
            ".env.local",
            "123456",
        ] {
            assert!(!shared.contains(private), "{private} in {shared}");
        }
        for kept in [
            "Sign in to continue.",
            ":::oauth Sign in",
            "Open the page, then type the code.",
            "Paste it here.",
            ":::otp Code",
            "Done.",
        ] {
            assert!(shared.contains(kept), "{kept} missing from {shared}");
        }
    }

    #[test]
    fn leaves_other_blocks_code_and_prose_as_written() {
        for reply in [
            "url: https://example.test\ncode: 42",
            ":::modal Pick\nurl: https://example.test\n:::",
            "```\n:::oauth Example\ncode: shown in docs\n:::\n```",
            "~~~md\n:::secret Example\nkey: EXAMPLE\n:::\n~~~",
            ":::oauth Sign in\n:::\ncode: after the block",
        ] {
            assert!(
                matches!(private_fields(reply), std::borrow::Cow::Borrowed(text) if text == reply),
                "{reply}"
            );
        }
    }

    #[test]
    fn drops_fields_under_nested_blocks_and_in_fences_inside_a_private_block() {
        for reply in [
            ":::oauth Sign in\n```\ncode: SECRET\n```\n:::",
            ":::oauth Sign in\n~~~\nurl: https://SECRET.test\n~~~\n:::",
            ":::oauth Sign in\n:::modal Pick\ncode: SECRET\n:::",
            ":::secret Key\n:::loud\nkey: SECRET\n:::",
            ":::otp Code\n```\ncode: SECRET\n:::\nstill fenced",
            ":::oauth Sign in\n```\n    ```\n:::\ncode: SECRET\nurl: https://SECRET.test",
            ":::oauth Sign in\n```\n```x\n:::\ncode: SECRET",
        ] {
            let shared = private_fields(reply);
            assert!(!shared.contains("SECRET"), "{reply:?} -> {shared:?}");
        }
        // Once the block closes, a field is ordinary text again.
        assert!(
            private_fields(":::oauth Sign in\ncode: SECRET\n:::\ncode: shown")
                .ends_with(":::\ncode: shown")
        );
    }
}

#[cfg(test)]
mod secret_tests {
    use super::{MASK, secrets};

    /// Builds a secret-shaped fixture from fragments so no contiguous
    /// credential literal is committed — push protection and secret scanners
    /// read file bytes, while the scanner under test sees the whole value at
    /// runtime. None of these are real credentials.
    fn joined(parts: &[&str]) -> String {
        parts.concat()
    }

    fn begin_key() -> String {
        joined(&["-----BEGIN OPENSSH ", "PRIVATE KEY-----"])
    }

    fn end_key() -> String {
        joined(&["-----END OPENSSH ", "PRIVATE KEY-----"])
    }

    #[test]
    fn masks_provider_token_shapes_whole() {
        for token in [
            joined(&["ghp_", "0123456789abcdefghijklmnopqrstuvwxyz"]),
            joined(&[
                "github_pat_",
                "11ABCDEFG0aBcDeFgHiJkL_mNoPqRsTuVwXyZ0123456789",
            ]),
            joined(&["xoxb-1234", "56789012-abcdefghijklmnop"]),
            joined(&["sk-", "ant-api03-abcdefABCDEF0123456789_long"]),
            joined(&["sk_live_", "abcdefghijklmnop0123"]),
            joined(&["glpat-", "ABCDEFGHIJ1234567890"]),
            joined(&["AIza", "SyA0123456789abcdefghijklmnopqrstuvw"]),
            joined(&["AKIA", "IOSFODNN7EXAMPLE"]),
            joined(&["xapp-", "1-A0123456789-abcdef"]),
            joined(&["hf_", "abcdefghijklmnopqrstuvwxyzABCDEFGH"]),
            joined(&["npm_", "0123456789abcdefghijklmnopqrstuvwxyz"]),
            joined(&["SG.", "abcdefghijklmnop0123.", "abcdefghijklmnop0123456789"]),
            joined(&[
                "PuTTY-User-Key-File-3: ssh-ed25519\n",
                "AAAAprivate\nPrivate-MAC: 0a1b",
            ]),
            joined(&[
                "eyJhbGciOiJIUzI1NiJ9",
                ".eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefGHIJKLmnop",
            ]),
        ] {
            let line = format!("the value was {token} apparently");
            let out = secrets(&line);
            assert!(!out.contains(&token), "{token} survived in {out}");
            assert!(out.contains(MASK), "no mask for {token}: {out}");
        }
    }

    #[test]
    fn masks_pem_private_key_blocks_across_lines() {
        let key_body = joined(&["b3BlbnNzaC1r", "ZXktdjEAAAAABG5vbmUAAAAEbm9uZQ"]);
        let body = format!("before\n{}\n{key_body}\n{}\nafter", begin_key(), end_key(),);
        let out = secrets(&body);
        assert!(!out.contains(&key_body), "key body survived: {out}");
        assert!(out.starts_with("before\n") && out.ends_with("\nafter"));
        assert!(out.contains(MASK));
    }

    #[test]
    fn masks_a_pem_key_even_when_assigned_to_a_variable() {
        // The ordering bug: a pair pass alone would mask only `-----BEGIN` and
        // strand the key body. TOKENS must run first and mask the whole block.
        let key_body = joined(&["MIIBVAIBADANBgkq", "hkiG9w0BAQEFAASCAT4"]);
        let line = format!(
            r#"PRIVATE_KEY="{}\n{key_body}\n{}""#,
            begin_key(),
            end_key()
        );
        let out = secrets(&line);
        assert!(!out.contains(&key_body), "key body survived: {out}");
        assert!(out.contains("PRIVATE_KEY=") && out.contains(MASK));
    }

    #[test]
    fn masks_a_truncated_pem_block_with_no_end_marker() {
        let key_body = joined(&["c3RyZWFtaW5n", "a2V5Ym9keXdpdGhvdXRlbmQ"]);
        let line = format!("{}\n{key_body}", begin_key());
        let out = secrets(&line);
        assert!(
            !out.contains(&key_body),
            "truncated key body survived: {out}"
        );
        assert!(out.contains(MASK));
    }

    #[test]
    fn masks_a_pgp_private_key_block_armor() {
        let begin = joined(&["-----BEGIN PGP ", "PRIVATE KEY BLOCK-----"]);
        let end = joined(&["-----END PGP ", "PRIVATE KEY BLOCK-----"]);
        let key_body = joined(&["lQOYBF2fake", "pgparmorbodyxxxxxxxx"]);
        let line = format!("{begin}\n{key_body}\n{end}");
        let out = secrets(&line);
        assert!(!out.contains(&key_body), "pgp key body survived: {out}");
        assert!(out.contains(MASK));
    }

    #[test]
    fn masks_an_unterminated_quoted_value_to_end_of_text() {
        // No closing quote (truncated output or a value cut mid-stream): the
        // whole remaining value must still be masked.
        for (line, gone) in [
            (r#"DB_PASSWORD="hunter2hunter"#, "hunter2hunter"),
            ("password='correct horse batt", "correct horse batt"),
        ] {
            let out = secrets(line);
            assert!(!out.contains(gone), "value survived in {line:?}: {out}");
            assert!(out.contains(MASK), "no mask for {line:?}: {out}");
        }
    }

    #[test]
    fn masks_a_value_that_only_partly_overlaps_the_mask() {
        // A value that merely contains MASK (plus trailing secret material) is
        // masked in full, not kept as benign.
        let out = secrets("secret=[redacted]leftovers");
        assert_eq!(out.as_ref(), "secret=[redacted]");
        // An exact mask stays as is.
        assert_eq!(secrets("secret=[redacted]").as_ref(), "secret=[redacted]");
    }

    #[test]
    fn masks_values_after_colon_equals_and_arrow_separators() {
        for (line, gone) in [
            ("password := supersecretvalue", "supersecretvalue"),
            (r#":api_token => "abcdef123456""#, "abcdef123456"),
            (
                "Proxy-Authorization: Basic dXNlcjpwYXNzd29yZA==",
                "dXNlcjpwYXNzd29yZA",
            ),
        ] {
            let out = secrets(line);
            assert!(!out.contains(gone), "value survived in {line:?}: {out}");
            assert!(out.contains(MASK), "no mask for {line:?}: {out}");
        }
    }

    #[test]
    fn masks_short_credential_key_names_and_bare_authorization() {
        for (line, gone) in [
            ("DB_PASS=hunter2secret", "hunter2secret"),
            ("MYSQL_PWD=sup3rs3cret", "sup3rs3cret"),
            ("Server=db;Uid=sa;Pwd=sup3rs3cret;", "sup3rs3cret"),
            ("STRIPE_KEY=abc123def456", "abc123def456"),
            ("signing_key: deadbeefcafe1234", "deadbeefcafe1234"),
            ("SSH_PASSPHRASE='correct horse'", "correct horse"),
            ("Authorization: abcdef12345678", "abcdef12345678"),
            ("Authorization: Negotiate YIIabcdef123", "YIIabcdef123"),
            (r#"{"Authorization": "abcdef12345678"}"#, "abcdef12345678"),
        ] {
            let out = secrets(line);
            assert!(!out.contains(gone), "value survived in {line:?}: {out}");
            assert!(out.contains(MASK), "no mask for {line:?}: {out}");
        }
    }

    #[test]
    fn masks_quoted_parameters_of_an_authorization_header() {
        for line in [
            r#"Authorization: Token token="hunter2secret""#,
            r#"Authorization: Token api_token="hunter2secret", nonce="a""#,
            r#"Authorization: ApiKey api_key="hunter2secret""#,
            r#"Authorization: Digest username="bob", response="hunter2secret""#,
            r#"{"Authorization": "Digest username=\"bob\", response=\"hunter2secret\""}"#,
            r#"curl -H "Authorization: ApiKey k=\"hunter2secret\"" https://a.test"#,
            r#"curl -H 'Authorization: ApiKey k="hunter2secret"' https://a.test"#,
        ] {
            let out = secrets(line);
            assert!(!out.contains("hunter2secret"), "{line:?} -> {out}");
            assert!(out.contains(MASK), "no mask for {line:?}: {out}");
            assert_eq!(line.contains("a.test"), out.contains("a.test"), "{out}");
        }
    }

    #[test]
    fn an_empty_value_does_not_hide_the_next_lines_secret() {
        for line in [
            "STRIPE_KEY=\nDB_PASSWORD=\"hunter2 secret\"",
            "API_TOKEN=\r\nDB_PASSWORD='hunter2 secret'",
            "credentials:\n  password: \"hunter2 secret\"",
            "A_KEY=\nB_KEY=\nDB_PASS=\"hunter2 secret\"",
            "STRIPE_KEY=\nDB_PASSWORD = \"hunter2 secret\"",
            "Authorization:\n\"password\": \"hunter2 secret\"",
            "credentials:\n  password:\n    hunter2secret",
            "API_TOKEN=\nDB_PASSWORD=\nhunter2secret",
            "API_TOKEN=\nAuthorization:Bearer hunter2secret",
            "API_TOKEN=\nAuthorization:ApiKey hunter2secret",
            "API_TOKEN=\nAuthorization: Digest response=\"hunter2secret\"",
            "API_TOKEN=\npassword=>\"hunter2 secret\"",
            "API_TOKEN=\npassword=\\\"hunter2 secret\\\"",
        ] {
            let out = secrets(line);
            assert!(!out.contains("secret"), "{line:?} -> {out}");
            assert!(out.contains(MASK), "no mask for {line:?}: {out}");
        }
    }

    #[test]
    fn masks_both_of_two_adjacent_shell_assignments() {
        // A shell's single quotes take a backslash literally, so the first
        // value ends at `\'`, where JSON or Python would read on.
        let out = secrets(r"password='hunter2\' API_TOKEN='opaque-value-123' done");
        assert!(!out.contains("hunter2"), "{out}");
        assert!(!out.contains("opaque-value-123"), "{out}");
        assert!(out.ends_with("' done"), "{out}");
    }

    #[test]
    fn nested_unfinished_quotes_are_masked_in_bounded_work() {
        // Every key opens a value reaching the end of the text. The better of
        // two tries, as other work on the computer slows one down.
        let time = |keys: usize| {
            let line = r#"a_pass=\""#.repeat(keys) + "hunter2secret";
            let tries = [(); 2].map(|()| {
                let started = std::time::Instant::now();
                assert!(!secrets(&line).contains("hunter2secret"));
                started.elapsed()
            });
            tries[0].min(tries[1])
        };
        // Eight times the text takes about eight times as long, where reading
        // the rest again for every key would take 64 times.
        let (short, long) = (time(500), time(4_000));
        assert!(long < short * 32, "{short:?} grew to {long:?}");
    }

    #[test]
    fn masks_a_value_on_the_line_after_its_key() {
        for line in [
            "Password:\nhunter2secret\ndone",
            "Password:\r\n\r\n  hunter2secret\r\ndone",
            "\"password\":\n  \"hunter2secret and more\",\ndone",
            "API_TOKEN=\nhunter2secret=\ndone",
            "API_TOKEN=\nhunter2secret==\ndone",
            "API_TOKEN:\nuser:hunter2secret\ndone",
            "Authorization:\n  Token token=\"hunter2secret\"\ndone",
            "Authorization:\n  ApiKey hunter2secret\ndone",
            "Authorization:\nhunter2secret\ndone",
            "\"Authorization\":\n  \"ApiKey hunter2secret\"\ndone",
        ] {
            let out = secrets(line);
            assert!(!out.contains("hunter2secret"), "{line:?} -> {out}");
            assert!(
                out.contains(MASK) && out.ends_with("done"),
                "{line:?} -> {out}"
            );
        }
    }

    #[test]
    fn masks_every_credential_in_a_value_holding_a_masked_token() {
        let pat = joined(&["ghp_", "0123456789abcdefghijklmnopqrstuvwxyz"]);
        let line = format!(r#"credentials='{{"pat":"{pat}","db":"hunter2hunter"}}'"#);
        let out = secrets(&line);
        assert!(!out.contains("hunter2hunter"), "password survived: {out}");
    }

    #[test]
    fn masks_only_the_value_of_a_secret_named_pair() {
        let cases = [
            (
                format!(
                    "export GITHUB_TOKEN={}",
                    joined(&["ghp_secret", "value0123longxyz"])
                ),
                "GITHUB_TOKEN=",
                joined(&["ghp_secret", "value0123longxyz"]),
            ),
            (
                "PGPASSWORD=hunter2hunter psql".to_owned(),
                "PGPASSWORD=",
                "hunter2hunter".to_owned(),
            ),
            (
                "AWS_SECRET_ACCESS_KEY: wJalrXUtnFEMI/K7MDENG".to_owned(),
                "AWS_SECRET_ACCESS_KEY:",
                "wJalrXUtnFEMI".to_owned(),
            ),
            (
                r#"api_key = "abcdef123456""#.to_owned(),
                "api_key =",
                "abcdef123456".to_owned(),
            ),
            (
                "Authorization: Bearer abcdef.ghijkl.mnopqr".to_owned(),
                "Authorization: Bearer ",
                "abcdef.ghijkl.mnopqr".to_owned(),
            ),
        ];
        for (line, kept, gone) in cases {
            let out = secrets(&line);
            assert!(out.contains(kept), "key dropped from {line:?}: {out}");
            assert!(!out.contains(&gone), "value survived in {line:?}: {out}");
            assert!(out.contains(MASK), "no mask for {line:?}: {out}");
        }
    }

    #[test]
    fn masks_quoted_json_dict_and_spaced_values() {
        for (line, gone) in [
            (r#"{"api_token": "abcdef123456"}"#, "abcdef123456"),
            (r#"{'secret': 'topsecret1'}"#, "topsecret1"),
            // A quoted value may hold spaces (a passphrase); mask all of it.
            (
                r#"password = "correct horse battery""#,
                "correct horse battery",
            ),
            // An escaped quote inside the value does not end it.
            (r#"{"password":"ab\"secret-tail"}"#, "secret-tail"),
            // A backslash-newline (line continuation) does not strand the rest.
            ("password=\"aaaabbbb\\\nzzzzsecret\"", "zzzzsecret"),
        ] {
            let out = secrets(line);
            assert!(!out.contains(gone), "value survived in {line:?}: {out}");
            assert!(out.contains(MASK), "no mask for {line:?}: {out}");
        }
    }

    #[test]
    fn masks_the_password_in_url_credentials() {
        let out = secrets("clone https://alice:s3cr3tpass@github.com/org/repo.git");
        assert!(!out.contains("s3cr3tpass"), "url password survived: {out}");
        // Scheme, user, and host are kept.
        assert!(out.contains("https://alice:") && out.contains("@github.com/org/repo.git"));
        assert!(out.contains(MASK));

        // A password that itself contains `@` is masked through the last `@`.
        let dsn = secrets("postgres://u:p@ss:w0rd@db.internal:5432/app");
        assert!(
            !dsn.contains("p@ss:w0rd"),
            "url password with @ survived: {dsn}"
        );
        assert!(dsn.contains("@db.internal:5432/app"), "host dropped: {dsn}");
    }

    #[test]
    fn leaves_ordinary_output_untouched_and_borrowed() {
        for line in [
            "Compiling sheprd-remote-control v0.1.0",
            "commit 29668196ab6f on branch main",
            "primary key: id (integer not null)",
            "sha256: e3b0c44298fc1c149afbf4c8996fb924",
            "tokens used: 1234 of 200000",
            "password required: false",
            "--- PASS: TestShareWorker (0.00s)",
            "tests_passed: everything",
            "PWD=/Users/alice/code",
            "cache_key: user-profile-42",
            "primary_key: account_id",
            "cloning https://github.com/org/repo.git",
        ] {
            assert!(
                matches!(secrets(line), std::borrow::Cow::Borrowed(text) if text == line),
                "unexpectedly rewrote {line:?} -> {:?}",
                secrets(line),
            );
        }
    }

    #[test]
    fn keeps_benign_literals_after_a_secret_key() {
        // A secret-named key set to an obvious non-secret keeps its value
        // (the pair still matches, so the result is owned, not borrowed).
        assert_eq!(secrets("password: disabled").as_ref(), "password: disabled");
        assert_eq!(secrets("token=false").as_ref(), "token=false");
    }
}
