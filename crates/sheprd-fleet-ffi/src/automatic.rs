//! The news in a prompt Sheprd itself wrote, read by the desktop's own
//! reader so a phone never shows one as the person's words.

use serde_json::{Value, json};
use sheprd_chat_protocol::{Automatic, Digest};

/// `{"update": {"kind", "headline", "digest", "news": [{"subject", "url",
/// "items"}]}}`, `digest` in [`Digest`]'s wire form, with a `null` update for any other text. The answer itself is always an
/// object, which Swift's bridge needs.
pub(crate) fn read(text: &str) -> Value {
    let Some(kind) = Automatic::of(text) else {
        return json!({ "update": Value::Null });
    };
    let news: Vec<Value> = Automatic::news(text)
        .into_iter()
        .map(|news| json!({ "subject": news.subject, "url": news.url, "items": news.items }))
        .collect();
    json!({ "update": {
        "kind": match kind {
            Automatic::PullRequests => "pull_requests",
            Automatic::Workers => "workers",
            Automatic::Cpu => "cpu",
            Automatic::Move => "move",
        },
        "headline": Automatic::headline(text),
        "digest": Digest::of(text),
        "news": news,
    } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_reads_as_its_news_and_other_text_as_null() {
        let update = format!(
            "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check failed.",
            Automatic::PullRequests.header()
        );
        assert_eq!(
            read(&update),
            json!({ "update": {
                "kind": "pull_requests",
                "headline": "#7: A check failed",
                "digest": {
                    "kind": "pull_requests",
                    "mark": "failed",
                    "text": "#7 \u{b7} A check failed",
                },
                "news": [{
                    "subject": "acme/app#7",
                    "url": "https://github.com/acme/app/pull/7",
                    "items": ["A check failed"],
                }],
            } })
        );
        assert_eq!(read("Fix the parser"), json!({ "update": null }));
    }

    #[test]
    fn a_cpu_update_reads_as_its_own_kind() {
        let news =
            "CPU load is now 31%, averaged over 30 seconds: below the 40% this chat waited for";
        assert_eq!(
            read(&format!("{}\n\n{news}.", Automatic::Cpu.header())),
            json!({ "update": {
                "kind": "cpu",
                "headline": news,
                "digest": { "kind": "cpu", "mark": "note", "text": news },
                "news": [{ "subject": news, "url": null, "items": [] }],
            } })
        );
    }
}
