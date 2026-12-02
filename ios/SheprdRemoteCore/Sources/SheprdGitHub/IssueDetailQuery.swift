import Foundation

/// The GraphQL query for one issue's detail, and reading its answer.
/// Every list is bounded; names and numbers travel as variables.
struct IssueDetailQuery: Sendable, Equatable {
    static let timelineLimit = 50
    static let labelLimit = 12
    static let assigneeLimit = 10

    var owner: String
    var repo: String
    var number: UInt64

    init(owner: String, repo: String, number: UInt64) {
        self.owner = owner
        self.repo = repo
        self.number = number
    }

    var body: Data {
        get throws {
            let variables: [String: Any] = ["owner": owner, "repo": repo, "number": Int(clamping: number)]
            return try JSONSerialization.data(withJSONObject: ["query": Self.text, "variables": variables], options: [.sortedKeys])
        }
    }

    static let text = """
    query($owner: String!, $repo: String!, $number: Int!) {
      repository(owner: $owner, name: $repo) {
        nameWithOwner
        issue(number: $number) {
          id number title url state stateReason body createdAt
          viewerCanReact
          reactionGroups { content viewerHasReacted reactors { totalCount } }
          author { login }
          labels(first: \(labelLimit)) { nodes { name color } }
          assignees(first: \(assigneeLimit)) { nodes { login } }
          timelineItems(last: \(timelineLimit), itemTypes: [ISSUE_COMMENT, LABELED_EVENT, ASSIGNED_EVENT, \
    CROSS_REFERENCED_EVENT, CLOSED_EVENT, REOPENED_EVENT]) {
            totalCount
            pageInfo { hasPreviousPage }
            nodes {
              __typename
              ... on IssueComment { id author { login } createdAt body }
              ... on LabeledEvent { id actor { login } createdAt label { name color } }
              ... on AssignedEvent { id actor { login } createdAt assignee { ... on User { login } ... on Bot { login } ... on Mannequin { login } } }
              ... on CrossReferencedEvent {
                id actor { login } createdAt
                source {
                  __typename
                  ... on PullRequest { number title }
                  ... on Issue { number title }
                }
              }
              ... on ClosedEvent { id actor { login } createdAt stateReason }
              ... on ReopenedEvent { id actor { login } createdAt }
            }
          }
        }
      }
    }
    """
}

/// Reading an `IssueDetailQuery`'s answer.
enum IssueDetailAnswer {
    static func parse(_ response: GitHubResponse, now: Date) throws(GitHubError) -> IssueDetail {
        guard let answer = try? JSONDecoder().decode(Answer.self, from: response.body) else { throw .malformed }
        guard let repository = answer.data?.repository else {
            throw PullRequestAnswer.failure(answer.errors ?? [], response: response, now: now)
        }
        guard let node = repository.issue else {
            let errors = answer.errors ?? []
            throw errors.isEmpty ? .notFound : PullRequestAnswer.failure(errors, response: response, now: now)
        }
        guard node.number > 0 else { throw .malformed }
        return node.detail(repository: PullRequestAnswer.clean(repository.nameWithOwner ?? ""))
    }

    struct Answer: Decodable {
        var data: DataField?
        var errors: [PullRequestAnswer.Answer.Failure]?

        struct DataField: Decodable {
            var repository: Repository?
        }

        struct Repository: Decodable {
            var nameWithOwner: String?
            var issue: Node?
        }
    }

    struct Node: Decodable {
        var id: String?
        var number: UInt64
        var title: String
        var url: String
        var state: String
        var stateReason: String?
        var body: String?
        var viewerCanReact: Bool?
        var reactionGroups: [PullRequestDetailAnswer.ReactionGroupNode?]?
        var createdAt: String?
        var author: IssueSearchAnswer.Login?
        var labels: IssueSearchAnswer.LabelList?
        var assignees: IssueSearchAnswer.LoginList?
        var timelineItems: Timeline?

        struct Timeline: Decodable {
            var totalCount: Int?
            var pageInfo: PageInfo?
            var nodes: [Item?]?
        }

        struct PageInfo: Decodable {
            var hasPreviousPage: Bool
        }

