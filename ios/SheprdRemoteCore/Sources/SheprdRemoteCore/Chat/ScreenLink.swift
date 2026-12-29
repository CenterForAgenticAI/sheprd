import Foundation

/// A link an agent writes in its chat to a screen, so the person opens what
/// it made or found with a tap: `sheprd://chat/PANE` (an agent's chat, else
/// its terminal), `sheprd://term/PANE`, `sheprd://workspace/WORKSPACE`, or
/// `sheprd://changes/WORKSPACE`, with Herdr's ids. It opens on the computer
/// of the chat it is in, unless `?on=ID` names another paired one by the
/// start of its fingerprint; one that names no single paired computer
/// opens nothing, rather than a screen of the wrong computer.
/// It only shows a screen, as `sheprd phone open` does, and never acts.
public enum ScreenLink {
    public static let scheme = "sheprd"
    /// The fewest hex digits of a fingerprint `on` names a computer by.
    public static let shortestComputer = 16

    /// The screen `url` names; `nil` for any other URL or kind.
    public static func screen(_ url: URL) -> AgentScreen? {
        guard url.scheme?.lowercased() == scheme,
              let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              let kind = components.host?.lowercased()
        else { return nil }
        // One path segment: the id, as written (Herdr's ids keep their case).
        let segments = components.percentEncodedPath.split(separator: "/", omittingEmptySubsequences: true)
        guard segments.count == 1, let id = String(segments[0]).removingPercentEncoding, !id.isEmpty
        else { return nil }
        switch kind {
        case "chat": return .chat(pane: id)
        case "term": return .term(pane: id)
        case "workspace": return .workspace(id)
        case "changes": return .changes(workspace: id)
        default: return nil
        }
    }

    /// The device of the computer `url` opens on: `own`, the computer of
    /// the chat it is in, when it names none; `nil` when what it names is
    /// not exactly one of `computers`.
    public static func device(_ url: URL, own: String, among computers: [Computer]) -> String? {
        let named = (URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []).filter { $0.name == "on" }
        guard !named.isEmpty else { return own }
        guard named.count == 1, let start = named[0].value?.uppercased(), start.count >= shortestComputer else { return nil }
        let matching = computers.filter { $0.fingerprint.hex.hasPrefix(start) }
        return matching.count == 1 ? matching[0].device : nil
    }

    /// Whether `listed`, a pane id as the phone lists it, is the pane
    /// `named` that an agent wrote: the same id, or, for a herdr-core
    /// terminal the desktop and `sheprd chat list` call `core:ADDRESS`, the
    /// phone's `core:TAG-HEX`, its boot's tag then the address's bytes in
    /// hex (`control::favorites::core_pane`).
    public static func pane(_ listed: String, isNamed named: String) -> Bool {
        if listed == named { return true }
        let prefix = "core:"
        // Desktop uses core: for tmux tabs too; the phone names the backend.
        if listed.hasPrefix("tmux:"), named.hasPrefix("core:tmux-") {
            let id = String(named.dropFirst("core:tmux-".count))
            guard let uuid = UUID(uuidString: id), uuid.uuidString.lowercased() == id else { return false }
            return listed == "tmux:tmux-\(id)"
        }
        guard listed.hasPrefix(prefix) else { return false }
        // Older links use a bare core terminal address (t7), not core:t7.
        let address: Substring
        if named.hasPrefix(prefix) {
            address = named.dropFirst(prefix.count)
        } else {
            guard named.first == "t", named.count > 1,
                  named.dropFirst().allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) })
            else { return false }
            address = named[...]
        }
        guard !address.isEmpty, !address.contains("-") else { return false }
        let hex = address.utf8.map { String(format: "%02x", $0) }.joined()
        let rest = listed.dropFirst(prefix.count)
        guard let dash = rest.firstIndex(of: "-") else { return false }
        let tag = rest[..<dash]
        return tag.count == 8 && tag.allSatisfy(\.isHexDigit) && rest[rest.index(after: dash)...] == hex[...]
    }
}
