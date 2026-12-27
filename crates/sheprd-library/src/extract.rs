//! The links, files, and live pages an agent's message sends. A link inside
//! code is an example rather than something sent, unless it is all the code
//! span holds, which is how agents write a server's address.
use pulldown_cmark::{
    CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeStream,
};

use crate::model::{MAX_URL, line, mime_of};
use std::path::Path;

/// The most of each taken from one message.
const MAX_LINKS: usize = 32;
const MAX_FILES: usize = 8;
const MAX_PAGES: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Found {
    /// A local file linked in its own paragraph, which chats draw as a card.
    File {
        target: String,
        label: String,
    },
    Link {
        url: String,
        title: Option<String>,
    },
    /// A page in an `html` fence, which chats run in place.
    Page {
        title: Option<String>,
        html: String,
    },
}

/// What `text` sends, in order, each address and file once.
pub fn of_agent(text: &str) -> Vec<Found> {
    let mut state = State::default();
    for event in TextMergeStream::new(Parser::new_ext(text, Options::ENABLE_TABLES)) {
        state.event(event);
    }
    state.found
}

#[derive(Default)]
struct State {
    found: Vec<Found>,
    /// The open link's target and text.
    link: Option<(String, String)>,
    /// The open code block: whether it is a page, and its text.
    code: Option<(bool, String)>,
    /// Links in the open paragraph, and whether it holds anything else.
    paragraph: Option<(Vec<(String, String)>, bool)>,
    image: usize,
    /// The open picture's target and alt text, when it is a video.
    video: Option<(String, String)>,
}

impl State {
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let page = matches!(&kind, CodeBlockKind::Fenced(info)
                    if info.trim().eq_ignore_ascii_case("html"));
                self.code = Some((page, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((true, html)) = self.code.take() {
                    self.page(html);
                }
            }
            Event::Start(Tag::Paragraph) => self.paragraph = Some((Vec::new(), false)),
            Event::End(TagEnd::Paragraph) => {
                if let Some((links, false)) = self.paragraph.take()
                    && let [(target, label)] = links.as_slice()
                {
                    self.file(target, label);
                }
            }
            // A picture arrives as an entry of its own.
            // A video written as one is a file, drawn as a card.
            Event::Start(Tag::Image { dest_url, .. }) => {
                self.image += 1;
                if mime_of(Path::new(&*dest_url)).starts_with("video/") {
                    self.video = Some((dest_url.into_string(), String::new()));
                }
            }
            Event::End(TagEnd::Image) => {
                self.image = self.image.saturating_sub(1);
                if let Some(video) = self.video.take()
                    && let Some((links, _)) = &mut self.paragraph
                {
                    links.push(video);
                }
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) if link_type != LinkType::Email => {
                self.link = Some((dest_url.into_string(), String::new()));
            }
            Event::End(TagEnd::Link) => {
                if let Some((target, label)) = self.link.take() {
                    self.link(&target, Some(&label));
                    if let Some((links, _)) = &mut self.paragraph {
                        links.push((target, label));
                    }
                }
            }
            Event::Text(text) => self.text(&text, false),
            Event::Code(code) => self.text(&code, true),
            _ => {}
        }
    }

    fn text(&mut self, text: &str, code: bool) {
        if let Some((_, source)) = &mut self.code {
            source.push_str(text);
            return;
        }
        if let Some((_, label)) = &mut self.link {
            label.push_str(text);
            return;
        }
        if self.image > 0 {
            if let Some((_, label)) = &mut self.video {
                label.push_str(text);
            }
            return;
        }
        if !text.trim().is_empty()
            && let Some((_, other)) = &mut self.paragraph
        {
            *other = true;
        }
        if code {
            if !text.trim().contains(char::is_whitespace) {
                self.link(text.trim(), None);
            }
            return;
        }
        for address in bare(text) {
            self.link(address, None);
        }
    }

    fn link(&mut self, target: &str, label: Option<&str>) {
        let links = self.found.iter().filter(|found| match found {
            Found::Link { .. } => true,
            Found::File { .. } | Found::Page { .. } => false,
        });
        if links.count() >= MAX_LINKS {
            return;
        }
        let Some(url) = web(target) else {
            return;
        };
        let title = label
            .and_then(line)
            .filter(|label| label != target && web(label).as_deref() != Some(&url));
        // A later, named link names an earlier bare one.
        for found in &mut self.found {
            if let Found::Link {
                url: known,
                title: named,
            } = found
                && *known == url
            {
                if named.is_none() {
                    *named = title;
                }
                return;
            }
        }
        self.found.push(Found::Link { url, title });
    }

    fn file(&mut self, target: &str, label: &str) {
        let files = self
            .found
            .iter()
            .filter(|found| matches!(found, Found::File { .. }));
        if web(target).is_some() || files.count() >= MAX_FILES {
            return;
        }
        let found = Found::File {
            target: target.to_owned(),
            label: label.to_owned(),
        };
        if !self.found.contains(&found) {
            self.found.push(found);
        }
    }

    fn page(&mut self, html: String) {
        let pages = self
            .found
            .iter()
            .filter(|found| matches!(found, Found::Page { .. }));
        if html.trim().is_empty() || pages.count() >= MAX_PAGES {
            return;
        }
        let title = ["title", "h1", "h2"]
            .into_iter()
            .find_map(|tag| element(&html, tag));
        self.found.push(Found::Page { title, html });
    }
}

/// `target` as an address worth keeping: `http` or `https`, with a host and
/// without a user name or password.
pub fn web(target: &str) -> Option<String> {
    if target.len() > MAX_URL {
        return None;
    }
    let url = url::Url::parse(target).ok()?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|host| !host.is_empty())
        && url.username().is_empty()
        && url.password().is_none();
    (plain && url.as_str().len() <= MAX_URL).then(|| url.to_string())
}

/// The addresses written out in `text`, without the punctuation after them.
fn bare(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '|' | '`'))
        .filter_map(|word| {
            let start = word.find("https://").or_else(|| word.find("http://"))?;
            let mut address = &word[start..];
            loop {
                let last = address.chars().next_back()?;
                let unopened = |open: char, close: char| {
                    last == close && address.matches(close).count() > address.matches(open).count()
                };
                if matches!(
                    last,
                    '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_' | '…' | '’'
                ) || unopened('(', ')')
                    || unopened('[', ']')
                {
                    address = &address[..address.len() - last.len_utf8()];
                } else {
                    return Some(address);
                }
            }
        })
}

/// The text of the first `tag` in `html`, with its inner markup dropped.
fn element(html: &str, tag: &str) -> Option<String> {
    // Same length as `html`, so its offsets hold there.
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    let start = loop {
        let at = from + lower.get(from..)?.find(&format!("<{tag}"))?;
        let after = at + tag.len() + 1;
        match lower.as_bytes().get(after)? {
            b'>' => break after + 1,
            byte if byte.is_ascii_whitespace() => break after + lower[after..].find('>')? + 1,
            _ => from = after,
        }
    };
    let end = start + lower[start..].find(&format!("</{tag}"))?;
    let mut text = String::new();
    let mut inside = false;
    for ch in html[start..end].chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => text.push(ch),
            _ => {}
        }
    }
    let text = [
        ("&middot;", "·"),
        ("&ndash;", "–"),
        ("&mdash;", "—"),
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ]
    .into_iter()
    .fold(text, |text, (name, ch)| text.replace(name, ch));
    line(&text)
}
