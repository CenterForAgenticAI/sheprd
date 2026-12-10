//! Turning what a chat says into items. The live chat and the import of
//! kept threads share this, so one conversation gives the same items, with
//! the same ids, whichever read it.
use std::path::{Path, PathBuf};

use base64::Engine as _;
use sheprd_chat_protocol::{Author as Sender, Image};

use crate::{
    Author, Content, Kind, New, Source, extract,
    extract::Found,
    model::{line, mime_of},
};

/// The chat items come from.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Chat {
    pub agent: String,
    pub cwd: PathBuf,
    pub pane: Option<String>,
    pub repository: Option<String>,
    pub session: String,
    pub title: String,
}

impl Chat {
    fn source(&self, entry: u64) -> Source {
        Source {
            agent: self.agent.clone(),
            chat: self.title.clone(),
            entry,
            pane: self.pane.clone(),
            repository: self.repository.clone(),
            session: self.session.clone(),
        }
    }

    /// A picture in the conversation. One the person sent has no caption,
    /// so the `prompt` it went with names it.
    pub fn picture(
        &self,
        author: Sender,
        image: &Image,
        caption: Option<&str>,
        prompt: Option<&str>,
        entry: u64,
        at: i64,
    ) -> Option<New> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&image.data)
            .ok()?;
        let (title, detail) = match caption {
            Some(caption) => {
                let (title, detail) = caption.split_once('\n').unwrap_or((caption, ""));
                (line(title), line(detail))
            }
            None => (prompt.and_then(words), None),
        };
        Some(New {
            kind: Kind::Media,
            author: match author {
                Sender::User => Author::User,
                Sender::Agent => Author::Agent,
            },
            at,
            title,
            detail,
            url: None,
            name: None,
            mime: Some(image.kind.mime().to_owned()),
            content: Content::Bytes(bytes),
            source: self.source(entry),
        })
    }

    /// A file sent by path: by the person with a prompt, or by the agent as
    /// a link in its own paragraph. `None` unless it is a file here now.
    pub fn file(
        &self,
        author: Author,
        path: &Path,
        label: Option<&str>,
        entry: u64,
        at: i64,
    ) -> Option<New> {
        if !path.is_file() {
            return None;
        }
        let name = path.file_name()?.to_str()?.to_owned();
        let mime = mime_of(path);
        let kind = match mime {
            _ if mime.starts_with("image/") || mime.starts_with("video/") => Kind::Media,
            "text/html" => Kind::Mockup,
            _ => Kind::File,
        };
        Some(New {
            kind,
            author,
            at,
            title: label.and_then(line).filter(|label| *label != name),
            detail: None,
            url: None,
            name: Some(name),
            mime: Some(mime.to_owned()),
            content: Content::File(path.to_owned()),
            source: self.source(entry),
        })
    }

    /// Everything an agent's whole message sends. `keep` refuses addresses
    /// that hold a secret.
    pub fn message(
        &self,
        text: &str,
        entry: u64,
        at: i64,
        keep: impl Fn(&str) -> bool,
    ) -> Vec<New> {
        extract::of_agent(text)
            .into_iter()
            .filter_map(|found| match found {
                Found::Link { url, title } => keep(&url).then(|| New {
                    kind: Kind::Link,
                    author: Author::Agent,
                    at,
                    title,
                    detail: None,
                    url: Some(url),
                    name: None,
                    mime: None,
                    content: Content::Address,
                    source: self.source(entry),
                }),
                Found::Page { title, html } => Some(New {
                    kind: Kind::Mockup,
                    author: Author::Agent,
                    at,
                    title,
                    detail: None,
                    url: None,
                    name: None,
                    mime: Some("text/html".to_owned()),
                    content: Content::Bytes(html.into_bytes()),
                    source: self.source(entry),
                }),
                Found::File { target, label } => {
                    let path = crate::local_target(&target, &self.cwd)?;
                    self.file(Author::Agent, &path, Some(&label), entry, at)
                }
            })
            .collect()
    }
}

/// The first line of a prompt the person typed, without the names of the
/// files that went with it.
pub fn words(prompt: &str) -> Option<String> {
    prompt
        .lines()
        .filter(|text| !text.starts_with(sheprd_chat_protocol::ATTACHED))
        .find_map(line)
}
