import Foundation

/// A temporary chat that looks for what a search missed: what it is asked,
/// where it runs, and the list of everything this phone knows, across
/// computers the agent may not reach itself.
public enum AgentFind {
    /// The most characters of the search its title and prompt keep.
    static let titleLength = 40
    static let promptLength = 120
    /// What `places` may hold: lines, bytes, and characters in one field.
    static let maxLines = 400
    static let maxBytes = 48 * 1024
    static let fieldLength = 120

    /// `query` on one line, or nil when there is nothing to find.
    private static func words(_ query: String, limit: Int) -> String? {
        let line = NewWorkspaceRequest.plain(query)
        return line.isEmpty ? nil : NewWorkspaceRequest.clipped(line, to: limit)
    }

    /// Whether `query` says anything to look for.
    public static func canFind(_ query: String) -> Bool {
        words(query, limit: promptLength) != nil
    }

    /// The first prompt, as every client words it.
    public static func prompt(for query: String) -> String {
        "Find “\(words(query, limit: promptLength) ?? "")”. I searched Sheprd and nothing matched."
    }

    /// The background creation that starts it, in the computer's `home`.
    public static func request(
        for query: String, home: String, agent: String, start: ChatStart?, places: [Place]
    ) -> NewWorkspaceRequest {
        NewWorkspaceRequest(
            cwd: home, agent: agent, prompt: prompt(for: query), start: start,
            title: "Find: \(words(query, limit: titleLength) ?? "")",
            separate: true, find: .init(places: list(places))
        )
    }

    /// The computer it runs on: the one the lists are filtered to, else the
    /// one the last workspace was made on, else the first, all of them
    /// among `connected`; nil when none is.
    public static func computer(filteredTo shown: Set<String>, last: String?, connected: [String]) -> String? {
        let filtered = shown.count == 1 ? shown.first : nil
        return [filtered, last].lazy.compactMap { $0 }.first { connected.contains($0) } ?? connected.first
    }

    /// Something a search could have found, and the link that opens it.
    public struct Place: Hashable, Sendable {
        public enum Screen: Hashable, Sendable {
            case chat(pane: String)
            case term(pane: String)
            case workspace(String)
        }

        public var title: String
        public var space: String
        public var branch: String?
        public var pullRequest: UInt64?
        public var pullRequestTitle: String?
        public var computer: String
        public var status: Home.AgentStatus
        public var screen: Screen
        public var on: Fingerprint

        public init(
            title: String = "", space: String, branch: String? = nil, pullRequest: UInt64? = nil, pullRequestTitle: String? = nil,
            computer: String, status: Home.AgentStatus = .unknown, screen: Screen, on: Fingerprint
        ) {
            self.title = title
            self.space = space
            self.branch = branch
            self.pullRequest = pullRequest
            self.pullRequestTitle = pullRequestTitle
            self.computer = computer
            self.status = status
            self.screen = screen
            self.on = on
        }

        /// `- TITLE · space LABEL · branch BRANCH · PR #12 TITLE · COMPUTER ·
        /// working · LINK`, without what is empty.
        var line: String {
            let state: String? = switch status {
            case .blocked: "needs you"
            case .working: "working"
            case .done: "done"
            case .idle: "idle"
            case .unknown: nil
            }
            let fields = [
                field(title), field(space, after: "space "), field(branch, after: "branch "),
                pullRequest.flatMap { field("#\($0) \(pullRequestTitle ?? "")", after: "PR ") },
                field(computer), state, link,
            ]
            return "- " + fields.compactMap { $0 }.joined(separator: " · ")
        }

        private func field(_ text: String?, after label: String = "") -> String? {
            let plain = NewWorkspaceRequest.plain(text ?? "")
            return plain.isEmpty ? nil : NewWorkspaceRequest.clipped(label + plain, to: AgentFind.fieldLength)
        }

        private var link: String {
            let (kind, id) = switch screen {
            case let .chat(pane): ("chat", pane)
            case let .term(pane): ("term", pane)
            case let .workspace(id): ("workspace", id)
            }
            return "\(ScreenLink.scheme)://\(kind)/\(ChatLink.pathSegment(id))?on=\(on.hex.prefix(ScreenLink.shortestComputer))"
        }
    }

    /// `places` a line each, the first ones first, as many whole lines as fit.
    static func list(_ places: [Place]) -> String {
        var lines: [String] = []
        var bytes = 0
        for place in places.prefix(maxLines) {
            let line = place.line
            bytes += line.utf8.count + 1
            guard bytes <= maxBytes else { break }
            lines.append(line)
        }
        return lines.joined(separator: "\n")
    }
}
