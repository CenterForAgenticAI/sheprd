//! Which indexed user messages a person typed. Agents also record, as user
//! messages, what tools and hooks sent them: task notifications, command
//! output, a compacted conversation's summary, automated reviews. Those are
//! not prompts. One message can be indexed as several blocks with the same
//! time: Sheprd's note (`<sheprd device="…">…</sheprd>`, naming the device
//! the prompt came from), the text, context Sheprd added, attached files.
//! [`prompt`] reads a message's blocks together.

/// A prompt a person sent.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Prompt<'a> {
    /// The device Sheprd's note named: `desktop`, `phone_app`, `terminal`.
    pub device: Option<&'a str>,
    /// Words the person wrote, without Sheprd's note or attachments. Zero
    /// when the note filled the indexed text.
    pub words: usize,
    /// Whether an image came with it.
    pub image: bool,
}

impl Prompt<'_> {
    pub fn from_phone(&self) -> bool {
        self.device == Some("phone_app")
    }
}

/// Starts of blocks agents record as the user's that no person typed, or
/// that are no prompt: slash commands and their output.
const MACHINE: &[&str] = &[
    "<task-notification>",
    "<system-reminder>",
    "<command-",
    "<local-command-",
    "<bash-stdout>",
    "<bash-stderr>",
    "<user_instructions>",
    "<environment_context>",
    "<user-prompt-submit-hook>",
    "[Request interrupted",
    "[Context from Sheprd",
    "Caveat: The messages below",
    "This session is being continued from a previous conversation",
    "Review this change for security vulnerabilities",
    "You previously flagged these candidate vulnerabilities",
];

const NOTE: &str = "<sheprd";
const NOTE_END: &str = "</sheprd>";
const FILE: &str = "<file ";
const IMAGES: &[&str] = &[".png", ".jpg", ".jpeg", ".gif", ".webp", ".heic"];

/// The prompt in one message's blocks, or `None` when no person typed it.
pub fn prompt<'a>(blocks: impl IntoIterator<Item = &'a str>) -> Option<Prompt<'a>> {
    let mut prompt = Prompt::default();
    let mut typed = false;
    for block in blocks {
        let block = block.trim_start();
        if block.is_empty() || MACHINE.iter().any(|start| block.starts_with(start)) {
            continue;
        }
        if let Some(rest) = block.strip_prefix(FILE) {
            let path = attribute(rest, "path")
                .unwrap_or_default()
                .to_ascii_lowercase();
            prompt.image |= IMAGES.iter().any(|extension| path.ends_with(extension));
            continue;
        }
        let body = match block.strip_prefix(NOTE) {
            Some(rest) if rest.starts_with([' ', '>']) => {
                let open = rest.split('>').next().unwrap_or_default();
                prompt.device = prompt.device.or(attribute(open, "device"));
                block
                    .find(NOTE_END)
                    .map_or("", |end| &block[end + NOTE_END.len()..])
            }
            _ => block,
        };
        typed = true;
        prompt.words += body.split_whitespace().count();
        prompt.image |= body.contains("[Image #") || body.contains("[Image:");
    }
    typed.then_some(prompt)
}

/// `name="value"` in a tag's attributes.
fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = format!(" {attributes}").find(&key)? + key.len() - 1;
    let value = attributes.get(start..)?;
    value.find('"').map(|end| &value[..end])
}
