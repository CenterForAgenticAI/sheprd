import Foundation
@testable import SheprdRemoteCore
import Testing

struct UsageCombineTests {
    /// A summary whose listed hosts used `hosts` tokens, with `unlisted`
    /// machines past the capped token list, over buckets `starts`.
    private static func summary(
        hosts: [(String, Int64)],
        unlisted: [String] = [],
        starts: [Int64] = [1, 2],
        perBucket: Int64 = 0,
        sessions: [(String, Int64)] = [],
        projects: Int = 1,
        until: Int64 = 1000
    ) -> UsageSummary {
        let processed = hosts.reduce(0) { $0 + $1.1 }
        return UsageSummary(
            range: .week,
            since: starts.first ?? 0,
            until: until,
            bucket: .day,
            totals: UsageTotals(processed: processed, cost: UsageCost(output: Double(processed)), sessions: Int64(sessions.count), active: 1),
            previous: UsageTotals(processed: 1, active: 2),
            series: starts.map {
                UsagePoint(start: $0, agents: perBucket > 0 ? [UsageAgentPoint(agent: "claude", tokens: perBucket, cost: 1)] : [])
            },
            agents: [UsageShare(key: "claude", label: "claude", tokens: processed, cost: Double(processed))],
            hosts: hosts.map { UsageShare(key: $0.0, label: $0.0, tokens: $0.1, cost: Double($0.1)) },
            projects: (0..<projects).map { UsageShare(key: "p\($0)", label: "p\($0)", tokens: 1, cost: 1) },
            sessions: sessions.map { UsageSession(id: $0.0, agent: "claude", host: "", tokens: $0.1, cost: Double($0.1)) },
            machines: (hosts.map(\.0) + unlisted).map { UsageMachine(id: $0, label: $0) }
        )
    }

    @Test func eachMachineIsOwnedByTheComputerWithTheMostOfIt() {
        let a = Self.summary(hosts: [("a", 100), ("b", 10)])
        let b = Self.summary(hosts: [("b", 50)])
        let owners = UsageCombine.owners([("A", a), ("B", b)])
        #expect(owners == ["a": "A", "b": "B"])
        #expect(UsageCombine.part(of: "A", summary: a, owners: owners) == .hosts(["a"]))
        #expect(UsageCombine.part(of: "B", summary: b, owners: owners) == .whole)
    }

    @Test func aComputerWithOnlySyncedMachinesAddsNothing() {
        let a = Self.summary(hosts: [("a", 100)])
        let b = Self.summary(hosts: [("a", 100)])
        let owners = UsageCombine.owners([("A", a), ("B", b)])
        #expect(owners == ["a": "A"])
        #expect(UsageCombine.part(of: "B", summary: b, owners: owners) == UsageCombine.Part.none)
    }

    @Test func machinesPastTheTokenListCapAreOwnedOnce() {
        // A lists "x" only in its uncapped machine list; B lists it with tokens.
        let a = Self.summary(hosts: [("a", 100)], unlisted: ["x"])
        let b = Self.summary(hosts: [("x", 5)])
        let owners = UsageCombine.owners([("A", a), ("B", b)])
        #expect(owners["x"] == "B")
        #expect(UsageCombine.part(of: "A", summary: a, owners: owners) == .hosts(["a"]))
    }

    @Test func missingMachineReadsAreNotCounted() {
        let a = Self.summary(hosts: [("a", 100), ("b", 10)])
        let b = Self.summary(hosts: [("b", 50)])
        let plan = UsageCombine.plan([("A", a), ("B", b)])
        let unread = UsageCombine.combine(plan, wholes: ["A": a, "B": b]) { _, _ in nil }
        #expect(unread.counted == 1)
        #expect(unread.summary?.totals.processed == 50)
        let hostA = Self.summary(hosts: [("a", 100)])
        let read = UsageCombine.combine(plan, wholes: ["A": a, "B": b]) { device, host in
            device == "A" && host == "a" ? hostA : nil
        }
        #expect(read.counted == 2)
        #expect(read.summary?.totals.processed == 150)
    }

    @Test func summariesOfAnotherWindowAreSkipped() {
        let a = Self.summary(hosts: [("a", 10)], starts: [2, 3], until: 2000)
        let old = Self.summary(hosts: [("b", 10)], starts: [1, 2], until: 1000)
        let plan = UsageCombine.plan([("A", a), ("B", old)])
        #expect(plan.skipped == ["B"])
        let combined = UsageCombine.combine(plan, wholes: ["A": a, "B": old]) { _, _ in nil }
        #expect(combined.counted == 1)
        #expect(combined.summary == a)
    }

    @Test func mergeSumsTotalsSeriesAndShares() throws {
        let a = Self.summary(hosts: [("a", 30)], perBucket: 10, sessions: [("s1", 30)])
        let b = Self.summary(hosts: [("b", 5)], perBucket: 5, sessions: [("s2", 5)], until: 2000)
        let merged = try #require(UsageCombine.merge([a, b]))
        #expect(merged.totals.processed == 35)
        #expect(merged.totals.cost.total == 35)
        #expect(merged.totals.sessions == 2)
        #expect(merged.until == 2000)
        #expect(merged.series.map(\.start) == [1, 2])
        #expect(merged.series[0].tokens == 15)
        #expect(merged.totals.active == 2)
        // The previous span can't be counted once, so no comparison shows.
        #expect(merged.previous.processed == 0)
        #expect(merged.agents.map(\.tokens) == [35])
        #expect(merged.hosts.map(\.key) == ["a", "b"])
        #expect(merged.machineCount == 2)
        #expect(merged.sessions.map(\.id) == ["s1", "s2"])
        #expect(merged.machines.map(\.id) == ["a", "b"])
    }

    @Test func aShareIsPricedWhenAnyPartIsPriced() {
        let merged = UsageCombine.mergedShares([
            [UsageShare(key: "claude", label: "claude", tokens: 5, cost: 2, priced: true)],
            [UsageShare(key: "claude", label: "claude", tokens: 5, cost: 0, priced: false)],
        ])
        #expect(merged.first?.priced == true)
    }

    @Test func cappedListsMarkTheSumApproximate() {
        let a = Self.summary(hosts: [("a", 1)], projects: UsageCombine.maxShares)
        let b = Self.summary(hosts: [("b", 1)])
        let plan = UsageCombine.plan([("A", a), ("B", b)])
        #expect(UsageCombine.combine(plan, wholes: ["A": a, "B": b]) { _, _ in nil }.approximate)
        let alone = UsageCombine.plan([("A", a)])
        #expect(!UsageCombine.combine(alone, wholes: ["A": a]) { _, _ in nil }.approximate)
    }

    @Test func mergeOfOneIsItself() {
        let a = Self.summary(hosts: [("a", 30)])
        #expect(UsageCombine.merge([a]) == a)
        #expect(UsageCombine.merge([]) == nil)
    }
}
