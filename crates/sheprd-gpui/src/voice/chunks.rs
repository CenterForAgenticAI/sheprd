//! Speech uses Sheprd's link wording and strict chat button grammar.
use moonkit_voice::LONGEST;
use std::borrow::Cow;

const LINK_WORDS: &str = "the link in the chat";
pub(super) const MAX_SPEECH_BYTES: usize = 8_000;

#[derive(Debug)]
pub(crate) struct SpeechChunks(moonkit_voice::SpeechChunks);

impl Default for SpeechChunks {
    fn default() -> Self {
        Self(moonkit_voice::SpeechChunks::default().with_link_words(LINK_WORDS))
    }
}

impl SpeechChunks {
    pub(crate) fn next(&mut self, answer: &str) -> Vec<String> {
        self.collect(answer, false)
    }

    pub(crate) fn finish(&mut self, answer: &str) -> Vec<String> {
        self.collect(answer, true)
    }

    fn collect(&mut self, answer: &str, complete: bool) -> Vec<String> {
        let checked = checked_buttons(answer);
        let text = prepare(&checked, complete);
        let pieces = if complete {
            self.0.finish(&text)
        } else {
            self.0.next(&text)
        };
        let mut spoken = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let piece = if piece.contains([PIPE, BRACKET]) {
                piece.replace(PIPE, "|").replace(BRACKET, "[")
            } else {
                piece
            };
            push_bounded(&mut spoken, piece);
        }
        spoken
    }
}

// The provider limits formatted UTF-8 bytes, while Moonkit targets a
// character count and may keep a whole Markdown construct together.
fn push_bounded(spoken: &mut Vec<String>, piece: String) {
    if piece.len() <= MAX_SPEECH_BYTES {
        spoken.push(piece);
        return;
    }
    let mut rest = piece.as_str();
    while rest.len() > MAX_SPEECH_BYTES {
        let end = rest.floor_char_boundary(MAX_SPEECH_BYTES);
        let at = rest[..end].rfind(' ').filter(|&i| i > 0).unwrap_or(end);
        spoken.push(rest[..at].to_owned());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        spoken.push(rest.to_owned());
    }
}

// Hide literal punctuation from Moonkit's Markdown scanner. These two
// nonprinting controls are reserved only while processing a speech snapshot.
const PIPE: char = '\x01';
const BRACKET: char = '\x02';

fn prepare(answer: &str, complete: bool) -> Cow<'_, str> {
    if !answer.contains(['|', '[', PIPE, BRACKET]) {
        return Cow::Borrowed(answer);
    }
    let mut out = String::with_capacity(answer.len());
    let mut lines = answer.split_inclusive('\n').peekable();
    let mut table = false;
    let mut code = false;
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        let fence = trimmed.starts_with("```");
        if fence || code || trimmed.starts_with("::") {
            code ^= fence;
            table = false;
            out.push_str(line);
            continue;
        }
        let partial = !complete && !line.ends_with('\n');
        let pipes = line.matches('|').take(2).count();
        if table {
            if pipes > 0 {
                continue;
            }
            if partial && line.chars().take(LONGEST).count() < LONGEST {
                break;
            }
            table = false;
        }
        // Only the next line can confirm a header. Never feed a whole
        // unconfirmed run of pipe rows to Moonkit's table formatter.
        if pipes > 0 && line.chars().take(LONGEST).count() < LONGEST {
            let next = lines.peek().copied().unwrap_or_default();
            let possible = next.chars().nth(LONGEST).is_none()
                && next
                    .trim()
                    .chars()
                    .all(|c| matches!(c, '-' | ':' | '|' | '+' | ' ' | '\t'));
            if possible
                && !complete
                && !next.ends_with('\n')
                && (!partial || pipes == 2 || trimmed.starts_with('|'))
            {
                break;
            }
            if possible
                && next.contains('-')
                && moonkit_voice::remove_tables(&format!("{line}{next}")).is_empty()
            {
                lines.next();
                table = true;
                continue;
            }
        }
        prose(line, &mut out);
    }
    Cow::Owned(out)
}

// Allow a label to span a normal cut, but never wait indefinitely for ']'.
const MAX_PENDING_LABEL: usize = 2 * LONGEST;

