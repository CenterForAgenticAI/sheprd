//! An agent's text as it streams, cut where a line is only a local picture,
//! so the picture shows at that line as soon as it is written. Everything
//! else passes through at once; only a line that may still turn out to be a
//! picture waits for its end. Code fences and `:::` blocks stay whole. The
//! hidden line that names the chat's space (`::title`) is cut out alike.

use crate::fence::Fence;
use sheprd_chat_protocol::space;

/// The longest line read as a picture, and the most kept of any line to
/// tell whether it opens or closes a block.
const MAX_LINE: usize = 8 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Piece<P> {
    Text(String),
    Picture(P),
    /// What a `::title` line says, which may be nothing.
    Title(String),
}

#[derive(Debug, Default)]
pub(crate) struct Stream {
    /// Inside a `:::` block.
    block: bool,
    fence: Option<Fence>,
    /// The end of the current line that was not passed on.
    held: String,
    /// The current line so far.
    line: String,
    /// A line was just cut out: the blank lines after it go too.
    after_cut: bool,
    /// The last line passed on has words, so a paragraph may go on.
    in_paragraph: bool,
}

impl Stream {
    /// The pieces `text` completes. `show` reads the picture a line links,
    /// or leaves the line as text.
    pub(crate) fn push<P>(
        &mut self,
        text: &str,
        mut show: impl FnMut(&str) -> Option<P>,
    ) -> Vec<Piece<P>> {
        let mut pieces = Vec::new();
        for part in text.split_inclusive('\n') {
            let room = MAX_LINE.saturating_sub(self.line.len());
            self.line.push_str(&part[..part.floor_char_boundary(room)]);
            self.held.push_str(part);
            let ended = part.ends_with('\n');
            if self.may_be_cut() && !ended {
                continue;
            }
            self.pass(&mut pieces, &mut show);
            if ended {
                self.end_line();
            }
        }
        pieces
    }

    /// Whether text waits for the end of its line.
    pub(crate) fn holds(&self) -> bool {
        !self.held.is_empty()
    }

    /// The message ended: what was held is its last line.
    pub(crate) fn finish<P>(&mut self, mut show: impl FnMut(&str) -> Option<P>) -> Vec<Piece<P>> {
        let mut pieces = Vec::new();
        if self.holds() {
            self.pass(&mut pieces, &mut show);
        }
        *self = Self::default();
        pieces
    }

    /// Whether the current line, held whole, reads as a picture or a title
    /// so far.
    fn may_be_cut(&self) -> bool {
        let start = self.line.trim_start();
        self.fence.is_none()
            && !self.block
            && self.line.len() < MAX_LINE
            && self.held.len() == self.line.len()
            && ["![", "::title"]
                .iter()
                .any(|open| start.starts_with(open) || open.starts_with(start))
    }

    fn pass<P>(&mut self, pieces: &mut Vec<Piece<P>>, show: &mut impl FnMut(&str) -> Option<P>) {
        let candidate = self.may_be_cut();
        let held = std::mem::take(&mut self.held);
        if candidate {
            if self.after_cut && held.trim().is_empty() {
                return;
            }
            if let Some(title) = space::title_line(&held) {
                pieces.push(Piece::Title(title.to_owned()));
                // Between two paragraphs, the blank line after it stays.
                self.after_cut = !self.in_paragraph;
                return;
            }
            if let Some(picture) = show(held.trim()) {
                pieces.push(Piece::Picture(picture));
                self.after_cut = true;
                self.in_paragraph = false;
                return;
            }
        }
        self.after_cut = false;
        self.in_paragraph = !self.line.trim().is_empty();
        match pieces.last_mut() {
            Some(Piece::Text(text)) => text.push_str(&held),
            _ => pieces.push(Piece::Text(held)),
        }
    }

    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        let line = line.trim_end();
        if let Some(open) = self.fence {
            if open.closes(line) {
                self.fence = None;
            }
        } else if let Some(open) = Fence::open(line) {
            self.fence = Some(open);
        } else if self.block {
            self.block = !line.ends_with(":::");
        } else if let Some(rest) = line.trim_start().strip_prefix(":::") {
            self.block = !rest.is_empty() && !rest.ends_with(":::");
        }
    }
}

