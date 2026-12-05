//! Text for cards: transcript text made plain, escaped for SVG, and wrapped
//! to a width. SVG text does not wrap, so lines are broken here, by widths
//! estimated per character for the system sans and mono faces; the estimate
//! leans wide so a line never runs past its box.

/// The most of one message a card looks at.
const MAX_SOURCE: usize = 2000;

/// `markdown` as one line of plain text: no markup characters at the start
/// of lines, no emphasis or code marks, no control characters, and runs of
/// whitespace collapsed.
pub(super) fn plain(markdown: &str) -> String {
    let mut out = String::new();
    for line in markdown.lines().take(64) {
        let line = line
            .trim_start()
            .trim_start_matches(['#', '>'])
            .trim_start();
        let line = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line);
        if line.starts_with("```") {
            continue;
        }
        for c in line.chars() {
            if out.len() >= MAX_SOURCE {
                break;
            }
            match c {
                '*' | '_' | '`' => {}
                c if c.is_control() || c.is_whitespace() => {
                    if !out.ends_with(' ') && !out.is_empty() {
                        out.push(' ');
                    }
                }
                c => out.push(c),
            }
        }
        if !out.ends_with(' ') && !out.is_empty() {
            out.push(' ');
        }
    }
    out.trim_end().to_owned()
}

/// `text` safe inside an SVG text node or attribute.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A face cards draw with: proportional or fixed width, regular or bold.
#[derive(Clone, Copy, Debug)]
pub(super) struct Face {
    pub(super) size: f32,
    pub(super) mono: bool,
    pub(super) bold: bool,
}

impl Face {
    pub(super) const fn sans(size: f32) -> Self {
        Self {
            size,
            mono: false,
            bold: false,
        }
    }

    pub(super) const fn bold(size: f32) -> Self {
        Self {
            size,
            mono: false,
            bold: true,
        }
    }

    pub(super) const fn mono(size: f32) -> Self {
        Self {
            size,
            mono: true,
            bold: false,
        }
    }

    /// An estimate of how wide `text` is, in pixels.
    pub(super) fn width(&self, text: &str) -> f32 {
        let ems: f32 = text.chars().map(|c| self.advance(c)).sum();
        ems * self.size
    }

    fn advance(&self, c: char) -> f32 {
        if wide(c) {
            return 1.0;
        }
        if self.mono {
            return 0.61;
        }
        let em = match c {
            ' ' => 0.28,
            'i' | 'l' | 'j' | 'I' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.27,
            'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '/' | '-' => 0.36,
            'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.86,
            'A'..='Z' | '0'..='9' | '#' | '&' => 0.66,
            c if c.is_ascii() => 0.56,
            _ => 0.62,
        };
        if self.bold { em * 1.07 } else { em }
    }
}

/// Characters that take a full em: CJK, kana, Hangul, and emoji.
fn wide(c: char) -> bool {
    matches!(u32::from(c),
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3040..=0xA4CF | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0x1F300..=0x1FAFF)
}

/// `text` broken into at most `lines` lines no wider than `width`; the last
/// ends with an ellipsis when the text does not fit. Words wider than a
/// line are broken between characters.
pub(super) fn wrap(text: &str, face: Face, width: f32, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut overflow = false;
    'words: for word in text.split(' ').filter(|word| !word.is_empty()) {
        let candidate = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if face.width(&candidate) <= width {
            line = candidate;
            continue;
        }
        if !line.is_empty() {
            out.push(std::mem::take(&mut line));
            if out.len() == lines {
                overflow = true;
                break;
            }
        }
        for c in word.chars() {
            line.push(c);
            if face.width(&line) > width {
                line.pop();
                out.push(std::mem::take(&mut line));
                if out.len() == lines {
                    overflow = true;
                    break 'words;
                }
                line.push(c);
            }
        }
    }
    if !overflow && !line.is_empty() {
        if out.len() == lines {
            overflow = true;
        } else {
            out.push(line);
        }
    }
    if overflow && let Some(last) = out.last_mut() {
        while !last.is_empty() && face.width(&format!("{last}…")) > width {
            last.pop();
        }
        let trimmed = last.trim_end().to_owned();
        *last = format!("{trimmed}…");
    }
    out
}
