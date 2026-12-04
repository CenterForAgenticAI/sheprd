import Foundation

/// A GitHub issue label: its cleaned name and optional 6-digit hex color
/// (without leading `#`).
public struct GitHubIssueLabel: Hashable, Sendable, Identifiable, Codable {
    public var name: String
    /// Six lowercase ASCII hex digits, e.g. `"0969da"`; nil when absent or malformed.
    public var color: String?

    public init(name: String, color: String? = nil) {
        self.name = name
        self.color = Self.validColor(color)
    }

    public var id: String { name.lowercased() }

    static func validColor(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.hasPrefix("#") ? String(raw.dropFirst()) : raw
        guard trimmed.count == 6,
              trimmed.unicodeScalars.allSatisfy({
                  (0x30...0x39).contains($0.value) || (0x41...0x46).contains($0.value) || (0x61...0x66).contains($0.value)
              })
        else { return nil }
        return trimmed.lowercased()
    }
}

/// An issue's lifecycle on GitHub.
public enum GitHubIssueState: String, Hashable, Sendable, Codable {
    case open = "OPEN"
    case closed = "CLOSED"
    case unknown
}

/// Why an issue was closed (or reopened), as GitHub's GraphQL `IssueStateReason` names it.
public enum GitHubIssueStateReason: String, Hashable, Sendable, Codable {
    case completed = "COMPLETED"
    case notPlanned = "NOT_PLANNED"
    case reopened = "REOPENED"
    case duplicate = "DUPLICATE"
    case none
}

/// Recent issues across checked-out repositories (or involving `@me` when no
/// repositories are known), plus issues assigned to and created by `@me`, in
/// one GraphQL query. Every search travels as a variable, never interpolated
/// into the query text.
struct IssueSearchQuery {
    static let limit = 50
    static let labelLimit = 6
    static let assigneeLimit = 5
    /// Maximum `repo:owner/name` qualifiers in one recent search, so each
    /// stays well within GitHub's search limits; more repositories are split
    /// across several searches.
    static let repositoryLimit = 12
    /// Repositories searched at most, as many as the contributed check asks.
    static let repositoriesKept = ContributedRepositoriesQuery.limit

    struct Group: Hashable {
        var suffix: String
        var qualifier: String
        /// Each recent search's `repo:` qualifiers; empty for the one
        /// searching `involves:@me` instead.
        var repoChunks: [String]

        /// The recent searches' variable names and queries.
        var recent: [(name: String, query: String)] {
            guard !repoChunks.isEmpty else {
                return [("recent\(suffix)", "is:issue \(qualifier) involves:@me archived:false sort:updated-desc")]
            }
            return repoChunks.enumerated().map { index, repos in
                let name = index == 0 ? "recent\(suffix)" : "recent\(suffix)\(index + 1)"
                return (name, "is:issue \(qualifier) \(repos) archived:false sort:updated-desc")
            }
        }

        var assigned: String { "is:issue \(qualifier) assignee:@me archived:false sort:updated-desc" }
        var created: String { "is:issue \(qualifier) author:@me archived:false sort:updated-desc" }
    }

    let groups: [Group]
    /// Whether the recent search runs: not when a filter left none of the
    /// known repositories, as `involves:@me` would list others instead.
    let searchesRecent: Bool

    /// The searches; `searchesRecent: false` keeps only assigned and created.
    init(states: Set<IssueFilter.State> = IssueFilter.openStates, repositories: [String] = [], searchesRecent: Bool = true) {
        self.searchesRecent = searchesRecent
        let validRepos = Self.sanitizedRepositories(repositories)
        let repoChunks = stride(from: 0, to: validRepos.count, by: Self.repositoryLimit).map { start in
            validRepos[start..<min(start + Self.repositoryLimit, validRepos.count)]
                .map { "repo:\($0)" }.joined(separator: " ")
        }
        var built: [Group] = []
        if states.contains(.open) {
            built.append(Group(suffix: "", qualifier: "is:open", repoChunks: repoChunks))
        }
        if states.contains(.closed) {
            built.append(Group(suffix: "Closed", qualifier: "is:closed", repoChunks: repoChunks))
        }
        groups = built.isEmpty ? [Group(suffix: "", qualifier: "is:open", repoChunks: repoChunks)] : built
    }

