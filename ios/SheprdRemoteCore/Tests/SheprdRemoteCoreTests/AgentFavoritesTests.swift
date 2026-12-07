import Foundation
import Testing
@testable import SheprdRemoteCore

/// Favorites list first, in a section of their own, whatever the order.
struct AgentFavoritesTests {
    private struct Row {
        var name: String
        var status: Home.AgentStatus = .idle
        var age: TimeInterval?
        var group = "g"
        var favorite = false
    }

    private static func sections(_ sort: AgentSort, _ rows: [Row]) -> [(String, [String])] {
        sort.sections(of: rows) { row in
            AgentSort.Facts(status: row.status, date: row.age.map { Date(timeIntervalSince1970: 1_000_000 - $0) },
                            title: row.name, group: row.group, groupTitle: "title \(row.group)", favorite: row.favorite)
        }
        .map { ($0.id, $0.items.map(\.name)) }
    }

    private static let rows = [
        Row(name: "asking", status: .blocked, age: 1, group: "a"),
        Row(name: "starred idle", status: .idle, age: 50, group: "b", favorite: true),
        Row(name: "working", status: .working, age: 2, group: "b"),
        Row(name: "starred asking", status: .blocked, age: 5, group: "a", favorite: true),
    ]

    @Test(arguments: AgentSort.allCases)
    func favoritesComeFirstInEveryOrder(_ sort: AgentSort) {
        let sections = Self.sections(sort, Self.rows)
        #expect(sections.first?.0 == AgentSort.favoritesID)
        #expect(sections.first?.1 == ["starred asking", "starred idle"], "the newest first")
        let rest = sections.dropFirst().flatMap(\.1)
        #expect(!rest.contains { $0.hasPrefix("starred") }, "a favorite lists once")
        #expect(Set(rest) == ["asking", "working"])
    }

    @Test func theOtherSectionsKeepTheirOrder() {
        #expect(Self.sections(.priority, Self.rows).map(\.0) == [AgentSort.favoritesID, "blocked", "working"])
        #expect(Self.sections(.workspace, Self.rows).map(\.0) == [AgentSort.favoritesID, "a", "b"])
    }

    @Test func noFavoritesNoSection() {
        let rows = Self.rows.map { Row(name: $0.name, status: $0.status, age: $0.age, group: $0.group) }
        #expect(!Self.sections(.recent, rows).contains { $0.0 == AgentSort.favoritesID })
    }

    @Test func onlyFavoritesLeaveNoEmptySections() {
        let rows = [Row(name: "a", favorite: true), Row(name: "b", status: .done, favorite: true)]
        #expect(Self.sections(.priority, rows).map(\.0) == [AgentSort.favoritesID])
    }
}

/// The computer marks starred rows in its home, which the Rust fixture
/// writes.
struct AgentFavoritesWireTests {
    @Test func homeMarksStarredChatsAndTerminalAgents() throws {
        guard case let .home(home) = try WireTests.event("home") else { Issue.record("not home"); return }
        let workspace = try #require(home.workspaces.first)
        #expect(workspace.chats.first { $0.pane == "p1" }?.favorite == true)
        #expect(workspace.chats.first { $0.pane == "p3" }?.favorite == nil, "unstarred rows leave it out")
        #expect(workspace.terminals.first?.agent?.favorite == true)
    }
}