fn prose(line: &str, out: &mut String) {
    let mut inline = false;
    let mut escaped = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            PIPE | BRACKET => out.push(' '),
            '|' => out.push(PIPE),
            '`' if !escaped => {
                inline = !inline;
                out.push(c);
            }
            '[' => {
                // Bound speculation about a still-arriving label. If a long
                // label later gets a target, keep its offsets and omit the URL.
                let tail = chars.as_str();
                let end = tail.find(['[', ']']).unwrap_or(tail.len());
                let (label, suffix) = tail.split_at(end);
                if (escaped || inline || suffix.starts_with('[')) && !suffix.starts_with("](") {
                    out.push(BRACKET);
                } else if label.chars().nth(MAX_PENDING_LABEL).is_none() {
                    out.push(c);
                } else if let Some(target) = suffix.strip_prefix("](") {
                    out.push(' ');
                    out.push_str(label);
                    if let Some((_, rest)) = target.split_once(')') {
                        chars = rest.chars();
                    } else {
                        if line.ends_with('\n') {
                            out.push('\n');
                        }
                        break;
                    }
                } else {
                    out.push(BRACKET);
                }
            }
            _ => out.push(c),
        }
        escaped = c == '\\' && !escaped;
    }
}

// Moonkit accepts even incomplete button targets. Hide invalid directives
// without shifting the character offsets used across streaming snapshots.
fn checked_buttons(answer: &str) -> Cow<'_, str> {
    let mut checked = Cow::Borrowed(answer);
    if !answer.contains("::button[") {
        return checked;
    }
    let mut offset = 0;
    for line in answer.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("::button[")
            && sheprd_chat_protocol::action_button::button_line(line.trim_end_matches('\n'))
                .is_none()
        {
            let start = offset + line.len() - trimmed.len();
            checked
                .to_mut()
                .replace_range(start..start + "::button".len(), "::hidden");
        }
        offset += line.len();
    }
    checked
}

#[cfg(test)]
mod tests {
    use crate::voice::chunks::{LINK_WORDS, MAX_SPEECH_BYTES, SpeechChunks, checked_buttons};
    use moonkit_voice::{GATHER, LONGEST};

    fn speakable(text: &str) -> String {
        moonkit_voice::speakable_with(&checked_buttons(text), LINK_WORDS)
    }

    #[test]
    fn only_complete_chat_buttons_are_spoken() {
        let mut chunks = SpeechChunks::default();
        let text = "::button[Broken](bad url)\n::button[Partial](https://a";
        assert!(chunks.next(text).is_empty());
        assert_eq!(chunks.finish(&format!("{text})")), ["Partial"]);
        assert_eq!(speakable("    ::button[Indented](url)"), "");
    }

    #[test]
    fn the_first_sentence_goes_as_soon_as_it_ends() {
        let mut chunks = SpeechChunks::default();
        assert_eq!(chunks.next("Almost. Lint"), ["Almost."]);
        // The sentence may not be over at the end of the text.
        assert!(chunks.next("Almost. Lint passed").is_empty());
        assert_eq!(chunks.finish("Almost. Lint passed"), ["Lint passed"]);
    }

    #[test]
    fn a_button_line_is_never_cut_at_its_labels_sentence_end() {
        let reply = "::button[Yes! Open it](https://x.test)";
        let mut chunks = SpeechChunks::default();
        assert!(chunks.next(reply).is_empty());
        assert_eq!(chunks.finish(reply), ["Yes! Open it"]);
        let reply = "Done. ::not a cut\n::button[Yes! Open it](https://x.test)\nNext. More";
        let mut chunks = SpeechChunks::default();
        let mut pieces = chunks.next(reply);
        pieces.extend(chunks.finish(reply));
        assert_eq!(pieces.concat().matches("Open it").count(), 1, "{pieces:?}");
        assert!(!pieces.concat().contains("]("), "{pieces:?}");
    }

    #[test]
    fn later_pieces_gather_sentences_up_to_a_paragraph() {
        let mut chunks = SpeechChunks::default();
        let first = "Yes. ".to_owned();
        assert_eq!(chunks.next(&first), ["Yes."]);
        let short = first + "One thing. Two things. ";
        assert!(chunks.next(&short).is_empty());
        let paragraph = short + "Three.\n\nNext part";
        assert_eq!(chunks.next(&paragraph), ["One thing. Two things. Three."]);
        let long = paragraph + &" word word word.".repeat(20) + " ";
        let pieces = chunks.next(&long);
        assert_eq!(pieces.len(), 1);
        assert!(pieces[0].starts_with("Next part word"));
        assert!(pieces[0].chars().count() >= GATHER);
    }

