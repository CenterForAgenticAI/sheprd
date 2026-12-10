//! Owner guest preview and card projection for live and static shares.

use super::Policy;
use crate::{
    control::sharing::{
        CardImage, PreviewEntry, PreviewRole, ShareCard, ShareHistory, ShareMode, SharePreview,
    },
    sharing::{
        Content, Result, card,
        projection::{self, Projection},
    },
};
use base64::Engine as _;
use sheprd_chat_protocol::{EntryKind, ToolContent, Transcript, sharing::Update};

const MAX_PREVIEW_ENTRIES: usize = 32;
const MAX_PREVIEW_CHARS: usize = 240;

/// What a guest would see of `transcript` if it were shared now: the same
/// projection a share runs, with its boundary at the newest entry for
/// [`ShareHistory::FromNow`].
pub(crate) fn project(
    transcript: &Transcript,
    history: ShareHistory,
    include_tools: bool,
) -> Result<Transcript> {
    let boundary = match history {
        ShareHistory::All => None,
        ShareHistory::FromNow => transcript.last_entry_id(),
    };
    let content = Content {
        tools: include_tools,
    };
    let update = Projection::new().read(transcript, boundary, content, None, None)?;
    Ok(match update {
        Update::Snapshot { transcript, .. } => *transcript,
        _ => Transcript::default(),
    })
}

/// Everything a guest of a share starting now could see or page back to,
/// for its card.
fn card_view(transcript: &Transcript, history: ShareHistory, include_tools: bool) -> Transcript {
    let boundary = match history {
        ShareHistory::All => None,
        ShareHistory::FromNow => transcript.last_entry_id(),
    };
    projection::shared(
        transcript,
        boundary,
        Content {
            tools: include_tools,
        },
    )
}

/// Returns the transcript from which a preview card is drawn for `policy`:
/// live shares draw from the full shared history (since guests can page back),
/// whereas static snapshots draw strictly from the bounded `projected`
/// snapshot so the card never describes omitted messages.
pub(super) fn card_source(
    transcript: &Transcript,
    projected: &Transcript,
    policy: Policy,
) -> Transcript {
    match policy.mode {
        ShareMode::Live => card_view(transcript, policy.history, policy.include_tools),
        ShareMode::Static => projected.clone(),
    }
}

/// Runs the exact guest projection filter for the owner's preview dialog,
/// and draws the card the link would show through the same filter; the PNG
/// comes back beside the preview, for [`super::Service::approve`].
pub(crate) fn project_preview(
    transcript: &Transcript,
    policy: Policy,
    expires_ms: Option<u64>,
) -> Result<(SharePreview, Option<Vec<u8>>)> {
    let projected = match policy.mode {
        ShareMode::Live => project(transcript, policy.history, policy.include_tools)?,
        ShareMode::Static => projection::static_snapshot(
            transcript,
            Content {
                tools: policy.include_tools,
            },
        )?,
    };
    // Nothing to copy or draw when no image was asked for.
    let png = match policy.card {
        ShareCard::None => None,
        style => card::png(
            &card_source(transcript, &projected, policy),
            style,
            expires_ms,
        )
        .inspect_err(|error| tracing::debug!(%error, "shared-session card not drawn"))
        .ok()
        .flatten(),
    };
    let card = png.as_ref().map(|png| CardImage {
        png: base64::engine::general_purpose::STANDARD.encode(png),
        width: card::WIDTH,
        height: card::HEIGHT,
        token: String::new(),
    });
    let total_entries = projected.entries.len();
    let truncated = projected.truncated || total_entries > MAX_PREVIEW_ENTRIES;
    let start = total_entries.saturating_sub(MAX_PREVIEW_ENTRIES);
    let entries = projected.entries[start..]
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::User { text, .. } => Some(PreviewEntry {
                role: PreviewRole::User,
                text: excerpt(text, MAX_PREVIEW_CHARS),
            }),
            EntryKind::Agent { text } => Some(PreviewEntry {
                role: PreviewRole::Agent,
                text: excerpt(text, MAX_PREVIEW_CHARS),
            }),
            EntryKind::Tool(tool) => {
                let mut text = tool.title.clone();
                if let Some(ToolContent::Text { text: body }) = tool.content.first()
                    && !body.is_empty()
                {
                    if !text.is_empty() {
                        text.push_str(": ");
                    }
                    text.push_str(body);
                }
                Some(PreviewEntry {
                    role: PreviewRole::Tool,
                    text: excerpt(&text, MAX_PREVIEW_CHARS),
                })
            }
            _ => None,
        })
        .collect();
    Ok((
        SharePreview {
            entries,
            truncated,
            total_entries,
            card,
        },
        png,
    ))
}

fn excerpt(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let mut out = String::new();
    for (index, ch) in trimmed.chars().enumerate() {
        if index >= max_chars {
            out.push('…');
            break;
        }
        out.push(if ch == '\r' || ch == '\n' { ' ' } else { ch });
    }
    out
}
