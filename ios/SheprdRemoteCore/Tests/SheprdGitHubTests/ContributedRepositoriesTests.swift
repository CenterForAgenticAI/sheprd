import Foundation
import Testing
@testable import SheprdGitHub
@testable import SheprdRemoteCore

struct ContributedRepositoriesTests {
    private let transport = FakeTransport()
    private let lenders = FakeLenders()

    private func reader() -> PullRequestReader {
        let now: @Sendable () -> Date = { GitHubFixtures.start }
        return PullRequestReader(
            leases: GitHubLeases(store: TokenStore(vault: .memory()), now: now),
            api: GitHubAPI(transport: transport.transport, now: now),
            signIn: GitHubSignIn(
                flow: GitHubDeviceFlow(transport: transport.transport, now: now),
                store: GitHubSignInStore(vault: .memory())
            )
        )
    }

    private func source() -> Lenders {
        Lenders(lenders: [GitHubFixtures.lender("mac")], fetch: lenders.fetch)
    }

    private func variables(_ request: URLRequest) throws -> [String: String] {
        let body = try #require(request.httpBody)
        let json = try #require(try JSONSerialization.jsonObject(with: body) as? [String: Any])
        return try #require(json["variables"] as? [String: String])
    }

    @Test func repositoriesTravelAsVariablesWithoutDuplicates() throws {
        let query = ContributedRepositoriesQuery(
            repositories: ["Sheprd-Labs/Sheprd", "sheprd-labs/sheprd", "bad/../repo", "cometbft/cometbft"]
        )
        #expect(query.repositories == ["sheprd-labs/sheprd", "cometbft/cometbft"])
        let body = try #require(try JSONSerialization.jsonObject(with: query.body) as? [String: Any])
        #expect(body["variables"] as? [String: String] == ["o0": "sheprd-labs", "n0": "sheprd", "o1": "cometbft", "n1": "cometbft"])
        let text = try #require(body["query"] as? String)
        #expect(!text.contains("cometbft"))
        #expect(text.contains("r1: repository(owner: $o1, name: $n1)"))
    }

    @Test func keepsTeamRepositoriesAndRecentContributionsInOrder() throws {
        let query = ContributedRepositoriesQuery(
            repositories: ["sheprd-labs/sheprd", "cometbft/cometbft", "moltis-org/moltis", "gone/repo", "rust-lang/rust"]
        )
        let json = #"""
        {
          "data": {
            "viewer": { "repositoriesContributedTo": { "nodes": [ { "nameWithOwner": "Rust-Lang/Rust" }, null ] } },
            "r0": { "nameWithOwner": "sheprd-labs/sheprd", "viewerPermission": "ADMIN" },
            "r1": { "nameWithOwner": "cometbft/cometbft", "viewerPermission": "READ" },
            "r2": { "nameWithOwner": "moltis-org/moltis", "viewerPermission": "WRITE" },
            "r3": null,
            "r4": { "nameWithOwner": "rust-lang/rust", "viewerPermission": "READ" }
          },
          "errors": [ { "type": "NOT_FOUND" } ]
        }
        """#
        let kept = try query.parse(GitHubResponse(status: 200, body: Data(json.utf8)), now: GitHubFixtures.start)
        #expect(kept == ["sheprd-labs/sheprd", "moltis-org/moltis", "rust-lang/rust"])
    }

    @Test func readerSearchesOnlyContributedRepositories() async throws {
        let r = reader()
        lenders.answer("mac", GitHubFixtures.answer("tok-1"))
        let access = #"""
        {"data":{"viewer":{"repositoriesContributedTo":{"nodes":[]}},
          "r0":{"nameWithOwner":"cometbft/cometbft","viewerPermission":"READ"},
          "r1":{"nameWithOwner":"sheprd-labs/sheprd","viewerPermission":"WRITE"}}}
        """#
        let empty = #"{"data":{"viewer":{"login":"ana"},"recent":{"issueCount":0,"nodes":[]},"assigned":{"issueCount":0,"nodes":[]},"created":{"issueCount":0,"nodes":[]}}}"#
        transport.enqueue(GitHubResponse(status: 200, body: Data(access.utf8)))
        transport.enqueue(GitHubResponse(status: 200, body: Data(empty.utf8)))
        let found = await r.issueLists(
            source: source(), repositories: ["cometbft/cometbft", "sheprd-labs/sheprd"], contributedOnly: true
        )
        guard case .found = found else {
            Issue.record("Expected .found, got \(found)")
            return
        }
        let requests = transport.requests
        #expect(requests.count == 2)
        let recent = try variables(requests[1])["recent"]
        #expect(recent?.contains("repo:sheprd-labs/sheprd") == true)
        #expect(recent?.contains("cometbft") == false)

        // Every cloned repository, when asked for, without the extra read.
        transport.enqueue(GitHubResponse(status: 200, body: Data(empty.utf8)))
        _ = await r.issueLists(source: source(), repositories: ["cometbft/cometbft", "sheprd-labs/sheprd"])
        #expect(transport.requests.count == 3)
        #expect(try variables(transport.requests[2])["recent"]?.contains("repo:cometbft/cometbft") == true)
    }

    @Test func noContributedRepositorySkipsTheRecentSearch() async throws {
        let r = reader()
        lenders.answer("mac", GitHubFixtures.answer("tok-1"))
        let access = #"""
        {"data":{"viewer":{"repositoriesContributedTo":{"nodes":[]}},
          "r0":{"nameWithOwner":"cometbft/cometbft","viewerPermission":"READ"}}}
        """#
        let answer = #"""
        {"data":{"viewer":{"login":"ana"},"assigned":{"issueCount":0,"nodes":[]},"created":{"issueCount":1,"nodes":[
          {"number":7,"title":"Mine","state":"OPEN","updatedAt":"2026-11-01T00:00:00Z",
           "author":{"login":"ana"},"repository":{"name":"moltis","owner":{"login":"moltis-org"}}}]}}}
        """#
        transport.enqueue(GitHubResponse(status: 200, body: Data(access.utf8)))
        transport.enqueue(GitHubResponse(status: 200, body: Data(answer.utf8)))
        let found = await r.issueLists(source: source(), repositories: ["cometbft/cometbft"], contributedOnly: true)
        guard case let .found(lists) = found else {
            Issue.record("Expected .found, got \(found)")
            return
        }
        #expect(lists.items.map(\.number) == [7])
        #expect(lists.items.first?.isCreatedByMe == true)
        let searched = try variables(transport.requests[1])
        // Not `involves:@me`, which would list repositories outside those cloned.
        #expect(searched["recent"] == nil)
        #expect(searched.keys.sorted() == ["assigned", "created"])
        let body = try #require(transport.requests[1].httpBody)
        let text = try #require(try JSONSerialization.jsonObject(with: body) as? [String: Any])["query"] as? String
        #expect(text?.contains("recent") == false)
    }

    @Test func filterDefaultsToContributedAndKeepsTheChoice() throws {
        #expect(IssueFilter().contributedOnly)
        #expect(IssueFilter().isStandard)
        // A filter saved before the choice existed reads as the default.
        let old = try #require(IssueFilter(rawValue: #"{"scope":"all","states":["open"]}"#))
        #expect(old.contributedOnly)
        let every = IssueFilter(contributedOnly: false)
        #expect(!every.isStandard)
        #expect(IssueFilter(rawValue: every.rawValue) == every)
    }
}
