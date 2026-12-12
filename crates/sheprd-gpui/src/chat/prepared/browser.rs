//! A browser completion is a standalone agent line with one quoted title.

pub(super) fn completed_title(line: &str) -> Option<String> {
    let quoted = line
        .trim_end()
        .strip_prefix("::browser-complete{title=")?
        .strip_suffix('}')?;
    let title: String = serde_json::from_str(quoted).ok()?;
    let title = crate::notifications::safe_text(title.trim(), super::TOOL_HEADER);
    (!title.trim().is_empty()).then_some(title)
}
