import Foundation

/// Which checked-out repositories the signed-in account contributes to: it
/// can triage, push to, maintain, or administer them, or it recently
/// committed, opened a pull request, or reviewed in them. One GraphQL query;
/// every repository travels as variables, never in the query text.
struct ContributedRepositoriesQuery {
    /// Repositories asked about at most, so the query stays small.
    static let limit = 50
    /// Recent contributions read, GitHub's page size.
    static let contributedLimit = 100
    /// Permissions that make a person part of a repository's team.
    static let teamPermissions: Set<String> = ["TRIAGE", "WRITE", "MAINTAIN", "ADMIN"]

    /// `owner/repo`, lowercased, without duplicates or malformed names.
    let repositories: [String]

    init(repositories: [String]) {
        var seen = Set<String>()
        var kept: [String] = []
        for entry in repositories {
            let parts = entry.split(separator: "/", omittingEmptySubsequences: false)
            guard parts.count == 2,
                  let owner = PullRequestSearchAnswer.name(String(parts[0])),
                  let repo = PullRequestSearchAnswer.name(String(parts[1]))
            else { continue }
            let full = "\(owner)/\(repo)".lowercased()
            guard seen.insert(full).inserted else { continue }
            kept.append(full)
            if kept.count >= Self.limit { break }
        }
        self.repositories = kept
    }

    var text: String {
        let variables = repositories.indices.map { "$o\($0): String!, $n\($0): String!" }.joined(separator: ", ")
        let lookups = repositories.indices
            .map { "  r\($0): repository(owner: $o\($0), name: $n\($0)) { nameWithOwner viewerPermission }" }
            .joined(separator: "\n")
        return """
        query\(variables.isEmpty ? "" : "(\(variables))") {
          viewer {
            repositoriesContributedTo(first: \(Self.contributedLimit), includeUserRepositories: true, \
        contributionTypes: [COMMIT, PULL_REQUEST, PULL_REQUEST_REVIEW, REPOSITORY]) { nodes { nameWithOwner } }
          }
        \(lookups)
        }
        """
    }

    var body: Data {
        get throws {
            var variables: [String: String] = [:]
            for (index, full) in repositories.enumerated() {
                let parts = full.split(separator: "/")
                variables["o\(index)"] = String(parts[0])
                variables["n\(index)"] = String(parts[1])
            }
            return try JSONSerialization.data(withJSONObject: ["query": text, "variables": variables], options: [.sortedKeys])
        }
    }

    /// The asked repositories the answer says the account contributes to,
    /// in the order asked. A repository GitHub could not find is left out.
    func parse(_ response: GitHubResponse, now: Date) throws(GitHubError) -> [String] {
        guard let answer = try? JSONDecoder().decode(Answer.self, from: response.body) else { throw .malformed }
        guard let data = answer.data else {
            throw PullRequestAnswer.failure(answer.errors ?? [], response: response, now: now)
        }
        let nodes: [Answer.Repository?] = data.viewer?.repositoriesContributedTo?.nodes ?? []
        var contributed = Set<String>()
        for node in nodes.prefix(Self.contributedLimit) {
            if let name = node?.nameWithOwner { contributed.insert(name.lowercased()) }
        }
        for (index, full) in repositories.enumerated() {
            if let permission = data.repositories["r\(index)"]?.viewerPermission,
               Self.teamPermissions.contains(permission) {
                contributed.insert(full)
            }
        }
        return repositories.filter(contributed.contains)
    }

    struct Answer: Decodable {
        var data: DataField?
        var errors: [PullRequestAnswer.Answer.Failure]?

        struct DataField: Decodable {
            var viewer: Viewer?
            var repositories: [String: Repository]

            private struct Key: CodingKey {
                var stringValue: String
                var intValue: Int? { nil }
                init?(stringValue: String) { self.stringValue = stringValue }
                init?(intValue: Int) { nil }
            }

            init(from decoder: any Decoder) throws {
                let container = try decoder.container(keyedBy: Key.self)
                var found: [String: Repository] = [:]
                for key in container.allKeys {
                    if key.stringValue == "viewer" {
                        viewer = try? container.decodeIfPresent(Viewer.self, forKey: key)
                    } else if let repository = try? container.decodeIfPresent(Repository.self, forKey: key) {
                        found[key.stringValue] = repository
                    }
                }
                repositories = found
            }
        }

        struct Viewer: Decodable {
            var repositoriesContributedTo: Named?
        }

        struct Named: Decodable {
            var nodes: [Repository?]?
        }

        struct Repository: Decodable {
            var nameWithOwner: String?
            var viewerPermission: String?
        }
    }
}

extension GitHubAPI {
    /// Those of `repositories` the account `token` reads with contributes to.
    func contributedRepositories(host: GitHubHost, token: GitHubToken, among repositories: [String]) async throws -> [String] {
        let query = ContributedRepositoriesQuery(repositories: repositories)
        guard !query.repositories.isEmpty else { return [] }
        var request = GitHubHTTP.request(host.graphQL, token: token, method: "POST")
        request.httpBody = try query.body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let response = try await send(request, host: host, limit: .whole(max: Self.graphQLLimit))
        guard response.status == 200 else { throw GitHubHTTP.failure(response, now: now()) }
        do {
            return try query.parse(response, now: now())
        } catch {
            if case let .rateLimited(until) = error { paused[host] = until }
            throw error
        }
    }
}
