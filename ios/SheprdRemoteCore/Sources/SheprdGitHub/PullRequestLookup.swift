import Foundation

/// One GraphQL query for pull requests of a repository by number, each an
/// aliased field, so a chat that mentions many costs one request per
/// repository. Names and numbers travel as variables, never inside the
/// query text.
struct PullRequestLookupQuery: Sendable, Equatable {
    /// Numbers one query asks for at most.
    static let batchLimit = 20

    var owner: String
    var repo: String
    /// The numbers asked for, in alias order (`p0`, `p1`, ...).
    var numbers: [UInt64]

    /// `numbers` without repeats or any GitHub's `Int` cannot hold, in
    /// queries of at most `batchLimit`.
    static func batches(owner: String, repo: String, numbers: [UInt64]) -> [PullRequestLookupQuery] {
        var seen = Set<UInt64>()
        let unique = numbers.filter { $0 > 0 && $0 <= UInt64(Int32.max) && seen.insert($0).inserted }
        return stride(from: 0, to: unique.count, by: batchLimit).map { start in
            PullRequestLookupQuery(owner: owner, repo: repo, numbers: Array(unique[start..<min(start + batchLimit, unique.count)]))
        }
    }

    static func alias(_ index: Int) -> String { "p\(index)" }

    var text: String {
        let parameters = (["$owner: String!", "$repo: String!"] + numbers.indices.map { "$\(Self.alias($0)): Int!" })
            .joined(separator: ", ")
        let fields = numbers.indices.map { "    \(Self.alias($0)): pullRequest(number: $\(Self.alias($0))) { ...SearchedPullRequest }" }
        return """
        query(\(parameters)) {
          repository(owner: $owner, name: $repo) {
        \(fields.joined(separator: "\n"))
          }
        }
        \(PullRequestSearchQuery.fragment)
        """
    }

    /// The JSON body of the request.
    var body: Data {
        get throws {
            var variables: [String: Any] = ["owner": owner, "repo": repo]
            for (index, number) in numbers.enumerated() { variables[Self.alias(index)] = number }
            return try JSONSerialization.data(withJSONObject: ["query": text, "variables": variables], options: [.sortedKeys])
        }
    }

    /// The pull requests found, without those GitHub does not have; throws
    /// when the repository itself could not be read.
    func parse(_ response: GitHubResponse, host: GitHubHost, now: Date) throws(GitHubError) -> [GitHubSearchPull] {
        guard let answer = try? JSONDecoder().decode(Answer.self, from: response.body) else { throw .malformed }
        guard let repository = answer.data?.repository else {
            throw PullRequestAnswer.failure(answer.errors ?? [], response: response, now: now)
        }
        return numbers.enumerated().compactMap { index, number in
            guard var pull = (repository[Self.alias(index)] ?? nil)?.pull(host: host), pull.number == number else { return nil }
            // A renamed repository answers under its new name; the pull
            // request is still the one asked for by the old.
            pull.owner = owner
            pull.repo = repo
            return pull
        }
    }

    private struct Answer: Decodable {
        var data: Found?
        var errors: [PullRequestAnswer.Answer.Failure]?

        struct Found: Decodable {
            var repository: [String: PullRequestSearchAnswer.Node?]?
        }
    }
}

extension GitHubAPI {
    /// The pull requests `numbers` of `owner/repo`, one query per
    /// `PullRequestLookupQuery.batchLimit`.
    func pullRequests(
        host: GitHubHost, owner: String, repo: String, numbers: [UInt64], token: GitHubToken
    ) async throws -> [GitHubSearchPull] {
        var found: [GitHubSearchPull] = []
        for query in PullRequestLookupQuery.batches(owner: owner, repo: repo, numbers: numbers) {
            var request = GitHubHTTP.request(host.graphQL, token: token, method: "POST")
            request.httpBody = try query.body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            let response = try await send(request, host: host, limit: .whole(max: Self.graphQLLimit))
            guard response.status == 200 else { throw GitHubHTTP.failure(response, now: now()) }
            do {
                found += try query.parse(response, host: host, now: now())
            } catch {
                if case let .rateLimited(until) = error { paused[host] = until }
                throw error
            }
        }
        return found
    }
}

extension PullRequestReader {
    /// Where each of `targets` stands, for pull requests in no list the
    /// phone reads, such as those a chat mentions. One read per repository,
    /// each with the own sign-in, else a lent token; those that could not
    /// be read are left out.
    public func pullRequests(_ targets: [PullRequestTarget], source: Lenders) async -> [GitHubSearchPull] {
        struct Repository: Hashable {
            var host: GitHubHost
            var name: String
        }
        // GitHub reads names in any case: one repository is asked once.
        let groups = Dictionary(grouping: targets) { Repository(host: $0.host, name: "\($0.owner)/\($0.repo)".lowercased()) }
        var found: [GitHubSearchPull] = []
        for (repository, members) in groups {
            guard !Task.isCancelled, let first = members.first else { continue }
            found += await attempt(host: repository.host, source: source) { api, token in
                try await api.pullRequests(
                    host: repository.host, owner: first.owner, repo: first.repo, numbers: members.map(\.number), token: token
                )
            } ?? []
        }
        return found
    }
}

/// Pull requests read by address, by id, at most `limit`.
public struct MentionedPulls: Sendable, Equatable {
    static let limit = 256

    private var pulls: [String: GitHubSearchPull] = [:]

    public init() {}

    public subscript(target: PullRequestTarget) -> GitHubSearchPull? { pulls[target.pullID] }

    /// Keeps `found`. Past the limit only those in `shown` stay, the chat's
    /// on screen: its merged ones are not read again, so dropping them
    /// would lose their title and color.
    public mutating func keep(_ found: [GitHubSearchPull], shown: [PullRequestTarget]) {
        for pull in found { pulls[pull.id] = pull }
        guard pulls.count > Self.limit else { return }
        let ids = Set(shown.map(\.pullID))
        pulls = pulls.filter { ids.contains($0.key) }
    }

    /// Drops those a fresher read of `lists` holds.
    public mutating func drop(in lists: PullRequestLists) {
        for pull in lists.mine + lists.reviewRequested { pulls[pull.id] = nil }
    }

    public mutating func apply(_ merges: ConfirmedMerges) {
        pulls = pulls.mapValues(merges.applying(to:))
    }
}
