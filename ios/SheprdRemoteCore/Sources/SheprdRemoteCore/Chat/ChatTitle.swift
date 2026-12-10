import Foundation

/// How a chat's title relates to its prompts.
public enum ChatTitle {
    /// Whether `title` only repeats the start of `prompt`, as the desktop
    /// names a chat after its latest prompt: the prompt's words on one line,
    /// cut with an ellipsis. A view showing both can then show the prompt alone.
    public static func repeats(_ title: String, prompt: String) -> Bool {
        let shown = words(title.trimmingCharacters(in: .whitespacesAndNewlines))
        let cut = shown.hasSuffix("\u{2026}") ? String(shown.dropLast()) : shown
        let head = cut.trimmingCharacters(in: .whitespaces)
        return !head.isEmpty && words(prompt).hasPrefix(head)
    }

    private static func words(_ text: String) -> String {
        text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }
}