    #[test]
    fn numbers_and_versions_are_not_sentence_ends() {
        let mut chunks = SpeechChunks::default();
        assert!(chunks.next("Version 1.2 is out").is_empty());
        assert_eq!(
            chunks.next("Version 1.2 is out. Then"),
            ["Version 1.2 is out."]
        );
    }

    #[test]
    fn a_run_on_is_cut_at_a_space() {
        let mut chunks = SpeechChunks::default();
        let _ = chunks.next("Hi. ");
        let pieces = chunks.next(&("Hi. ".to_owned() + &"word ".repeat(200)));
        assert!(!pieces.is_empty());
        assert!(
            pieces
                .iter()
                .all(|p| p.chars().count() <= LONGEST + 1 && !p.ends_with("wor"))
        );
    }

    #[test]
    fn markdown_reads_as_words() {
        assert_eq!(
            speakable("## Done\n- **Lint** passed, see [the PR](https://x.y/1)."),
            "Done Lint passed, see the PR."
        );
        assert_eq!(
            speakable("Run this:\n```sh\nrm -rf x\n```\nThen `just ci`."),
            "Run this: Then just ci."
        );
        assert_eq!(speakable("Tests :big[pass].\n::confetti"), "Tests pass.");
        assert_eq!(
            speakable("Tests pass.\n::next Commit and open a PR"),
            "Tests pass."
        );
        assert_eq!(
            speakable("Ready.\n::button[Install with OTA](https://x.y/ota)"),
            "Ready. Install with OTA"
        );
        assert_eq!(speakable("1. First\n2. Second"), "First Second");
        assert_eq!(
            speakable("Open https://example.com/a now."),
            "Open the link in the chat now."
        );
        assert_eq!(speakable("```\ncode only\n```"), "");
        assert_eq!(speakable("It *is* _really_ fine."), "It is really fine.");
        assert_eq!(
            speakable("Summary:\n| Name | Status |\n| --- | --- |\n| CI | Pass |\nAll green."),
            "Summary: All green."
        );
    }

    #[test]
    fn replaced_text_starts_from_where_it_stands() {
        let mut chunks = SpeechChunks::default();
        assert_eq!(
            chunks.next("A long first sentence here. "),
            ["A long first sentence here."]
        );
        // Shorter text than was taken: nothing is said twice or lost.
        assert!(chunks.next("Short").is_empty());
        assert!(chunks.finish("Short").is_empty());
    }

    #[test]
    fn a_code_block_cut_at_a_blank_line_stays_unread() {
        let mut chunks = SpeechChunks::default();
        let answer = "Here is the fix. Read it in the chat.\n\n```swift\nlet a = 1.\n\nlet b = 2. \n```\n\nIt passes the tests. ";
        let mut pieces = chunks.next(answer);
        pieces.extend(chunks.finish(&(answer.to_owned() + "Done.")));
        let spoken = pieces.join(" ");
        assert!(!spoken.contains("let"));
        assert!(spoken.contains("Read it in the chat."));
        assert!(spoken.contains("It passes the tests."));
        assert!(spoken.ends_with("Done."));
    }

    #[test]
    fn long_and_streamed_tables_stay_unread_across_chunks() {
        let mut answer = String::from("Intro sentence.\n| Item | Notes |\n| --- | --- |\n");
        for row in 1..=25 {
            answer.push_str(&format!(
                "| Row {row} | First sentence. Second sentence! Still in cell {row}? |\n"
            ));
        }
        answer.push_str("All green.");
        assert!(answer.chars().count() > LONGEST * 2);

        // Streamed whole through SpeechChunks.
        let mut chunks = SpeechChunks::default();
        let mut pieces = chunks.next(&answer);
        pieces.extend(chunks.finish(&answer));
        assert_eq!(pieces, ["Intro sentence.", "All green."]);

        // Streamed incrementally a character at a time.
        let mut streamed = SpeechChunks::default();
        let mut streamed_pieces = Vec::new();
        let mut so_far = String::new();
        for ch in answer.chars() {
            so_far.push(ch);
            streamed_pieces.extend(streamed.next(&so_far));
        }
        streamed_pieces.extend(streamed.finish(&so_far));
        assert_eq!(streamed_pieces, ["Intro sentence.", "All green."]);
    }

