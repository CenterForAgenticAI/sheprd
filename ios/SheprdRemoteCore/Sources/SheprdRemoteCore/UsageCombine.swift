import Foundation

/// Adds up several computers' usage summaries into one, counting each
/// machine once. Computers sync traces with each other, so one machine's
/// sessions can appear in several computers' summaries; each machine is
/// taken from the computer that reports the most tokens for it, and a
/// computer that also reports machines owned elsewhere is read again for
/// only its own machines, one host-filtered read each.
public enum UsageCombine {
    /// What one computer adds to the combined summary.
    public enum Part: Equatable, Sendable {
        /// Its whole summary: every machine in it is its own to count.
        case whole
        /// Only these machines, each read on its own with a host filter.
        case hosts([String])
        /// Nothing: every machine in it is counted from another computer.
        case none
    }

    /// The most shares a combined list keeps, as the server does.
    public static let maxShares = 24
    /// The most top sessions a combined summary keeps, as the server does.
    public static let topSessions = 8

    /// Each machine's host id and the device that counts it: the one
    /// reporting the most tokens for it, the earlier one on a tie.
    public static func owners(_ summaries: [(device: String, summary: UsageSummary)]) -> [String: String] {
        var best: [String: (device: String, tokens: Int64)] = [:]
        for (device, summary) in summaries {
            for host in summary.hosts where host.tokens > 0 {
                if let current = best[host.key], current.tokens >= host.tokens { continue }
                best[host.key] = (device, host.tokens)
            }
        }
        return best.mapValues(\.device)
    }

    /// What `device`'s all-machines `summary` adds, given `owners`.
    public static func part(of device: String, summary: UsageSummary, owners: [String: String]) -> Part {
        let used = summary.hosts.filter { $0.tokens > 0 }.map(\.key)
        let owned = used.filter { owners[$0] == device }
        if owned.count == used.count { return .whole }
        return owned.isEmpty ? .none : .hosts(owned)
    }

    /// The sum of `summaries`, which must not share machines; nil for none.
    public static func merge(_ summaries: [UsageSummary]) -> UsageSummary? {
        guard let latest = summaries.max(by: { $0.until < $1.until }) else { return nil }
        if summaries.count == 1 { return latest }
        var totals = UsageTotals()
        var previous = UsageTotals()
        for summary in summaries {
            totals.add(summary.totals)
            previous.add(summary.previous)
        }
        let series = mergedSeries(summaries.map(\.series))
        totals.active = Int64(series.filter { $0.tokens > 0 }.count)
        previous.active = summaries.map(\.previous.active).max() ?? 0
        return UsageSummary(
            range: latest.range,
            since: series.first?.start ?? latest.since,
            until: latest.until,
            bucket: latest.bucket,
            totals: totals,
            previous: previous,
            series: series,
            agents: mergedShares(summaries.map(\.agents)),
            models: mergedShares(summaries.map(\.models)),
            hosts: mergedShares(summaries.map(\.hosts)),
            projects: mergedShares(summaries.map(\.projects)),
            sessions: mergedSessions(summaries.flatMap(\.sessions)),
            machines: mergedMachines(summaries.flatMap(\.machines))
        )
    }

    /// Points summed by bucket start, keeping as many of the latest buckets
    /// as the longest series has, so a computer read a bucket later than
    /// another does not widen the range.
    static func mergedSeries(_ all: [[UsagePoint]]) -> [UsagePoint] {
        let length = all.map(\.count).max() ?? 0
        var byStart: [Int64: [UsageAgentPoint]] = [:]
        for series in all {
            for point in series {
                var agents = byStart[point.start] ?? []
                for share in point.agents {
                    if let index = agents.firstIndex(where: { $0.agent == share.agent }) {
                        agents[index].tokens += share.tokens
                        agents[index].cost += share.cost
                    } else {
                        agents.append(share)
                    }
                }
                byStart[point.start] = agents
            }
        }
        let points = byStart.keys.sorted().map { UsagePoint(start: $0, agents: byStart[$0] ?? []) }
        return Array(points.suffix(length))
    }

    /// Shares summed by key, ordered as the server orders them.
    static func mergedShares(_ all: [[UsageShare]]) -> [UsageShare] {
        var merged: [String: UsageShare] = [:]
        for shares in all {
            for share in shares {
                guard var existing = merged[share.key] else {
                    merged[share.key] = share
                    continue
                }
                existing.tokens += share.tokens
                existing.cost += share.cost
                existing.priced = existing.priced && share.priced
                existing.agent = existing.agent ?? share.agent
                merged[share.key] = existing
            }
        }
        let sorted = merged.values.filter { $0.tokens > 0 }.sorted { a, b in
            if a.cost != b.cost { return a.cost > b.cost }
            if a.tokens != b.tokens { return a.tokens > b.tokens }
            return a.key < b.key
        }
        return Array(sorted.prefix(maxShares))
    }

    /// The heaviest sessions, each once.
    static func mergedSessions(_ sessions: [UsageSession]) -> [UsageSession] {
        var byID: [String: UsageSession] = [:]
        for session in sessions where (byID[session.id]?.tokens ?? -1) < session.tokens {
            byID[session.id] = session
        }
        let sorted = byID.values.sorted { a, b in
            if a.cost != b.cost { return a.cost > b.cost }
            if a.tokens != b.tokens { return a.tokens > b.tokens }
            return a.id < b.id
        }
        return Array(sorted.prefix(topSessions))
    }

    /// Every machine once, in the order first seen.
    static func mergedMachines(_ machines: [UsageMachine]) -> [UsageMachine] {
        var seen = Set<String>()
        return machines.filter { seen.insert($0.id).inserted }
    }
}

extension UsageTotals {
    /// Adds `other` to these totals, except the active bucket count, which
    /// cannot be summed across computers.
    mutating func add(_ other: UsageTotals) {
        tokens.input += other.tokens.input
        tokens.cacheWrite5m += other.tokens.cacheWrite5m
        tokens.cacheWrite1h += other.tokens.cacheWrite1h
        tokens.cacheRead += other.tokens.cacheRead
        tokens.output += other.tokens.output
        tokens.reasoning += other.tokens.reasoning
        processed += other.processed
        cost.input += other.cost.input
        cost.cacheWrite += other.cost.cacheWrite
        cost.cacheRead += other.cost.cacheRead
        cost.output += other.cost.output
        fastCost += other.fastCost
        fastPremium += other.fastPremium
        cacheSavings += other.cacheSavings
        unpriced += other.unpriced
        sessions += other.sessions
    }
}
