import Foundation

/// What the GitHub tab's Issues segment lists: open/closed states, optional
/// scope narrowing (all recent, assigned to me, or created by me), and
/// optional repository narrowing. Kept on the phone as JSON.
public struct IssueFilter: Hashable, Sendable, Codable {
    public enum State: String, CaseIterable, Hashable, Sendable, Codable, Identifiable {
        case open, closed

        public var id: Self { self }

        public init?(of issue: GitHubSearchIssue) {
            switch issue.state {
            case .open: self = .open
            case .closed: self = .closed
            case .unknown: return nil
            }
        }
    }

    /// Which issues to show: all recent issues by default, or narrowed to
    /// issues assigned to or created by the signed-in account.
    public enum Scope: String, CaseIterable, Hashable, Sendable, Codable, Identifiable {
        case all
        case assigned
        case created

        public var id: Self { self }
    }

    public static let openStates: Set<State> = [.open]

    /// Never empty: a filter with none lists open issues.
    public var states: Set<State> {
        didSet { if states.isEmpty { states = Self.openStates } }
    }
    public var scope: Scope
    /// `owner` or `owner/repo`, lowercased; nil for every repository.
    public var repository: String?
    /// Whether recent issues come only from checked-out repositories the
    /// account contributes to, rather than every one cloned.
    public var contributedOnly: Bool

    public init(
        states: Set<State> = openStates, scope: Scope = .all, repository: String? = nil, contributedOnly: Bool = true
    ) {
        self.states = states.isEmpty ? Self.openStates : states
        self.scope = scope
        self.repository = repository?.lowercased()
        self.contributedOnly = contributedOnly
    }

    public static let key = "issueFilter"

    public var isStandard: Bool {
        states == Self.openStates && scope == .all && repository == nil && contributedOnly
    }

    public func lists(_ issue: GitHubSearchIssue) -> Bool {
        guard let state = State(of: issue), states.contains(state) else { return false }
        switch scope {
        case .all: break
        case .assigned: guard issue.isAssignedToMe else { return false }
        case .created: guard issue.isCreatedByMe else { return false }
        }
        guard let repository else { return true }
        let name = issue.repository.lowercased()
        return name == repository || name.hasPrefix("\(repository)/")
    }
}

extension IssueFilter {
    private enum CodingKeys: String, CodingKey {
        case states, scope, repository, contributedOnly
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.init(
            states: try container.decodeIfPresent(Set<State>.self, forKey: .states) ?? Self.openStates,
            scope: try container.decodeIfPresent(Scope.self, forKey: .scope) ?? .all,
            repository: try container.decodeIfPresent(String.self, forKey: .repository),
            contributedOnly: try container.decodeIfPresent(Bool.self, forKey: .contributedOnly) ?? true
        )
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(states.map(\.rawValue).sorted(), forKey: .states)
        try container.encode(scope, forKey: .scope)
        try container.encodeIfPresent(repository, forKey: .repository)
        try container.encode(contributedOnly, forKey: .contributedOnly)
    }
}

extension IssueFilter: RawRepresentable {
    public init?(rawValue: String) {
        guard let filter = try? JSONDecoder().decode(Self.self, from: Data(rawValue.utf8)) else { return nil }
        self = filter
    }

    public var rawValue: String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return (try? encoder.encode(self)).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
    }
}

extension IssueLists {
    /// The issues `filter` lists. Keeps the reported total only when nothing
    /// was filtered out.
    public func filtered(_ filter: IssueFilter) -> IssueLists {
        let kept = items.filter(filter.lists)
        return IssueLists(
            items: kept,
            total: kept.count == items.count ? total : kept.count,
            states: states
        )
    }

    /// The repositories the list holds, by owner, both sorted without case.
    public var owners: [(owner: String, repositories: [String])] {
        let names = Set(items.map { $0.repository.lowercased() })
        let grouped = Dictionary(grouping: names) { String($0.prefix { $0 != "/" }) }
        return grouped.keys.sorted().map { owner in (owner, grouped[owner, default: []].sorted()) }
    }
}