    #[test]
    fn piped_prose_and_run_on_piped_lines_still_stream() {
        let mut chunks = SpeechChunks::default();
        assert_eq!(chunks.next("Use a | b. Next sentence. "), ["Use a | b."]);
        assert_eq!(
            chunks.finish("Use a | b. Next sentence. "),
            ["Next sentence."]
        );

        let mut chunks = SpeechChunks::default();
        let long_piped = format!("| {}", "word ".repeat(200));
        let pieces = chunks.next(&long_piped);
        assert!(!pieces.is_empty());
        assert!(
            pieces
                .iter()
                .all(|piece| piece.chars().count() <= LONGEST + 1)
        );
    }

    #[test]
    fn pipe_lines_without_a_separator_stream_in_bounded_pieces() {
        let answer = "| line\n".repeat(12_000);
        let mut chunks = SpeechChunks::default();
        let mut pieces = chunks.next(&answer);
        assert!(pieces.len() > 100);
        pieces.extend(chunks.finish(&answer));
        assert!(pieces.iter().all(|p| p.chars().count() <= LONGEST + 1));
        assert_eq!(pieces.join(" "), "| line ".repeat(12_000).trim());
    }

    fn streamed(answer: &str) -> Vec<String> {
        let mut chunks = SpeechChunks::default();
        let mut pieces = Vec::new();
        for (end, _) in answer.char_indices() {
            pieces.extend(chunks.next(&answer[..end]));
        }
        pieces.extend(chunks.finish(answer));
        pieces
    }

    #[test]
    fn punctuated_table_headers_wait_for_the_separator() {
        for header in ["Item | Cost | Notes.", "| Item | Cost | Notes. |"] {
            let answer = format!("{header}\n---|---|---\nA | B | C\n\nDone.");
            assert_eq!(streamed(&answer), ["Done."]);
            assert_eq!(SpeechChunks::default().finish(&answer), ["Done."]);
        }
        assert_eq!(
            streamed("Item | Cost | Notes.\nNo table."),
            ["Item | Cost | Notes.", "No table."]
        );
    }

    #[test]
    fn literal_brackets_do_not_hold_up_speech() {
        for text in [
            "Type `[` now. Then select a file.",
            r"Type \[ now. Then select a file.",
        ] {
            let mut chunks = SpeechChunks::default();
            assert_eq!(chunks.next(text).len(), 1);
            assert_eq!(chunks.finish(text), ["Then select a file."]);
        }
        let answer = format!("[{}", "word ".repeat(1700));
        let mut chunks = SpeechChunks::default();
        let mut pieces = chunks.next(&answer);
        assert!(!pieces.is_empty());
        pieces.extend(chunks.finish(&answer));
        assert!(pieces.iter().all(|p| p.len() <= MAX_SPEECH_BYTES));
        assert_eq!(pieces.join(" "), answer.trim());
    }

    #[test]
    fn provider_limit_preserves_multibyte_text_and_prefers_word_boundaries() {
        let mut pieces = Vec::new();
        let word = "界".repeat(3000);
        crate::voice::chunks::push_bounded(&mut pieces, format!("Hello {word}"));
        assert_eq!(pieces[0], "Hello");
        assert_eq!(pieces[1..].concat(), word);
        assert!(
            pieces
                .iter()
                .all(|p| !p.is_empty() && p.len() <= MAX_SPEECH_BYTES)
        );
    }

    #[test]
    fn long_links_keep_the_label_and_never_speak_the_target() {
        let label = "東京".repeat(1500);
        let answer = format!("[{label}](private/file). Next.");
        let mut chunks = SpeechChunks::default();
        let mut pieces = chunks.next(&answer);
        pieces.extend(chunks.finish(&answer));
        assert!(pieces.iter().all(|p| p.len() <= MAX_SPEECH_BYTES));
        assert_eq!(pieces.concat().replace(' ', ""), format!("{label}.Next."));

        let mut chunks = SpeechChunks::default();
        let mut pieces = chunks.next(&format!("[{label}"));
        pieces.extend(chunks.next(&format!("[{label}](private/")));
        pieces.extend(chunks.finish(&answer));
        let spoken = pieces.concat();
        assert_eq!(spoken.matches("東京").count(), 1500);
        assert!(!spoken.contains("private"), "link target was read");
        assert_eq!(
            streamed("Read [One. Two](private/file). Done."),
            ["Read One. Two.", "Done."]
        );
    }
}
