//! `WWW-Authenticate` challenges (RFC 9110 section 11), and the scopes in them.
use ureq::http::{HeaderMap, header::WWW_AUTHENTICATE};

const SCOPE_LIMIT: usize = 2048;

/// What a server's Bearer challenge said, still unchecked.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Bearer {
    pub resource_metadata: Option<String>,
    pub scope: Option<String>,
    pub error: Option<String>,
}

impl Bearer {
    /// The Bearer challenge in `headers`, the one naming resource metadata if
    /// there are several.
    pub(super) fn read(headers: &HeaderMap) -> Option<Self> {
        let mut found: Option<Self> = None;
        for (scheme, params) in headers
            .get_all(WWW_AUTHENTICATE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(parse)
        {
            if !scheme.eq_ignore_ascii_case("bearer") {
                continue;
            }
            let param = |name: &str| {
                params
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.clone())
            };
            let bearer = Self {
                resource_metadata: param("resource_metadata"),
                scope: param("scope"),
                error: param("error"),
            };
            if bearer.resource_metadata.is_some() {
                return Some(bearer);
            }
            found.get_or_insert(bearer);
        }
        found
    }

    /// The scopes a server says a token lacks, if that is what it said.
    pub(super) fn insufficient_scope(headers: &HeaderMap) -> Option<String> {
        let bearer = Self::read(headers)?;
        (bearer.error.as_deref() == Some("insufficient_scope"))
            .then(|| scopes([bearer.scope.as_deref().unwrap_or("")]))
    }
}

/// Joins space separated lists: each valid scope once, in order, bounded.
pub(super) fn scopes<'a>(lists: impl IntoIterator<Item = &'a str>) -> String {
    let mut joined = String::new();
    for scope in lists.into_iter().flat_map(str::split_ascii_whitespace) {
        let valid = scope
            .bytes()
            .all(|b| matches!(b, 0x21 | 0x23..=0x5b | 0x5d..=0x7e));
        if !valid
            || joined.len() + scope.len() >= SCOPE_LIMIT
            || joined.split(' ').any(|known| known == scope)
        {
            continue;
        }
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(scope);
    }
    joined
}

type Challenge = (String, Vec<(String, String)>);

fn parse(header: &str) -> Vec<Challenge> {
    let mut challenges: Vec<Challenge> = Vec::new();
    let mut rest = header;
    loop {
        rest = rest.trim_start_matches([' ', '\t', ',']);
        let Some(first) = rest.chars().next() else {
            return challenges;
        };
        let (word, after) = split(rest, is_token);
        if word.is_empty() {
            // Not a challenge. Skip it, quoted strings whole, and go on.
            rest = match rest.strip_prefix('"') {
                Some(quoted) => unquote(quoted).1,
                None => &rest[first.len_utf8()..],
            };
            continue;
        }
        if let Some(value) = after.trim_start().strip_prefix('=') {
            let value = value.trim_start();
            let (value, after) = match value.strip_prefix('"') {
                Some(quoted) => unquote(quoted),
                // Some servers leave a URL unquoted, which is no token.
                None => {
                    let (value, after) = split(value, |c| !matches!(c, ',' | ' ' | '\t'));
                    (value.to_owned(), after)
                }
            };
            if let Some((_, params)) = challenges.last_mut() {
                params.push((word.to_owned(), value));
            }
            rest = after;
            continue;
        }
        challenges.push((word.to_owned(), Vec::new()));
        // `Negotiate abc==` carries one token68 rather than parameters.
        let (_, tail) = split(after.trim_start(), |c| {
            c.is_ascii_alphanumeric() || "-._~+/".contains(c)
        });
        let tail = tail.trim_start_matches('=').trim_start();
        rest = if tail.is_empty() || tail.starts_with(',') {
            tail
        } else {
            after
        };
    }
}

fn split(text: &str, take: impl Fn(char) -> bool) -> (&str, &str) {
    text.split_at(text.find(|c| !take(c)).unwrap_or(text.len()))
}

fn is_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
}

/// Reads up to the closing quote, and returns what follows it.
fn unquote(text: &str) -> (String, &str) {
    let mut value = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return (value, &text[at + 1..]),
            '\\' => value.extend(chars.next().map(|(_, c)| c)),
            c => value.push(c),
        }
    }
    (value, "")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn headers(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(WWW_AUTHENTICATE, value.parse().unwrap());
        }
        headers
    }

    #[test]
    fn quoted_commas_and_other_schemes_do_not_hide_the_bearer_challenge() {
        let expected = Bearer {
            resource_metadata: Some("https://a.example/meta?x=1,2".into()),
            scope: Some("read write".into()),
            error: Some("invalid_token".into()),
        };
        for values in [
            &[
                r#"Basic realm="a, Bearer resource_metadata=\"https://evil.example\"", Negotiate abc==, bearer realm="x", error="invalid_token", scope = "read write", Resource_Metadata="https://a.example/meta?x=1,2""#,
            ][..],
            &[
                "Negotiate",
                r#"Bearer error=invalid_token,scope="read write",resource_metadata="https://a.example/meta?x=1,2",DPoP algs="ES256""#,
            ],
            &[
                "Bearer",
                r#"Bearer resource_metadata="https://a.example/meta?x=1,2" scope="read write" error="invalid_token""#,
            ],
        ] {
            assert_eq!(
                Bearer::read(&headers(values)).as_ref(),
                Some(&expected),
                "{values:?}"
            );
        }
        let bare = Bearer::read(&headers(&["Bearer resource_metadata=https://a.example/m"]));
        assert_eq!(
            bare.unwrap().resource_metadata.as_deref(),
            Some("https://a.example/m")
        );
    }

    #[test]
    fn malformed_challenges_end_without_a_result() {
        for value in ["", ",,,", "=", "\"open", "Basic realm=\"x\\", "a=b=c, @@"] {
            assert_eq!(Bearer::read(&headers(&[value])), None, "{value}");
        }
        let long = format!("Bearer {}", "a=\"".repeat(5000));
        assert!(Bearer::read(&headers(&[&long])).is_some());
    }

    #[test]
    fn insufficient_scope_keeps_only_valid_bounded_scopes() {
        let read = |value: &str| Bearer::insufficient_scope(&headers(&[value]));
        assert_eq!(
            read(r#"Bearer error="insufficient_scope", scope="a:b  a:b c\\d https://x/y.z e\"f""#)
                .as_deref(),
            Some("a:b https://x/y.z")
        );
        assert_eq!(read("Bearer error=insufficient_scope").as_deref(), Some(""));
        assert_eq!(
            read(r#"Bearer error="invalid_token", scope="insufficient_scope""#),
            None
        );
        let many = (0..5000).map(|n| format!("s{n} ")).collect::<String>();
        let kept = read(&format!(
            "Bearer error=\"insufficient_scope\", scope=\"{many}\""
        ));
        assert!(kept.is_some_and(|kept| kept.len() <= SCOPE_LIMIT && kept.starts_with("s0 s1 ")));
    }
}
