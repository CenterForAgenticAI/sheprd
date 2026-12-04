import Foundation
import Testing
@testable import SheprdGitHub
@testable import SheprdRemoteCore

struct IssueSearchTests {
    private let transport = FakeTransport()
    private let lenders = FakeLenders()
    private let vault = SecretVault.memory()

    private func reader() -> PullRequestReader {
        let now: @Sendable () -> Date = { GitHubFixtures.start }
        return PullRequestReader(
            leases: GitHubLeases(store: TokenStore(vault: .memory()), now: now),
            api: GitHubAPI(transport: transport.transport, now: now),
            signIn: GitHubSignIn(flow: GitHubDeviceFlow(transport: transport.transport, now: now), store: GitHubSignInStore(vault: vault))
        )
    }

    private func source(lending: Bool = true) -> Lenders {
        Lenders(lenders: lending ? [GitHubFixtures.lender("mac")] : [], fetch: lenders.fetch)
    }

    @Test func searchesTravelAsVariablesAndUseCheckedOutRepos() throws {
        let fallbackBody = try #require(try JSONSerialization.jsonObject(with: IssueSearchQuery().body) as? [String: Any])
        let fallbackVars = try #require(fallbackBody["variables"] as? [String: String])
        #expect(fallbackVars["recent"]?.contains("involves:@me") == true)
        #expect(fallbackVars["assigned"]?.contains("assignee:@me") == true)
        #expect(fallbackVars["created"]?.contains("author:@me") == true)
        #expect(fallbackVars.values.allSatisfy { $0.contains("is:issue") && $0.contains("is:open") })
        #expect(fallbackVars.count == 3)
        let text = try #require(fallbackBody["query"] as? String)
        #expect(!text.contains("@me"))

        let withRepos = IssueSearchQuery(
            states: [.open, .closed],
            repositories: ["sheprd-labs/sheprd", "bad/../repo", "SHEPRD-LABS/SHEPRD", "sheprd-labs/herdr-site"]
        )
        let repoBody = try #require(try JSONSerialization.jsonObject(with: withRepos.body) as? [String: Any])
        let repoVars = try #require(repoBody["variables"] as? [String: String])
        #expect(repoVars.count == 6)
        #expect(repoVars["recent"]?.contains("repo:sheprd-labs/sheprd repo:sheprd-labs/herdr-site") == true)
        #expect(repoVars["recent"]?.contains("bad") == false)
        #expect(repoVars["recentClosed"]?.contains("is:closed") == true)
    }