/// A whole message without its `::title` lines, for one read from an
/// agent's own log.
pub(crate) fn without_titles(text: String) -> String {
    if !text.contains("::title") {
        return text;
    }
    let mut stream = Stream::default();
    let none = |_: &str| None::<()>;
    let mut pieces = stream.push(&text, none);
    pieces.extend(stream.finish(none));
    pieces
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Text(text) => Some(text),
            Piece::Picture(()) | Piece::Title(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `chunks`, reading any whole-line picture but `![gone](…)`:
    /// text as is, a picture as `<its line>`.
    fn cut(chunks: &[&str]) -> Vec<String> {
        let show = |line: &str| {
            (crate::pictures::is_alone(line) && !line.starts_with("![gone]"))
                .then(|| line.to_owned())
        };
        let mut stream = Stream::default();
        let mut pieces: Vec<_> = chunks
            .iter()
            .flat_map(|chunk| stream.push(chunk, show))
            .collect();
        pieces.extend(stream.finish(show));
        pieces
            .into_iter()
            .map(|piece| match piece {
                Piece::Text(text) => text,
                Piece::Picture(line) => format!("<{line}>"),
                Piece::Title(title) => format!("<title {title}>"),
            })
            .collect()
    }

    #[test]
    fn a_picture_line_is_cut_out_where_it_stands() {
        let expected = ["Four:\n\n", "<![A](a.png)>", "<![B](b.png)>", "Pick one.\n"];
        let whole = "Four:\n\n![A](a.png)\n\n![B](b.png)\n\nPick one.\n";
        assert_eq!(cut(&[whole]), expected);
        // However the text is split, the same pieces come out.
        let chars: Vec<String> = whole.chars().map(String::from).collect();
        let chars: Vec<&str> = chars.iter().map(String::as_str).collect();
        let mut joined: Vec<String> = Vec::new();
        for piece in cut(&chars) {
            match joined.last_mut() {
                Some(last) if !last.starts_with('<') && !piece.starts_with('<') => {
                    last.push_str(&piece);
                }
                _ => joined.push(piece),
            }
        }
        assert_eq!(joined, expected);
    }

    #[test]
    fn a_title_line_is_cut_out_however_it_arrives() {
        let whole = "::title Fix login\n\nLooking now.\n";
        assert_eq!(cut(&[whole]), ["<title Fix login>", "Looking now.\n"]);
        let chars: Vec<String> = whole.chars().map(String::from).collect();
        let chars: Vec<&str> = chars.iter().map(String::as_str).collect();
        assert_eq!(cut(&chars).concat(), "<title Fix login>Looking now.\n");
        // The last line of a message needs no line end.
        assert_eq!(
            cut(&["Done.\n::ti", "tle Fix login"]),
            ["Done.\n", "<title Fix login>"]
        );
        for text in ["```\n::title x\n```\n", "::titles x\n", "::next Go\n", "::"] {
            assert_eq!(cut(&[text]).concat(), text);
        }
    }

    #[test]
    fn a_title_between_paragraphs_leaves_them_apart() {
        for (text, kept) in [
            ("One.\n::title x\n\nTwo.", "One.\n\nTwo."),
            ("One.\n\n::title x\n\nTwo.", "One.\n\nTwo."),
            ("::title x\n\n::title y\n\nTwo.", "Two."),
        ] {
            assert_eq!(without_titles(text.to_owned()), kept, "{text:?}");
        }
    }

    #[test]
    fn a_whole_message_loses_only_its_title() {
        let text = "::title Fix login\n\nSee\n![A](a.png)\n```\n::title x\n```";
        assert_eq!(
            without_titles(text.to_owned()),
            "See\n![A](a.png)\n```\n::title x\n```"
        );
    }

    #[test]
    fn text_passes_at_once_and_only_a_possible_picture_waits() {
        let mut stream = Stream::default();
        let none = |_: &str| None::<()>;
        assert_eq!(stream.push("Hel", none), [Piece::Text("Hel".into())]);
        assert_eq!(stream.push("lo\n!", none), [Piece::Text("lo\n".into())]);
        assert!(stream.holds());
        assert_eq!(stream.push("wow", none), [Piece::Text("!wow".into())]);
        assert!(!stream.holds());
    }

    #[test]
    fn other_lines_code_and_blocks_stay_text() {
        for text in [
            "see ![A](a.png)\n",
            "![A](a.png) and more\n",
            "![gone](a.png)\n\nmore\n",
            "```md\n![A](a.png)\n```\n",
            ":::slam\n![A](a.png)\n:::\n",
        ] {
            assert_eq!(cut(&[text]).concat(), text);
        }
        assert_eq!(
            cut(&["```\nx\n```\n:::slam hi :::\n![A](a.png)"]),
            ["```\nx\n```\n:::slam hi :::\n", "<![A](a.png)>"]
        );
    }
}