    static func sanitizedRepositories(_ raw: [String]) -> [String] {
        var seen = Set<String>()
        var kept: [String] = []
        for entry in raw {
            let parts = entry.split(separator: "/", omittingEmptySubsequences: false)
            guard parts.count == 2,
                  let owner = PullRequestSearchAnswer.name(String(parts[0])),
                  let repo = PullRequestSearchAnswer.name(String(parts[1]))
            else { continue }
            let full = "\(owner)/\(repo)".lowercased()
            if seen.insert(full).inserted {
                kept.append(full)
                if kept.count >= repositoriesKept { break }
            }
        }
        return kept
    }

    /// Every search of `group`: its variable name and query.
    func searches(_ group: Group) -> [(name: String, query: String)] {
        (searchesRecent ? group.recent : [])
            + [("assigned\(group.suffix)", group.assigned), ("created\(group.suffix)", group.created)]
    }

    var text: String {
        let names = groups.flatMap { searches($0).map(\.name) }
        let variables = names.map { "$\($0): String!" }.joined(separator: ", ")
        let searches = names
            .map { "  \($0): search(type: ISSUE, query: $\($0), first: \(Self.limit)) { issueCount nodes { ...SearchedIssue } }" }
            .joined(separator: "\n")
        return """
        query(\(variables)) {
          viewer { login }
        \(searches)
        }
        fragment SearchedIssue on Issue {
          number title state stateReason updatedAt
          author { login }
          repository { name owner { login } }
          labels(first: \(Self.labelLimit)) { nodes { name color } }
          assignees(first: \(Self.assigneeLimit)) { nodes { login } }
          comments { totalCount }
        }
        """
    }

    var body: Data {
        get throws {
            var variables: [String: String] = [:]
            for group in groups {
                for search in searches(group) { variables[search.name] = search.query }
            }
            return try JSONSerialization.data(withJSONObject: ["query": text, "variables": variables], options: [.sortedKeys])
        }
    }
}

/// An issue as a search lists it: where it lives, what it is called, its
/// labels, assignees, comment count, and whether it is assigned to or created
/// by the signed-in viewer.
public struct GitHubSearchIssue: Hashable, Sendable, Identifiable, Codable {
    public var host: GitHubHost
    public var owner: String
    public var repo: String
    public var number: UInt64
    public var title: String
    public var state: GitHubIssueState
    public var stateReason: GitHubIssueStateReason
    public var author: String?
    public var assignees: [String]
    public var labels: [GitHubIssueLabel]
    public var commentCount: Int
    public var updatedAt: Date?
    public var isAssignedToMe: Bool
    public var isCreatedByMe: Bool

    public init(
        host: GitHubHost, owner: String, repo: String, number: UInt64, title: String,
        state: GitHubIssueState = .open, stateReason: GitHubIssueStateReason = .none,
        author: String? = nil, assignees: [String] = [], labels: [GitHubIssueLabel] = [],
        commentCount: Int = 0, updatedAt: Date? = nil,
        isAssignedToMe: Bool = false, isCreatedByMe: Bool = false
    ) {
        self.host = host
        self.owner = owner
        self.repo = repo
        self.number = number
        self.title = title
        self.state = state
        self.stateReason = stateReason
        self.author = author
        self.assignees = assignees
        self.labels = labels
        self.commentCount = max(commentCount, 0)
        self.updatedAt = updatedAt
        self.isAssignedToMe = isAssignedToMe
        self.isCreatedByMe = isCreatedByMe
    }

    public var id: String { "\(host.name)/\(owner)/\(repo)#\(number)".lowercased() }

    /// `owner/repo`, as the row shows it.
    public var repository: String { "\(owner)/\(repo)" }

    /// Its page on GitHub, built from checked parts so a link is always
    /// `https` on its own host.
    public var url: URL? { URL(string: "\(host.web)/\(owner)/\(repo)/issues/\(number)") }

    /// GitHub's "create a branch" name for an issue, matching the desktop
    /// and `RepositoryItem.issueBranch`.
    public var issueBranch: String {
        let slug = RepositoryItem.slug(title, limit: 60)
        return slug.isEmpty ? "\(number)" : "\(number)-\(slug)"
    }
}

/// The unified issue list (most recent first) and total count.
/// Codable for the phone's cache, which shows the list last read at once.
public struct IssueLists: Hashable, Sendable, Codable {
    public var items: [GitHubSearchIssue]
    public var total: Int
    var readStates: Set<IssueFilter.State>?

