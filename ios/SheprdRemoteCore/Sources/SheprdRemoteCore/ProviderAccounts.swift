import Foundation

/// One LLM account, read on one or more computers.
public struct ProviderAccount: Equatable, Sendable {
    /// The reading shown for the account: the freshest one with numbers.
    public let reading: ProviderReading
    /// Indexes, into the snapshots passed to `ProviderAccounts.merge`, of the
    /// computers signed in to it; the first is the one `reading` came from.
    public let computers: [Int]

    public init(reading: ProviderReading, computers: [Int]) {
        self.reading = reading
        self.computers = computers
    }
}

/// Lists every LLM account across computers once, so an account signed in on
/// several computers is not repeated. Matches Android's `ProviderAccounts`.
public enum ProviderAccounts {
    /// Readings this much older than the freshest one for an account do not show it.
    private static let staleMs: UInt64 = 15 * 60_000

    /// Reset times this close apart belong to the same account.
    private static let resetToleranceMs: UInt64 = 2 * 60_000

    /// What identifies the account behind a reading: the provider and email
    /// when the provider reports one, otherwise the provider and the reset
    /// times of its started windows, which the provider's server sets per account.
    private struct AccountPrint {
        let provider: String
        let email: String?
        let resets: [String: UInt64]

        func matches(_ other: AccountPrint) -> Bool {
            guard provider == other.provider else { return false }
            if email != nil || other.email != nil { return email == other.email }
            guard Set(resets.keys) == Set(other.resets.keys) else { return false }
            return resets.allSatisfy { entry in
                guard let otherAt = other.resets[entry.key] else { return false }
                let gap = entry.value > otherAt ? entry.value - otherAt : otherAt - entry.value
                return gap <= ProviderAccounts.resetToleranceMs
            }
        }
    }

    /// `nil` when nothing identifies the account, so it is never merged.
    private static func accountPrint(of reading: ProviderReading) -> AccountPrint? {
        let email = reading.email?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if let email, !email.isEmpty {
            return AccountPrint(provider: reading.id, email: email, resets: [:])
        }
        var resets: [String: UInt64] = [:]
        for window in reading.windows where window.usedPercent > 0 {
            if let at = window.resetsAtMs { resets[window.label] = at }
        }
        guard !resets.isEmpty else { return nil }
        return AccountPrint(provider: reading.id, email: nil, resets: resets)
    }

    /// Whether `a` and `b` are readings of the same account.
    public static func sameAccount(_ a: ProviderReading, _ b: ProviderReading) -> Bool {
        guard let left = accountPrint(of: a), let right = accountPrint(of: b) else { return false }
        return left.matches(right)
    }

    private struct Group {
        let print: AccountPrint?
        var readings: [(computer: Int, reading: ProviderReading)]
    }

    /// Every account once, in the order first seen. An account on several
    /// computers shows the reading from the first computer about as fresh as
    /// the freshest, preferring readings with numbers. Snapshots that are
    /// missing or have usage turned off take no part.
    public static func merge(_ snapshots: [ProviderUsage?]) -> [ProviderAccount] {
        var groups: [Group] = []
        for (index, usage) in snapshots.enumerated() {
            guard let usage, usage.enabled else { continue }
            for reading in usage.providers {
                let found = accountPrint(of: reading)
                let existing = found.flatMap { found in
                    groups.firstIndex { $0.print?.matches(found) == true }
                }
                if let existing {
                    if !groups[existing].readings.contains(where: { $0.computer == index }) {
                        groups[existing].readings.append((index, reading))
                    }
                } else {
                    groups.append(Group(print: found, readings: [(index, reading)]))
                }
            }
        }
        return groups.map { group in
            let shown = pick(group.readings, snapshots: snapshots)
            let others = group.readings.map(\.computer).filter { $0 != shown.computer }
            return ProviderAccount(reading: shown.reading, computers: [shown.computer] + others)
        }
    }

    /// `accounts` ordered so overusing and tightest limits come first, keeping
    /// their order on ties.
    public static func sorted(_ accounts: [ProviderAccount], at now: Date = .now) -> [ProviderAccount] {
        accounts.enumerated().sorted { lhs, rhs in
            let lOver = lhs.element.reading.isOverusing(at: now)
            let rOver = rhs.element.reading.isOverusing(at: now)
            if lOver != rOver { return lOver }
            let lUrgency = lhs.element.reading.urgency(at: now)
            let rUrgency = rhs.element.reading.urgency(at: now)
            if lUrgency != rUrgency { return lUrgency > rUrgency }
            return lhs.offset < rhs.offset
        }.map(\.element)
    }

    private static func pick(
        _ readings: [(computer: Int, reading: ProviderReading)],
        snapshots: [ProviderUsage?]
    ) -> (computer: Int, reading: ProviderReading) {
        let withNumbers = readings.filter { $0.reading.hasNumbers }
        let candidates = withNumbers.isEmpty ? readings : withNumbers
        let updated = { (index: Int) -> UInt64 in snapshots[index]?.updatedMs ?? 0 }
        let freshest = candidates.map { updated($0.computer) }.max() ?? 0
        let floor = freshest > staleMs ? freshest - staleMs : 0
        return candidates.first { updated($0.computer) >= floor } ?? readings[0]
    }
}