    /// More repositories than one search holds are split across several,
    /// so one sorting late (`sheprd-labs/sheprd` after a dozen others) is
    /// still searched and its issues listed.
    @Test func manyRepositoriesSplitAcrossRecentSearches() throws {
        let others = (1...13).map { "moonframehq/repo\($0)" }
        let query = IssueSearchQuery(repositories: others + ["sheprd-labs/sheprd"])
        let body = try #require(try JSONSerialization.jsonObject(with: query.body) as? [String: Any])
        let variables = try #require(body["variables"] as? [String: String])
        #expect(variables.count == 4)
        #expect(variables["recent"]?.contains("repo:moonframehq/repo12") == true)
        #expect(variables["recent"]?.contains("repo:moonframehq/repo13") == false)
        #expect(variables["recent2"]?.contains("repo:moonframehq/repo13 repo:sheprd-labs/sheprd") == true)
        let text = try #require(body["query"] as? String)
        #expect(text.contains("recent2: search(type: ISSUE, query: $recent2"))

        let node = { (repo: String, number: Int, updated: String) in
            #"{"number":\#(number),"title":"T\#(number)","state":"OPEN","updatedAt":"\#(updated)","repository":{"name":"\#(repo)","owner":{"login":"o"}}}"#
        }
        let json = """
        {"data":{"viewer":{"login":"ana"},
         "recent":{"issueCount":1,"nodes":[\(node("a", 1, "2027-01-01T00:00:00Z"))]},
         "recent2":{"issueCount":1,"nodes":[\(node("b", 2, "2027-01-02T00:00:00Z"))]},
         "assigned":{"issueCount":0,"nodes":[]},"created":{"issueCount":0,"nodes":[]}}}
        """
        let response = GitHubResponse(status: 200, headers: [:], body: Data(json.utf8))
        let lists = try IssueSearchAnswer.parse(response, host: GitHubFixtures.host, now: GitHubFixtures.start, query: query)
        #expect(lists.items.map(\.repository) == ["o/b", "o/a"])
        #expect(lists.total == 2)

        let missing = json.replacingOccurrences(of: "\"recent2\"", with: "\"other\"")
        let partial = GitHubResponse(status: 200, headers: [:], body: Data(missing.utf8))
        #expect(throws: GitHubError.self) {
            try IssueSearchAnswer.parse(partial, host: GitHubFixtures.host, now: GitHubFixtures.start, query: query)
        }
    }

    /// The phone keeps the list it last read, and shows it at once.
    @Test func listsSurviveTheCacheRoundTrip() throws {
        let issue = GitHubSearchIssue(
            host: GitHubFixtures.host, owner: "sheprd-labs", repo: "sheprd", number: 7, title: "Cached",
            labels: [GitHubIssueLabel(name: "bug", color: "d73a4a")], updatedAt: GitHubFixtures.start
        )
        let lists = IssueLists(items: [issue], total: 3, states: [.open, .closed])
        let decoded = try JSONDecoder().decode(IssueLists.self, from: JSONEncoder().encode(lists))
        #expect(decoded == lists)
    }

    @Test func answerMergesDeduplicatesSortsMostRecentFirstAndMarksOwnership() throws {
        let json = #"""
        {
          "data": {
            "viewer": { "login": "penso" },
            "recent": {
              "issueCount": 5,
              "nodes": [
                {
                  "number": 1402,
                  "title": "Unassigned repo issue",
                  "state": "OPEN",
                  "updatedAt": "2027-01-15T09:00:00Z",
                  "author": { "login": "hubot" },
                  "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                  "labels": { "nodes": [{ "name": "bug", "color": "d73a4a" }] },
                  "assignees": { "nodes": [] },
                  "comments": { "totalCount": 2 }
                },
                {
                  "number": 9,
                  "title": "Bad repo path",
                  "state": "OPEN",
                  "repository": { "name": "../evil", "owner": { "login": "acme" } }
                }
              ]
            },
            "assigned": {
              "issueCount": 1,
              "nodes": [
                {
                  "number": 1408,
                  "title": "Add GitHub\u202E issues tab",
                  "state": "OPEN",
                  "stateReason": null,
                  "updatedAt": "2027-01-15T10:00:00Z",
                  "author": { "login": "penso" },
                  "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                  "labels": { "nodes": [
                    { "name": "ios", "color": "0A84FF" },
                    { "name": "IOS", "color": "ffffff" },
                    { "name": "bad-color", "color": "zzzzzz" }
                  ]},
                  "assignees": { "nodes": [{ "login": "penso" }, { "login": "PENSO" }] },
                  "comments": { "totalCount": 4 }
                }
              ]
            },
            "created": {
              "issueCount": 2,
              "nodes": [
                {
                  "number": 1408,
                  "title": "Add GitHub\u202E issues tab",
                  "state": "OPEN",
                  "updatedAt": "2027-01-15T10:00:00Z",
                  "author": { "login": "penso" },
                  "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } }
                },
                {
                  "number": 1389,
                  "title": "Surface VM owner",
                  "state": "CLOSED",
                  "stateReason": "COMPLETED",
                  "updatedAt": "2027-01-14T08:00:00Z",
                  "author": { "login": "penso" },
                  "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                  "labels": { "nodes": [] },
                  "assignees": { "nodes": [] },
                  "comments": { "totalCount": 2 }
                }
              ]
            }
          }
        }
        """#
        let lists = try IssueSearchAnswer.parse(
            GitHubResponse(status: 200, body: Data(json.utf8)),
            host: GitHubFixtures.host,
            now: GitHubFixtures.start
        )
        // Most recent first: #1408 (10:00), #1402 (09:00), #1389 (day before).
        #expect(lists.items.map(\.number) == [1408, 1402, 1389])
        #expect(lists.total == 5)

        let first = lists.items[0]
        #expect(first.title == "Add GitHub issues tab")
        #expect(first.url?.absoluteString == "https://github.com/sheprd-labs/sheprd/issues/1408")
        #expect(first.isAssignedToMe)
        #expect(first.isCreatedByMe)
        #expect(first.labels == [
            GitHubIssueLabel(name: "ios", color: "0a84ff"),
            GitHubIssueLabel(name: "bad-color", color: nil),
        ])
        #expect(first.assignees == ["penso"])
        #expect(first.commentCount == 4)
        #expect(first.issueBranch == "1408-add-github-issues-tab")

        let second = lists.items[1]
        #expect(!second.isAssignedToMe)
        #expect(!second.isCreatedByMe)

        let third = lists.items[2]
        #expect(third.state == .closed)
        #expect(third.stateReason == .completed)
        #expect(!third.isAssignedToMe)
        #expect(third.isCreatedByMe)
    }

    @Test func filterScopeSortAndSearchWorkTogether() throws {
        let oldest = GitHubFixtures.start.addingTimeInterval(-7200)
        let middle = GitHubFixtures.start.addingTimeInterval(-3600)
        let newest = GitHubFixtures.start
        let a = GitHubSearchIssue(
            host: GitHubFixtures.host, owner: "sheprd-labs", repo: "sheprd", number: 1408,
            title: "Issues tab on iOS", state: .open, author: "penso",
            labels: [GitHubIssueLabel(name: "ios", color: "0a84ff")], commentCount: 2, updatedAt: newest,
            isAssignedToMe: true, isCreatedByMe: true
        )
        let b = GitHubSearchIssue(
            host: GitHubFixtures.host, owner: "sheprd-labs", repo: "sheprd", number: 1402,
            title: "Unassigned bug", state: .open, author: "hubot",
            labels: [GitHubIssueLabel(name: "bug", color: "d73a4a")], commentCount: 9, updatedAt: middle
        )
        let c = GitHubSearchIssue(
            host: GitHubFixtures.host, owner: "sheprd-labs", repo: "herdr-site", number: 221,
            title: "Relay docs", state: .closed, stateReason: .completed, author: "monalisa",
            labels: [GitHubIssueLabel(name: "docs", color: "0075ca")], commentCount: 1, updatedAt: oldest,
            isAssignedToMe: true, isCreatedByMe: false
        )
        let lists = IssueLists(items: [a, b, c], states: [.open, .closed])

        // Default filter: open issues, all recent first.
        let defaultFiltered = lists.filtered(IssueFilter())
        #expect(defaultFiltered.items.map(\.number) == [1408, 1402])

        // Scope filter: Assigned to Me / Created by Me.
        #expect(lists.filtered(IssueFilter(states: [.open, .closed], scope: .assigned)).items.map(\.number) == [1408, 221])
        #expect(lists.filtered(IssueFilter(states: [.open, .closed], scope: .created)).items.map(\.number) == [1408])

        var repoFilter = IssueFilter(states: [.open, .closed], scope: .assigned, repository: "sheprd-labs/herdr-site")
        let roundTripped = try #require(IssueFilter(rawValue: repoFilter.rawValue))
        #expect(roundTripped == repoFilter)
        #expect(lists.filtered(roundTripped).items.map(\.number) == [221])

        // States can never become empty.
        repoFilter.states = []
        #expect(repoFilter.states == IssueFilter.openStates)

        let byComments = lists.sorted(.comments)
        #expect(byComments.items.map(\.number) == [1402, 1408, 221])

        let matched = lists.matching("#1408 ios")
        #expect(matched.items.map(\.number) == [1408])
        #expect(lists.owners.map(\.owner) == ["sheprd-labs"])
    }

    @Test func readerUsesLentTokenAndReportsNoAccount() async throws {
        let r = reader()
        let none = await r.issueLists(source: source(lending: false))
        #expect(none == .noAccount)

        lenders.answer("mac", GitHubFixtures.answer("tok-1"))
        let body = #"{"data":{"viewer":{"login":"ana"},"recent":{"issueCount":0,"nodes":[]},"assigned":{"issueCount":0,"nodes":[]},"created":{"issueCount":0,"nodes":[]}}}"#
        transport.enqueue(GitHubResponse(status: 200, body: Data(body.utf8)))
        let found = await r.issueLists(source: source(), repositories: ["sheprd-labs/sheprd"])
        if case let .found(lists) = found {
            #expect(lists.isEmpty)
        } else {
            Issue.record("Expected .found, got \(found)")
        }
    }
}