    public init(
        items: [GitHubSearchIssue] = [],
        total: Int? = nil,
        states: Set<IssueFilter.State> = IssueFilter.openStates
    ) {
        self.items = items
        self.total = max(total ?? items.count, items.count)
        readStates = states
    }

    public var states: Set<IssueFilter.State> { readStates ?? IssueFilter.openStates }

    public var isEmpty: Bool { items.isEmpty }

    /// The issues whose title, repository, number, author, labels, or assignees
    /// hold every word of `query`, whatever their case.
    public func matching(_ query: String) -> IssueLists {
        let words = query.split(whereSeparator: \.isWhitespace)
            .map { $0.trimmingCharacters(in: CharacterSet(charactersIn: "#")) }
            .filter { !$0.isEmpty }
        guard !words.isEmpty else { return self }
        let kept = items.filter { issue in
            let fields = [issue.title, issue.repository, "\(issue.number)", issue.author ?? ""]
                + issue.labels.map(\.name) + issue.assignees
            return words.allSatisfy { word in fields.contains { $0.localizedCaseInsensitiveContains(word) } }
        }
        return IssueLists(items: kept, total: kept.count, states: states)
    }
}

/// Reading an `IssueSearchQuery`'s answer. Everything in it is untrusted remote
/// text: names must look like GitHub's, titles and labels lose control and
/// direction characters, and nothing past the bounds is kept.
enum IssueSearchAnswer {
    static func parse(
        _ response: GitHubResponse, host: GitHubHost, now: Date,
        query: IssueSearchQuery = IssueSearchQuery(),
        states: Set<IssueFilter.State> = IssueFilter.openStates
    ) throws(GitHubError) -> IssueLists {
        guard let answer = try? JSONDecoder().decode(Answer.self, from: response.body) else { throw .malformed }
        guard let data = answer.data else {
            throw PullRequestAnswer.failure(answer.errors ?? [], response: response, now: now)
        }
        let viewer = PullRequestSearchAnswer.name(data.viewer?.login)?.lowercased()
        var merged: [String: GitHubSearchIssue] = [:]
        var order: [String] = []
        var recentTotal = 0

        func ingest(_ search: Search, markAssigned: Bool, markCreated: Bool) {
            for node in search.nodes.prefix(IssueSearchQuery.limit) {
                guard var issue = node?.issue(host: host, viewer: viewer) else { continue }
                if markAssigned { issue.isAssignedToMe = true }
                if markCreated { issue.isCreatedByMe = true }
                if var existing = merged[issue.id] {
                    existing.isAssignedToMe = existing.isAssignedToMe || issue.isAssignedToMe
                    existing.isCreatedByMe = existing.isCreatedByMe || issue.isCreatedByMe
                    merged[issue.id] = existing
                } else {
                    merged[issue.id] = issue
                    order.append(issue.id)
                }
            }
        }

        for group in query.groups {
            let recent = query.searchesRecent ? group.recent.map { data.searches[$0.name] } : []
            guard let assigned = data.searches["assigned\(group.suffix)"],
                  let created = data.searches["created\(group.suffix)"],
                  !recent.contains(where: { $0 == nil })
            else {
                throw PullRequestAnswer.failure(answer.errors ?? [], response: response, now: now)
            }
            for search in recent.compactMap({ $0 }) {
                recentTotal += min(max(search.issueCount ?? 0, 0), 1_000_000)
                ingest(search, markAssigned: false, markCreated: false)
            }
            ingest(assigned, markAssigned: true, markCreated: false)
            ingest(created, markAssigned: false, markCreated: true)
        }

        let combined = order.compactMap { merged[$0] }
        let sorted = IssueLists(items: combined, total: max(recentTotal, combined.count), states: states).sorted(.updated)
        return sorted
    }

    static func parseLabels(_ nodes: [LabelNode?]?, limit: Int = IssueSearchQuery.labelLimit) -> [GitHubIssueLabel] {
        var seen = Set<String>()
        var result: [GitHubIssueLabel] = []
        for node in (nodes ?? []).compactMap({ $0 }).prefix(limit) {
            let name = String(PullRequestAnswer.clean(node.name).prefix(64))
            guard !name.isEmpty, seen.insert(name.lowercased()).inserted else { continue }
            result.append(GitHubIssueLabel(name: name, color: node.color))
        }
        return result
    }

