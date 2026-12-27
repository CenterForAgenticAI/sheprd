import Foundation
import Testing
@testable import SheprdGitHub

/// Pull requests read by address: those a chat mentions, in no list.
struct PullRequestLookupTests {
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

    private var source: Lenders { Lenders(lenders: [GitHubFixtures.lender("mac")], fetch: lenders.fetch) }

    private func target(_ number: UInt64, owner: String = "acme", repo: String = "app") -> PullRequestTarget {
        PullRequestTarget(host: GitHubFixtures.host, owner: owner, repo: repo, number: number)
    }

    private static func node(_ number: Int, state: String = "OPEN", repo: String = "app") -> String {
        #"{"number":\#(number),"title":"PR \#(number)","state":"\#(state)","isDraft":false,"headRefName":"b","repository":{"name":"\#(repo)","owner":{"login":"acme"}}}"#
    }

    private static func answer(_ fields: String, errors: String = "") -> GitHubResponse {
        GitHubResponse(status: 200, body: Data(#"{"data":{"repository":\#(fields)}\#(errors)}"#.utf8))
    }

    private static let notFound = #","errors":[{"type":"NOT_FOUND","message":"gone"}]"#

    @Test func namesAndNumbersTravelAsVariables() throws {
        let query = PullRequestLookupQuery(owner: "acme", repo: "app", numbers: [755, 7])
        let body = try #require(try JSONSerialization.jsonObject(with: query.body) as? [String: Any])
        let variables = try #require(body["variables"] as? [String: Any])
        #expect(variables["owner"] as? String == "acme")
        #expect(variables["p0"] as? Int == 755)
        #expect(variables["p1"] as? Int == 7)
        let text = try #require(body["query"] as? String)
        #expect(text.contains("$p0: Int!"))
        #expect(!text.contains("acme") && !text.contains("755"))
    }

    @Test func batchesAreBoundedWithoutRepeats() {
        let batches = PullRequestLookupQuery.batches(owner: "o", repo: "r", numbers: [0, .max] + (1...25) + [1])
        #expect(batches.map(\.numbers.count) == [20, 5])
        #expect(batches.flatMap(\.numbers) == Array(1...25))
    }

    @Test func aMissingOneLeavesTheOthers() async {
        lenders.answer("mac", GitHubFixtures.answer("t1"))
        transport.enqueue(Self.answer(#"{"p0":\#(Self.node(1, state: "MERGED")),"p1":null,"p2":\#(Self.node(3, state: "CLOSED"))}"#, errors: Self.notFound))
        let found = await reader().pullRequests([target(1), target(2), target(3, owner: "Acme")], source: source)
        #expect(found.map(\.number) == [1, 3])
        #expect(found.map(\.tone) == [.merged, .attention])
        #expect(transport.requests.count == 1)
    }

    @Test func aRenamedRepositoryStillAnswersForTheNameAsked() async {
        lenders.answer("mac", GitHubFixtures.answer("t1"))
        transport.enqueue(Self.answer(#"{"p0":\#(Self.node(1, repo: "renamed"))}"#))
        let found = await reader().pullRequests([target(1)], source: source)
        #expect(found.map(\.repository) == ["acme/app"])
    }

    /// The phone's own sign-in may not reach a private repository a
    /// computer's token does.
    @Test func aRepositoryTheOwnSignInCannotReadIsReadWithALentToken() async throws {
        try GitHubSignInStore(vault: vault).save(SignInFixtures.credential())
        lenders.answer("mac", GitHubFixtures.answer("t1"))
        transport.enqueue(Self.answer("null", errors: Self.notFound))
        transport.enqueue(Self.answer(#"{"p0":\#(Self.node(1))}"#))
        let found = await reader().pullRequests([target(1)], source: source)
        #expect(found.map(\.number) == [1])
        #expect(transport.requests.map { $0.value(forHTTPHeaderField: "Authorization") } == ["Bearer ghu_a1", "Bearer t1"])
    }

    @Test func nothingIsReadWithoutAnAccount() async {
        let found = await reader().pullRequests([target(1)], source: Lenders(lenders: [], fetch: lenders.fetch))
        #expect(found.isEmpty)
        #expect(transport.requests.isEmpty)
    }

    private func pull(_ number: UInt64, state: GitHubPullRequest.State = .open) -> GitHubSearchPull {
        GitHubSearchPull(host: GitHubFixtures.host, owner: "acme", repo: "app", number: number, title: "t", state: state, headRefName: "b")
    }

    /// A merged one is not read again, so making room must not drop it
    /// while its chat shows.
    @Test func makingRoomKeepsTheShownChatsMergedOnes() {
        var kept = MentionedPulls()
        let limit = UInt64(MentionedPulls.limit)
        kept.keep([pull(1, state: .merged)] + (2...limit).map { pull($0) }, shown: [])
        #expect(kept[target(2)] != nil)
        kept.keep([pull(limit + 1)], shown: [target(1, owner: "Acme"), target(limit + 1)])
        #expect(kept[target(1)]?.state == .merged)
        #expect(kept[target(limit + 1)] != nil)
        #expect(kept[target(2)] == nil)
    }

    @Test func aListReadReplacesAMentionedOne() {
        var kept = MentionedPulls()
        kept.keep([pull(1), pull(2)], shown: [])
        kept.drop(in: PullRequestLists(mine: [pull(1)]))
        #expect(kept[target(1)] == nil)
        #expect(kept[target(2)] != nil)
    }
}
