//! A Luau component an agent shows in its chat: an agent message holding
//! nothing but a fence, so clients that do not run one show its source.

/// The fence's language.
pub const FENCE: &str = "sheprd-luau";
/// Bytes of a component's source; a longer one stays code.
pub const MAX_SOURCE: usize = 32 * 1024;

/// The message that shows `source`, fenced past any run of backticks in it.
pub fn message(source: &str) -> String {
    let longest = source
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}{FENCE}\n{}\n{fence}", source.trim_end())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_fence_outgrows_backticks_in_the_source() {
        assert_eq!(super::message("a\n"), "```sheprd-luau\na\n```");
        assert_eq!(
            super::message("a = [[\n````\n]]"),
            "`````sheprd-luau\na = [[\n````\n]]\n`````"
        );
    }
}
