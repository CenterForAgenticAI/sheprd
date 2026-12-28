//! The made-up transcript entries the chat preview shows: finished
//! exchanges, a turn of tool calls with their output, and sample texts.

use sheprd_chat_protocol::{Entry, EntryId, EntryKind};

pub(super) const MATH: &str = r#"## Weighted estimation // i18n: data

Compare prose x + y = 12 with inline math $x + y = 12$: both should read at the same size.

For each event, the weight is $w_i = \frac{p_i}{1-p_i}$ and the yield is $N = \sum_{i=1}^{n} w_i$.

\[
\hat x_{\rm norm}
=
\frac{c_3}{1.25}
-\tanh(p_2-0.2).
\]

\[
\sigma_N = \sqrt{\sum_{i=1}^{n} w_i^2}
\]

| Region | Events | Predicted yield |
|:--|--:|--:|
| Control | 2,000 | $N_C = 134.2$ |
| Validation | 1,250 | $N_V = 82.6$ |

**The estimate uses the same weights throughout.** Inline math follows the text baseline and display equations have their own row.

```python
weights = probability / (1 - probability)
yield_estimate = weights.sum()
uncertainty = (weights ** 2).sum() ** 0.5
```
"#;
pub(super) const DIAGRAM: &str = "## How a turn runs\n\nEach prompt loops through tools until the agent can answer:\n\n```mermaid\nflowchart LR\n  A[User prompt] --> B{Needs tools?}\n  B -->|yes| C[Run tool]\n  C --> D[Read result]\n  D --> B\n  B -->|no| E[Answer]\n```\n\nThe chat and the daemon talk like this:\n\n```mermaid\nsequenceDiagram\n  participant S as Sheprd\n  participant H as herdr-acp\n  participant A as Agent\n  S->>H: prompt\n  H->>A: session/prompt\n  A-->>H: updates\n  H-->>S: transcript changes\n```\n\nAnd the crates, as Graphviz:\n\n```dot\ndigraph {\n  rankdir=LR\n  gpui -> client -> protocol\n  gpui -> diagram\n}\n```\n"; // i18n: data
pub(super) const CODE: &str = "## Code keeps its structure\n\nInline `left\tright` retains separation. The tab-indented block scrolls horizontally.\n\n```rust\nfn main() {\n\tlet α = \"a deliberately long source line that extends beyond the narrow reading column while keeping its original indentation, Unicode, and copied content intact\";\n\tprintln!(\"{α}\");\n\n\t// A blank source line keeps the same line height.\n}\n```\n\nThis indented Markdown image stays literal code:\n\n    ![example](https://example.org/plot.png)\n"; // i18n: data
pub(super) const USER: &str = "Check **four** with $x^2$, `inline code`, and a [reference](https://example.org).\n\n$$y=x+1$$\n\n```python\nprint(2 ** 2)\n```\n\n| Input | Result |\n|:--|--:|\n| 2 | 4 |"; // i18n: data
pub(super) const CONVERSATION: &str = r#"## A clearer conversation // i18n: data

Messages should be comfortable to read. Ordinary paragraphs, **important details**, and links should share the same typography, whether the answer contains an equation or just a few sentences.

### What changed

- **Readable text:** a proportional font with room between paragraphs.
- **Clear structure:** headings, lists, and code have distinct styles.
- **The same conversation:** the reply button opens your existing terminal.

You can choose a layout using the **Bubbles** button in the header. See the [feature guide](https://github.com/sheprd-labs/sheprd) for the upstream project.

> This is a synthetic preview. No agent is connected and no message will be sent.
"#;

/// Two finished exchanges before [`tool_entries`], for how a layout sets
/// what is no longer current.
pub(super) fn earlier_turns() -> Vec<Entry> {
    let user = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files: 0,
            note: None,
        },
    };
    let agent = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    };
    vec![
        user(
            1,
            "I can't drag and drop a screenshot on this field in agent mode, is it supposed to work?", // i18n: data
        ),
        agent(
            2,
            "Yes, it is supposed to work. The chat view is drawn over the terminal and blocks the mouse, so the terminal's drop handler never ran. The chat now takes the drop itself.", // i18n: data
        ),
        user(3, "Copy the screenshot and paste it does not work either."), // i18n: data
        agent(
            4,
            "The composer's paste only read text. A copied screenshot is now saved to a private file and attached, and copied Finder files attach instead of pasting their names.", // i18n: data
        ),
    ]
}

/// A turn that runs commands, reads and edits files, and fails a test
/// before it answers, for the way tool calls and their output read.
pub(super) fn tool_entries() -> Vec<Entry> {
    use sheprd_chat_protocol::{Tool, ToolContent, ToolKind, ToolStatus};
    let tool = |id, kind, status, title: &str, locations: &[&str], content| Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content,
            kind,
            locations: locations.iter().map(|path| (*path).to_owned()).collect(),
            parent: None,
            started_ms: None,
            status,
            title: title.into(),
        }),
    };
    let text = |text: &str| vec![ToolContent::Text { text: text.into() }];
    vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User { guest: None,
                text: "Why does the send button stay pink when the box is empty?".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "I'll check the composer's button state and run its tests.".into(), // i18n: data
            },
        },
        tool(
            3,
            ToolKind::Execute,
            ToolStatus::Completed,
            "`cargo test -p sheprd-gpui --bins chat::tests::stop`", // i18n: data
            &[],
            text("running 3 tests\ntest chat::tests::stop::the_send_button_stops_a_running_turn ... ok\ntest chat::tests::stop::a_written_prompt_turns_stop_back_into_send ... ok\ntest chat::tests::stop::send_stays_off_until_something_is_written ... FAILED\n\nfailures:\n    send button was Send, expected Off\n\ntest result: FAILED. 2 passed; 1 failed"), // i18n: data
        ),
        tool(
            4,
            ToolKind::Read,
            ToolStatus::Completed,
            "Read crates/sheprd-gpui/src/chat/view/composer.rs", // i18n: data
            &["crates/sheprd-gpui/src/chat/view/composer.rs:191"],
            text("let send = match chat.send {\n    SendButton::Stop => round(\"chat-stop\"),\n    SendButton::Send | SendButton::Off => round(\"chat-send\"),\n};"), // i18n: data
        ),
        tool(
            5,
            ToolKind::Edit,
            ToolStatus::Completed,
            "Edit crates/sheprd-gpui/src/chat/chats.rs", // i18n: data
            &["crates/sheprd-gpui/src/chat/chats.rs:172"],
            vec![ToolContent::Diff {
                new: "let drafted = !text.trim().is_empty();".into(), // i18n: data
                old: Some("let drafted = true;".into()), // i18n: data
                path: "crates/sheprd-gpui/src/chat/chats.rs".into(),
            }],
        ),
        tool(
            6,
            ToolKind::Execute,
            ToolStatus::Failed,
            "`just lint-linux`", // i18n: data
            &[],
            text("error: Docker is not running"), // i18n: data
        ),
        Entry {
            id: EntryId(7),
            kind: EntryKind::Agent {
                text: "Found it: the button counted the box as **written** even when it was empty, so `Send` stayed on. It now checks the text, and the stop test passes.\n\nThe Linux lint did not run because Docker is stopped; start it and run `just lint-linux` again.".into(), // i18n: data
            },
        },
    ]
}
