//! Reading the commit or tag Git asks to have signed. Strict: what is not
//! exactly one is refused, so nothing else (a signed push's certificate,
//! an arbitrary file) gets a signature under a commit's name.

/// What a person approves, read from the signed bytes themselves.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signable<'a> {
    pub kind: Kind<'a>,
    /// The message's first line.
    pub subject: &'a str,
    /// How many lines with text follow it.
    pub more_lines: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kind<'a> {
    Commit {
        tree: &'a str,
        parents: Vec<&'a str>,
        author: &'a str,
        committer: &'a str,
    },
    Tag {
        object: &'a str,
        name: &'a str,
        tagger: &'a str,
    },
}

impl<'a> Signable<'a> {
    /// `None` when `bytes` is not a well-formed, unsigned commit or tag.
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        let text = std::str::from_utf8(bytes).ok()?;
        if text.contains('\0') || text.len() > super::MAX_OBJECT {
            return None;
        }
        let (head, message) = text.split_once("\n\n")?;
        let mut lines = head.split('\n').peekable();
        let kind = if head.starts_with("tree ") {
            let tree = id(lines.next()?.strip_prefix("tree ")?)?;
            let mut parents = Vec::new();
            while let Some(parent) = lines.next_if(|line| line.starts_with("parent ")) {
                parents.push(id(parent.strip_prefix("parent ")?)?);
            }
            let author = person(lines.next()?.strip_prefix("author ")?)?;
            let committer = person(lines.next()?.strip_prefix("committer ")?)?;
            // Git may add others (`encoding`, a merged tag), each a name and
            // a value, continued on lines that start with a space.
            let mut first = true;
            for line in lines {
                let continued = !first && line.starts_with(' ');
                let named = line
                    .split_once(' ')
                    .is_some_and(|(name, _)| !name.is_empty());
                let repeats = ["tree ", "parent ", "author ", "committer ", "gpgsig"]
                    .iter()
                    .any(|taken| line.starts_with(taken));
                if !continued && (!named || repeats) {
                    return None;
                }
                first = false;
            }
            Kind::Commit {
                tree,
                parents,
                author,
                committer,
            }
        } else {
            let object = id(lines.next()?.strip_prefix("object ")?)?;
            lines.next()?.strip_prefix("type ")?;
            let name = lines.next()?.strip_prefix("tag ")?;
            let tagger = person(lines.next()?.strip_prefix("tagger ")?)?;
            if lines.next().is_some() {
                return None;
            }
            Kind::Tag {
                object,
                name,
                tagger,
            }
        };
        let mut lines = message.trim_start_matches('\n').lines();
        Some(Self {
            kind,
            subject: lines.next().unwrap_or(""),
            more_lines: lines.filter(|line| !line.trim().is_empty()).count(),
        })
    }
}

/// A SHA-1 or SHA-256 object id, as Git writes it.
fn id(text: &str) -> Option<&str> {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    (matches!(text.len(), 40 | 64) && text.bytes().all(hex)).then_some(text)
}

/// `Name <email>`, from `Name <email> SECONDS ZONE`, with the only angle
/// brackets there: Git writes no others, and a second email would be read
/// differently by whoever else reads the commit.
fn person(text: &str) -> Option<&str> {
    let (who, when) = text.split_once("> ")?;
    let (name, email) = who.split_once('<')?;
    let (seconds, zone) = when.split_once(' ')?;
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let dated = (1..=18).contains(&seconds.len()) && digits(seconds);
    let zoned = zone.len() == 5 && zone.strip_prefix(['+', '-']).is_some_and(digits);
    let alone = ![name, email].iter().any(|part| part.contains(['<', '>']));
    (alone && dated && zoned).then(|| &text[..=who.len()])
}