    static func parseLogins(_ nodes: [Login?]?, limit: Int = IssueSearchQuery.assigneeLimit) -> [String] {
        var seen = Set<String>()
        var result: [String] = []
        for node in (nodes ?? []).compactMap({ $0 }).prefix(limit) {
            guard let login = PullRequestSearchAnswer.name(node.login),
                  seen.insert(login.lowercased()).inserted
            else { continue }
            result.append(login)
        }
        return result
    }

    struct Answer: Decodable {
        var data: DataField?
        var errors: [PullRequestAnswer.Answer.Failure]?

        struct DataField: Decodable {
            var viewer: Login?
            var searches: [String: Search]

            private struct DynamicKey: CodingKey {
                var stringValue: String
                var intValue: Int? { nil }
                init?(stringValue: String) { self.stringValue = stringValue }
                init?(intValue: Int) { nil }
            }

            init(from decoder: any Decoder) throws {
                let container = try decoder.container(keyedBy: DynamicKey.self)
                var found: [String: Search] = [:]
                for key in container.allKeys {
                    if key.stringValue == "viewer" {
                        viewer = try? container.decodeIfPresent(Login.self, forKey: key)
                    } else if let search = try? container.decodeIfPresent(Search.self, forKey: key) {
                        found[key.stringValue] = search
                    }
                }
                searches = found
            }
        }
    }

    struct Search: Decodable {
        var issueCount: Int?
        var nodes: [Node?]
    }

    struct Login: Decodable {
        var login: String
    }

    struct LabelNode: Decodable {
        var name: String
        var color: String?
    }

    struct LabelList: Decodable {
        var nodes: [LabelNode?]?
    }

    struct LoginList: Decodable {
        var nodes: [Login?]?
    }

    struct CommentCount: Decodable {
        var totalCount: Int?
    }

    struct Node: Decodable {
        var number: UInt64?
        var title: String?
        var state: String?
        var stateReason: String?
        var updatedAt: String?
        var author: Login?
        var repository: Repository?
        var labels: LabelList?
        var assignees: LoginList?
        var comments: CommentCount?

        struct Repository: Decodable {
            var name: String
            var owner: Login
        }

        func issue(host: GitHubHost, viewer: String?) -> GitHubSearchIssue? {
            guard let number, number > 0, let title,
                  let owner = PullRequestSearchAnswer.name(repository?.owner.login),
                  let repo = PullRequestSearchAnswer.name(repository?.name)
            else { return nil }
            let cleanAuthor = PullRequestSearchAnswer.name(author?.login)
            let cleanAssignees = IssueSearchAnswer.parseLogins(assignees?.nodes)
            let createdByViewer = viewer != nil && cleanAuthor?.lowercased() == viewer
            let assignedToViewer = viewer != nil && cleanAssignees.contains { $0.lowercased() == viewer }
            return GitHubSearchIssue(
                host: host, owner: owner, repo: repo, number: number,
                title: String(PullRequestAnswer.clean(title).prefix(512)),
                state: state.flatMap(GitHubIssueState.init(rawValue:)) ?? .unknown,
                stateReason: stateReason.flatMap(GitHubIssueStateReason.init(rawValue:)) ?? .none,
                author: cleanAuthor,
                assignees: cleanAssignees,
                labels: IssueSearchAnswer.parseLabels(labels?.nodes),
                commentCount: min(max(comments?.totalCount ?? 0, 0), 1_000_000),
                updatedAt: updatedAt.flatMap { try? Date($0, strategy: .iso8601) },
                isAssignedToMe: assignedToViewer,
                isCreatedByMe: createdByViewer
            )
        }
    }
}

extension GitHubAPI {
    /// Recent, assigned, and created issues in `states` on `host`, in one query.
    func searchIssues(
        host: GitHubHost,
        token: GitHubToken,
        states: Set<IssueFilter.State> = IssueFilter.openStates,
        repositories: [String] = [],
        searchesRecent: Bool = true
    ) async throws -> IssueLists {
        let query = IssueSearchQuery(states: states, repositories: repositories, searchesRecent: searchesRecent)
        var request = GitHubHTTP.request(host.graphQL, token: token, method: "POST")
        request.httpBody = try query.body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let response = try await send(request, host: host, limit: .whole(max: Self.graphQLLimit))
        guard response.status == 200 else { throw GitHubHTTP.failure(response, now: now()) }
        do {
            return try IssueSearchAnswer.parse(response, host: host, now: now(), query: query, states: states)
        } catch {
            if case let .rateLimited(until) = error { paused[host] = until }
            throw error
        }
    }
}