struct PendingFavoritesTests {
    @Test func togglesOptimisticallyAndSettlesOnlyAfterConfirmation() {
        var pending = PendingFavorites<String>()
        #expect(!pending.favorite(for: "d1/p1", server: false))

        let (token, shouldStart) = pending.begin("d1/p1", favorite: true)
        #expect(shouldStart)
        let claimed = pending.takeNext(for: "d1/p1")
        #expect(claimed == .init(favorite: true, token: token))
        #expect(pending.favorite(for: "d1/p1", server: false))

        // While the write is in flight, a stale non-matching home does not clear it.
        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in false })
        #expect(pending.favorite(for: "d1/p1", server: false))

        // Confirming before home catches up keeps the override until home reports true.
        let keepGoing = pending.complete("d1/p1", token: token, matchesServer: false)
        #expect(!keepGoing)
        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in false })
        #expect(pending.favorite(for: "d1/p1", server: false))

        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in true })
        #expect(!pending.favorite(for: "d1/p1", server: false))
    }

    @Test func quickReversalCoalescesAndStaysProtectedAcrossDelayedHomes() {
        var pending = PendingFavorites<String>()
        let (first, startFirst) = pending.begin("d1/p1", favorite: true)
        #expect(startFirst)
        let claimedFirst = pending.takeNext(for: "d1/p1")
        #expect(claimedFirst == .init(favorite: true, token: first))

        // Reverse while the first write is still pending: reuses the active loop.
        let (second, startSecond) = pending.begin("d1/p1", favorite: false)
        #expect(!startSecond)
        #expect(!pending.favorite(for: "d1/p1", server: true))

        // A delayed unstarred home must not clear the second tap before its request starts.
        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in false })
        #expect(!pending.favorite(for: "d1/p1", server: true))

        // First request finishes -> loop claims and sends the second tap.
        let afterFirst = pending.complete("d1/p1", token: first, matchesServer: false)
        #expect(afterFirst)
        let claimedSecond = pending.takeNext(for: "d1/p1")
        #expect(claimedSecond == .init(favorite: false, token: second))

        // Even if the first request's starred home arrives now, UI stays unstarred.
        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in true })
        #expect(!pending.favorite(for: "d1/p1", server: true))

        // Second request finishes before its matching home arrives: stays protected across starred home.
        let afterSecond = pending.complete("d1/p1", token: second, matchesServer: true)
        #expect(!afterSecond)
        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in true })
        #expect(!pending.favorite(for: "d1/p1", server: true))

        // Once home settles on false, the override clears so later changes from other devices show.
        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in false })
        #expect(pending.favorite(for: "d1/p1", server: true))
    }

    @Test func coalescedWriteDropsAtOnceWhenMatchingHomeArrivedBeforeReply() {
        var pending = PendingFavorites<String>()
        let (first, _) = pending.begin("d1/p1", favorite: true)
        _ = pending.takeNext(for: "d1/p1")
        let (second, _) = pending.begin("d1/p1", favorite: false)

        // First write completes, loop claims second write.
        _ = pending.complete("d1/p1", token: first, matchesServer: false)
        _ = pending.takeNext(for: "d1/p1")

        // The second write's matching home arrives before its HTTP reply returns.
        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in false })
        let keepGoing = pending.complete("d1/p1", token: second, matchesServer: true)
        #expect(!keepGoing)

        // Override is cleared at once so a later change from another device is not hidden.
        #expect(pending.favorite(for: "d1/p1", server: true))
    }

    @Test func failureRevertsOnlyLatestToken() {
        var pending = PendingFavorites<String>()
        let (first, _) = pending.begin("d1/p1", favorite: true)
        let (second, _) = pending.begin("d1/p1", favorite: false)

        // Late failure from the superseded tap keeps the loop going for the newer tap.
        let keepAfterFirst = pending.fail("d1/p1", token: first)
        #expect(keepAfterFirst)
        #expect(!pending.favorite(for: "d1/p1", server: true))

        let keepAfterSecond = pending.fail("d1/p1", token: second)
        #expect(!keepAfterSecond)
        #expect(pending.favorite(for: "d1/p1", server: true))
    }

    @Test func settleDropsMissingPaneAndForgetDropsDevice() {
        var pending = PendingFavorites<String>()
        _ = pending.begin("d1/p1", favorite: true)
        _ = pending.begin("d2/p2", favorite: true)

        pending.settle(where: { $0.hasPrefix("d1/") }, serverState: { _ in nil })
        #expect(!pending.favorite(for: "d1/p1", server: false))
        #expect(pending.favorite(for: "d2/p2", server: false))

        pending.forget { $0.hasPrefix("d2/") }
        #expect(!pending.favorite(for: "d2/p2", server: false))
    }
}