        func detail(repository: String) -> IssueDetail {
            let items = (timelineItems?.nodes ?? []).compactMap { $0 }
            let earlier = timelineItems?.pageInfo?.hasPreviousPage == true
                ? max((timelineItems?.totalCount ?? 0) - items.count, 0) : 0
            return IssueDetail(
                id: PullRequestDetailAnswer.nodeID(id),
                number: number,
                title: PullRequestAnswer.clean(title),
                url: PullRequestAnswer.linkable(url) ? url : "",
                repository: repository,
                state: GitHubIssueState(rawValue: state) ?? .unknown,
                stateReason: stateReason.flatMap(GitHubIssueStateReason.init(rawValue:)) ?? .none,
                author: author.map { PullRequestAnswer.clean($0.login) },
                body: PullRequestDetailAnswer.RemoteText.body(body ?? "", limit: PullRequestDetailQuery.bodyLimit),
                viewerCanReact: viewerCanReact ?? false,
                reactions: PullRequestDetailAnswer.parseReactions(reactionGroups),
                createdAt: PullRequestDetailAnswer.RemoteText.date(createdAt),
                labels: IssueSearchAnswer.parseLabels(labels?.nodes, limit: IssueDetailQuery.labelLimit),
                assignees: IssueSearchAnswer.parseLogins(assignees?.nodes, limit: IssueDetailQuery.assigneeLimit),
                timeline: items.compactMap(\.item),
                earlierItems: earlier
            )
        }
    }

    struct Item: Decodable {
        var __typename: String
        var id: String?
        var author: IssueSearchAnswer.Login?
        var actor: IssueSearchAnswer.Login?
        var createdAt: String?
        var body: String?
        var label: IssueSearchAnswer.LabelNode?
        var assignee: IssueSearchAnswer.Login?
        var source: CrossReference?
        var stateReason: String?

        struct CrossReference: Decodable {
            var __typename: String?
            var number: UInt64?
            var title: String?
        }

        var item: IssueDetail.TimelineItem? {
            let who = (author ?? actor).map { PullRequestAnswer.clean($0.login) }
            let when = PullRequestDetailAnswer.RemoteText.date(createdAt)
            let kind: IssueDetail.TimelineItem.Kind
            switch __typename {
            case "IssueComment":
                let text = PullRequestDetailAnswer.RemoteText.body(body ?? "", limit: PullRequestDetailQuery.commentLimit)
                kind = .comment(body: text)
            case "LabeledEvent":
                guard let label else { return nil }
                let name = String(PullRequestAnswer.clean(label.name).prefix(64))
                guard !name.isEmpty else { return nil }
                kind = .labeled(label: GitHubIssueLabel(name: name, color: label.color))
            case "AssignedEvent":
                guard let login = PullRequestSearchAnswer.name(assignee?.login) else { return nil }
                kind = .assigned(login: login)
            case "CrossReferencedEvent":
                guard let source, let number = source.number, number > 0 else { return nil }
                let title = String(PullRequestAnswer.clean(source.title ?? "").prefix(256))
                kind = .crossReferenced(number: number, title: title, isPullRequest: source.__typename == "PullRequest")
            case "ClosedEvent":
                let reason = stateReason.flatMap(GitHubIssueStateReason.init(rawValue:)) ?? .none
                kind = .closed(reason: reason)
            case "ReopenedEvent":
                kind = .reopened
            default:
                return nil
            }
            return .init(id: id ?? UUID().uuidString, actor: who, date: when, kind: kind)
        }
    }
}

extension GitHubAPI {
    /// An issue's detail: one GraphQL query.
    public func issueDetail(
        host: GitHubHost,
        owner: String,
        repo: String,
        number: UInt64,
        token: GitHubToken
    ) async throws -> IssueDetail {
        var request = GitHubHTTP.request(host.graphQL, token: token, method: "POST")
        request.httpBody = try IssueDetailQuery(owner: owner, repo: repo, number: number).body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let response = try await send(request, host: host, limit: .whole(max: Self.graphQLLimit))
        guard response.status == 200 else { throw GitHubHTTP.failure(response, now: now()) }
        do {
            return try IssueDetailAnswer.parse(response, now: now())
        } catch {
            if case let .rateLimited(until) = error { paused[host] = until }
            throw error
        }
    }
}
