import Foundation

/// Adds up several computers' usage summaries into one, counting each
/// machine once. Computers sync traces with each other, so one machine's
/// sessions can appear in several computers' summaries; each machine is
/// taken from the computer that reports the most tokens for it, and a
/// computer that also reports machines owned elsewhere is read again for
/// only its own machines, one host-filtered read each. Mirrored on Android
/// by `org.sheprd.model.UsageCombine`.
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

    /// What to add up: each computer's part, and the computers left out
    /// because their summary covers another window.
    public struct Plan: Sendable {
        public var parts: [(device: String, part: Part)]
        public var skipped: [String]
    }

    /// The combined summary and how much of the fleet it covers.
    public struct Combined: Equatable, Sendable {
        public var summary: UsageSummary?
        /// Computers whose every needed read is in the sum.
        public var counted: Int
        /// Whether the agent, model, or project lists may be off: a
        /// computer listed only its top ones, and the same model or project
        /// can rank low on each computer yet high in the sum. Machines and
        /// sessions belong to one part each, so their lists stay exact.
        public var approximate: Bool
    }

    /// The most shares a summary lists, as the server caps them.
    public static let maxShares = 24
    /// The most top sessions a summary lists, as the server caps them.
    public static let topSessions = 8

    /// Each machine's host id and the device that counts it: the one
    /// reporting the most tokens for it, the earlier one on a tie. Reads
    /// the uncapped machine list, so no machine is left without an owner;
    /// one missing from the capped token list counts as fewer tokens than
    /// any listed one.
    public static func owners(_ summaries: [(device: String, summary: UsageSummary)]) -> [String: String] {
        var best: [String: (device: String, tokens: Int64)] = [:]
        for (device, summary) in summaries {
            let tokens = Dictionary(summary.hosts.map { ($0.key, $0.tokens) }, uniquingKeysWith: max)
            for id in machineIDs(summary) {
                let used = tokens[id] ?? 0
                if let current = best[id], current.tokens >= used { continue }
                best[id] = (device, used)
            }
        }
        return best.mapValues(\.device)
    }

    /// What `device`'s all-machines `summary` adds, given `owners`.
    public static func part(of device: String, summary: UsageSummary, owners: [String: String]) -> Part {
        let ids = machineIDs(summary)
        let owned = ids.filter { owners[$0] == device }
        if owned.count == ids.count { return .whole }
        return owned.isEmpty ? .none : .hosts(owned)
    }

    /// What to add up from each computer's all-machines summary: those
    /// covering the latest window, each with its part.
    public static func plan(_ wholes: [(device: String, summary: UsageSummary)]) -> Plan {
        guard let latest = wholes.max(by: { $0.summary.until < $1.summary.until })?.summary else {
            return Plan(parts: [], skipped: [])
        }
        let fits = wholes.filter { sameWindow($0.summary, latest) }
        let owners = owners(fits)
        return Plan(
            parts: fits.map { ($0.device, part(of: $0.device, summary: $0.summary, owners: owners)) },
            skipped: wholes.filter { !sameWindow($0.summary, latest) }.map(\.device)
        )
    }

    /// Adds up what `plan` asks for: whole summaries from `wholes`, and each
    /// machine read on its own from `host`, which answers nil while unread.
    public static func combine(
        _ plan: Plan,
        wholes: [String: UsageSummary],
        host: (_ device: String, _ host: String) -> UsageSummary?
    ) -> Combined {
        var parts: [UsageSummary] = []
        var counted = 0
        for (device, part) in plan.parts {
            switch part {
            case .whole:
                if let summary = wholes[device] {
                    parts.append(summary)
                    counted += 1
                }
            case .hosts(let hosts):
                let read = hosts.compactMap { host(device, $0) }
                let fits = read.filter { summary in wholes[device].map { sameWindow(summary, $0) } ?? false }
                parts += fits
                if fits.count == hosts.count { counted += 1 }
            case .none:
                counted += 1
            }
        }
        let approximate = parts.count > 1 && parts.contains { summary in
            [summary.agents, summary.models, summary.projects].contains { $0.count >= maxShares }
        }
        return Combined(summary: merge(parts), counted: counted, approximate: approximate)
    }

    /// The sum of `summaries`, which must cover the same window and not
    /// share machines; nil for none. Several summaries leave the previous
    /// span empty, so no comparison shows: machines idle now are not in
    /// the plan, so their earlier use can't be counted once.
    public static func merge(_ summaries: [UsageSummary]) -> UsageSummary? {
        guard let latest = summaries.max(by: { $0.until < $1.until }) else { return nil }
        if summaries.count == 1 { return latest }
        var totals = UsageTotals()
        for summary in summaries {
            totals.add(summary.totals)
        }
        let series = mergedSeries(summaries.map(\.series))
        totals.active = Int64(series.filter { $0.tokens > 0 }.count)
        return UsageSummary(
            range: latest.range,
            since: latest.since,
            until: latest.until,
            bucket: latest.bucket,
            totals: totals,
            previous: UsageTotals(),
            series: series,
            agents: mergedShares(summaries.map(\.agents)),
            models: mergedShares(summaries.map(\.models)),
            hosts: mergedShares(summaries.map(\.hosts)),
            projects: mergedShares(summaries.map(\.projects)),
            sessions: mergedSessions(summaries.flatMap(\.sessions)),
            machines: mergedMachines(summaries.flatMap(\.machines))
        )
    }

    /// Whether two summaries' series have the same buckets, so their totals
    /// cover the same span: same range, bucket, and first and last start.
    static func sameWindow(_ a: UsageSummary, _ b: UsageSummary) -> Bool {
        a.range == b.range && a.bucket == b.bucket && a.series.count == b.series.count
            && a.series.first?.start == b.series.first?.start && a.series.last?.start == b.series.last?.start
    }

    /// Every machine a summary names: the uncapped machine list, and any
    /// with tokens the list lacks.
    private static func machineIDs(_ summary: UsageSummary) -> [String] {
        var seen = Set<String>()
        let ids = summary.machines.map(\.id) + summary.hosts.filter { $0.tokens > 0 }.map(\.key)
        return ids.filter { seen.insert($0).inserted }
    }

    /// Points summed by bucket start.
    static func mergedSeries(_ all: [[UsagePoint]]) -> [UsagePoint] {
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
        return byStart.keys.sorted().map { UsagePoint(start: $0, agents: byStart[$0] ?? []) }
    }

    /// Shares summed by key, ordered as the server orders them. A share is
    /// priced, as on the server, when any of its tokens has a known price.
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
                existing.priced = existing.priced || share.priced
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
