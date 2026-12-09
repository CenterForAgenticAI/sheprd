import Foundation
@testable import SheprdRemoteCore
import Testing

struct UsageCombineTests {
    private static func summary(
        hosts: [(String, Int64)],
        series: [(Int64, Int64)],
        sessions: [(String, Int64)] = [],
        until: Int64 = 1000
    ) -> UsageSummary {
        let processed = hosts.reduce(0) { $0 + $1.1 }
        return UsageSummary(
            range: .week,
            since: series.first?.0 ?? 0,
            until: until,
            bucket: .day,
            totals: UsageTotals(processed: processed, cost: UsageCost(output: Double(processed)), sessions: Int64(sessions.count), active: 1),
            previous: UsageTotals(processed: 1, active: 2),
            series: series.map { UsagePoint(start: $0.0, agents: $0.1 > 0 ? [UsageAgentPoint(agent: "claude", tokens: $0.1, cost: 1)] : []) },
            agents: [UsageShare(key: "claude", label: "claude", tokens: processed, cost: Double(processed))],
            hosts: hosts.map { UsageShare(key: $0.0, label: $0.0, tokens: $0.1, cost: Double($0.1)) },
            sessions: sessions.map { UsageSession(id: $0.0, agent: "claude", host: "", tokens: $0.1, cost: Double($0.1)) },
            machines: hosts.map { UsageMachine(id: $0.0, label: $0.0) }
        )
    }

    @Test func eachMachineIsOwnedByTheComputerWithTheMostOfIt() {
        let a = Self.summary(hosts: [("a", 100), ("b", 10)], series: [])
        let b = Self.summary(hosts: [("b", 50)], series: [])
        let owners = UsageCombine.owners([("A", a), ("B", b)])
        #expect(owners == ["a": "A", "b": "B"])
        #expect(UsageCombine.part(of: "A", summary: a, owners: owners) == .hosts(["a"]))
        #expect(UsageCombine.part(of: "B", summary: b, owners: owners) == .whole)
    }

    @Test func aComputerWithOnlySyncedMachinesAddsNothing() {
        let a = Self.summary(hosts: [("a", 100)], series: [])
        let b = Self.summary(hosts: [("a", 100)], series: [])
        let owners = UsageCombine.owners([("A", a), ("B", b)])
        #expect(owners == ["a": "A"])
        #expect(UsageCombine.part(of: "B", summary: b, owners: owners) == UsageCombine.Part.none)
    }

    @Test func mergeSumsTotalsSeriesAndShares() throws {
        let a = Self.summary(hosts: [("a", 30)], series: [(1, 10), (2, 20)], sessions: [("s1", 30)])
        let b = Self.summary(hosts: [("b", 5)], series: [(2, 5), (3, 0)], sessions: [("s2", 5), ("s1", 30)], until: 2000)
        let merged = try #require(UsageCombine.merge([a, b]))
        #expect(merged.totals.processed == 35)
        #expect(merged.totals.cost.total == 35)
        #expect(merged.totals.sessions == 3)
        #expect(merged.until == 2000)
        // Both series are two buckets long, so the merge keeps the latest two.
        #expect(merged.series.map(\.start) == [2, 3])
        #expect(merged.series[0].tokens == 25)
        #expect(merged.totals.active == 1)
        #expect(merged.previous.processed == 2)
        #expect(merged.previous.active == 2)
        #expect(merged.agents.map(\.tokens) == [35])
        #expect(merged.hosts.map(\.key) == ["a", "b"])
        #expect(merged.machineCount == 2)
        #expect(merged.sessions.map(\.id) == ["s1", "s2"])
        #expect(merged.machines.map(\.id) == ["a", "b"])
    }

    @Test func mergeOfOneIsItself() {
        let a = Self.summary(hosts: [("a", 30)], series: [(1, 10)])
        #expect(UsageCombine.merge([a]) == a)
        #expect(UsageCombine.merge([]) == nil)
    }
}
