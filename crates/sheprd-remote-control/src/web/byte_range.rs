//! One byte range of a file (RFC 9110, section 14), so a phone plays a video
//! while it arrives and seeks without fetching what it skips.
use axum::http::{HeaderMap, header};

/// What a request asks of a file of a known size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Wanted {
    /// All of it: no range, several of them, or one that does not parse,
    /// which a server may ignore.
    Whole,
    Part {
        start: u64,
        length: u64,
    },
    /// A range that starts past the end.
    Outside,
}

pub(crate) fn wanted(headers: &HeaderMap, size: u64) -> Wanted {
    // A condition this server has no validator for: only the whole file is
    // sure to be what the phone expects.
    if headers.contains_key(header::IF_RANGE) {
        return Wanted::Whole;
    }
    headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| parse(value, size))
        .unwrap_or(Wanted::Whole)
}

fn parse(value: &str, size: u64) -> Option<Wanted> {
    let (unit, range) = value.split_once('=')?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (first, last) = range.trim().split_once('-')?;
    if first.is_empty() {
        // The last bytes of the file, as many as it has.
        let length = number(last)?.min(size);
        return Some(if length == 0 {
            Wanted::Outside
        } else {
            Wanted::Part {
                start: size - length,
                length,
            }
        });
    }
    let start = number(first)?;
    let last = if last.is_empty() {
        u64::MAX
    } else {
        number(last)?
    };
    if last < start {
        return None;
    }
    if start >= size {
        return Some(Wanted::Outside);
    }
    Some(Wanted::Part {
        start,
        length: last.min(size - 1) - start + 1,
    })
}

/// Digits only: `u64` also parses a leading `+`.
fn number(text: &str) -> Option<u64> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn of(range: &str, size: u64) -> Wanted {
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_str(range).unwrap());
        wanted(&headers, size)
    }

    #[test]
    fn a_range_is_cut_to_the_file() {
        let part = |start, length| Wanted::Part { start, length };
        assert_eq!(of("bytes=0-1", 10), part(0, 2));
        assert_eq!(of("Bytes=4-", 10), part(4, 6));
        assert_eq!(of("bytes=4-99", 10), part(4, 6));
        assert_eq!(of("bytes=-3", 10), part(7, 3));
        assert_eq!(of("bytes=-99", 10), part(0, 10));
    }

    #[test]
    fn a_range_past_the_end_is_refused_and_a_bad_one_ignored() {
        for (range, size) in [("bytes=10-", 10), ("bytes=-0", 10), ("bytes=0-0", 0)] {
            assert_eq!(of(range, size), Wanted::Outside, "{range}");
        }
        for range in [
            "bytes=5-2",
            "bytes=0-1,4-5",
            "items=0-1",
            "bytes=+1-2",
            "bytes=-",
            "bytes=a-b",
            "bytes=99999999999999999999-",
        ] {
            assert_eq!(of(range, 10), Wanted::Whole, "{range}");
        }
        assert_eq!(wanted(&HeaderMap::new(), 10), Wanted::Whole);
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-1"));
        headers.insert(header::IF_RANGE, HeaderValue::from_static("\"tag\""));
        assert_eq!(wanted(&headers, 10), Wanted::Whole);
    }
}
