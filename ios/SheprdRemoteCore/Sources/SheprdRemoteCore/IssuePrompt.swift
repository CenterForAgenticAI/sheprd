import Foundation

/// The first prompt a worktree made for a GitHub issue starts with: a
/// template the person can edit in Settings. It is kept in the text
/// shortcuts as a reserved entry (`shortcutID`), so it syncs with every
/// paired computer, the person's other devices, and Sheprd on the desktop
/// without a protocol of its own. The composer and the shortcut list never
/// show that entry.
public enum IssuePrompt {
    /// The reserved shortcut id that carries the template.
    public static let shortcutID = "sheprd-issue-prompt"
    /// The reserved shortcut's title, for a client that does not hide it.
    public static let shortcutTitle = "Issue worktree prompt"
    /// The template used while the list has no reserved entry.
    public static let defaultTemplate = "Work on GitHub issue #{number} in {repository}.\n{url}"

    /// The placeholders a template may use. Only the issue's number,
    /// repository, and `https` link: never its title or body, so untrusted
    /// issue prose cannot enter the agent's prompt.
    public static let numberPlaceholder = "{number}"
    public static let repositoryPlaceholder = "{repository}"
    public static let urlPlaceholder = "{url}"

    /// `template` with each placeholder replaced, in one pass so a value is
    /// never read as a placeholder itself, then trimmed of surrounding
    /// whitespace and newlines. `{url}` becomes `url` only when it is an
    /// `https` link with a host, and empty otherwise.
    public static func render(_ template: String, number: UInt64, repository: String, url: URL?) -> String {
        var link = ""
        if let url, url.scheme?.lowercased() == "https", url.host?.isEmpty == false {
            link = url.absoluteString
        }
        let values: [(token: String, value: String)] = [
            (numberPlaceholder, String(number)),
            (repositoryPlaceholder, repository),
            (urlPlaceholder, link),
        ]
        var out = ""
        var rest = Substring(template)
        while let open = rest.firstIndex(of: "{") {
            out += rest[..<open]
            let tail = rest[open...]
            if let match = values.first(where: { tail.hasPrefix($0.token) }) {
                out += match.value
                rest = tail.dropFirst(match.token.count)
            } else {
                out += "{"
                rest = tail.dropFirst()
            }
        }
        out += rest
        return out.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

extension TextShortcut {
    /// An entry the list carries for Sheprd itself, such as the issue
    /// prompt template, rather than for the composer: hidden from the
    /// menu and the shortcut settings, and never counted as used.
    public var isReserved: Bool { id == IssuePrompt.shortcutID }
}

extension TextShortcuts {
    /// The shortcuts the composer and the shortcut settings show.
    public var visible: [TextShortcut] { Self.visible(shortcuts) }

    /// `shortcuts` without reserved entries.
    public static func visible(_ shortcuts: [TextShortcut]) -> [TextShortcut] {
        shortcuts.filter { !$0.isReserved }
    }

    /// `edited`, a list built from the visible shortcuts, with the reserved
    /// entries of `all` kept, so editing, reordering, or deleting shortcuts
    /// never drops them.
    public static func keepingReserved(_ edited: [TextShortcut], from all: [TextShortcut]) -> [TextShortcut] {
        visible(edited) + all.filter(\.isReserved)
    }

    /// The issue prompt template the person set, or `nil` for the default.
    public var customIssuePrompt: String? { Self.customIssuePrompt(in: shortcuts) }

    /// The issue prompt template in use: the person's, else the default.
    public var issuePromptTemplate: String { Self.issuePromptTemplate(in: shortcuts) }

    public static func customIssuePrompt(in shortcuts: [TextShortcut]) -> String? {
        shortcuts.first(where: \.isReserved)?.text
    }

    public static func issuePromptTemplate(in shortcuts: [TextShortcut]) -> String {
        customIssuePrompt(in: shortcuts) ?? IssuePrompt.defaultTemplate
    }

    /// `shortcuts` with the issue prompt template set to `template`, in
    /// place of any earlier one. `nil`, blank text, or the default removes
    /// the reserved entry, so the default applies (and can change later).
    public static func settingIssuePrompt(_ template: String?, in shortcuts: [TextShortcut]) -> [TextShortcut] {
        guard let template,
              !template.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              template != IssuePrompt.defaultTemplate
        else { return visible(shortcuts) }
        let entry = TextShortcut(id: IssuePrompt.shortcutID, title: IssuePrompt.shortcutTitle, text: template)
        guard let index = shortcuts.firstIndex(where: \.isReserved) else { return shortcuts + [entry] }
        var next = shortcuts
        next[index] = entry
        return next
    }
}
