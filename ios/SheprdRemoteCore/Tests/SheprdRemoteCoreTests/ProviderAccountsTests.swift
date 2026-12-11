import Foundation
import SheprdRemoteCore
import Testing

struct ProviderAccountsTests {
    private let nowMs: UInt64 = 1_760_000_000_000
    private var resetMs: UInt64 { nowMs + 3 * 86_400_000 }

    private func claude(_ email: String?, used: Double = 15) -> ProviderReading {
        ProviderReading(
            id: "claude",
            name: "Claude",
            email: email,
            windows: [UsageWindow(kind: .weekly, label: "Weekly", usedPercent: used, resetsAtMs: resetMs, lengthSeconds: 604_800)]
        )
    }

    private func antigravity(resetAt: UInt64, used: Double = 92) -> ProviderReading {
        ProviderReading(
            id: "antigravity",
            name: "Antigravity",
            windows: [
                UsageWindow(kind: .named, label: "Claude/GPT weekly", usedPercent: 0),
                UsageWindow(kind: .weekly, label: "Gemini weekly", usedPercent: used, resetsAtMs: resetAt, lengthSeconds: 604_800),
            ]
        )
    }

    private func usage(_ updatedMs: UInt64, _ readings: ProviderReading...) -> ProviderUsage {
        ProviderUsage(updatedMs: updatedMs, providers: readings)
    }

    @Test func sameEmailListsOnceAcrossComputers() {
        let mac = usage(nowMs - 60_000, claude("Me@Example.com"))
        let mini = usage(nowMs, claude("me@example.com"), claude("work@example.com"))

        let accounts = ProviderAccounts.merge([mac, mini])

        #expect(accounts.map(\.reading.email) == ["Me@Example.com", "work@example.com"])
        #expect(accounts.map(\.computers) == [[0, 1], [1]])
    }

    @Test func freshestReadingIsShown() {
        let stale = usage(nowMs - 3_600_000, claude("me@example.com", used: 5))
        let fresh = usage(nowMs, claude("me@example.com", used: 15))

        let accounts = ProviderAccounts.merge([stale, fresh])

        #expect(accounts.count == 1)
        #expect(accounts.first?.reading.windows.first?.usedPercent == 15)
        #expect(accounts.first?.computers == [1, 0])
    }

    @Test func accountsWithoutEmailMatchByResetTimes() {
        let mac = usage(nowMs, antigravity(resetAt: resetMs))
        let mini = usage(nowMs, antigravity(resetAt: resetMs + 50_000, used: 91))
        let other = usage(nowMs, antigravity(resetAt: resetMs + 86_400_000))

        let accounts = ProviderAccounts.merge([mac, mini, other])

        #expect(accounts.map(\.computers) == [[0, 1], [2]])
        let unstarted = antigravity(resetAt: resetMs, used: 0)
        #expect(!ProviderAccounts.sameAccount(unstarted, unstarted))
    }

    @Test func disabledOrMissingSnapshotsTakeNoPart() {
        let off = ProviderUsage(enabled: false, updatedMs: nowMs, providers: [claude("me@example.com")])
        let on = usage(nowMs - 60_000, claude("me@example.com"))

        let accounts = ProviderAccounts.merge([nil, off, on])

        #expect(accounts.map(\.computers) == [[2]])
    }

    @Test func sortedPutsOverusingFirst() {
        let mac = usage(nowMs, claude("calm@example.com", used: 1), claude("busy@example.com", used: 95))
        let now = Date(timeIntervalSince1970: Double(nowMs) / 1000)

        let sorted = ProviderAccounts.sorted(ProviderAccounts.merge([mac]), at: now)

        #expect(sorted.first?.reading.email == "busy@example.com")
    }

    @Test func summaryCountsSharedAccountOnce() {
        let mac = usage(nowMs, claude("me@example.com", used: 92), antigravity(resetAt: resetMs))
        let mini = usage(nowMs, claude("me@example.com", used: 92), antigravity(resetAt: resetMs))

        let summary = ProviderUsageSummary(
            snapshots: [mac, mini],
            at: Date(timeIntervalSince1970: Double(nowMs) / 1000)
        )

        #expect(summary.connected == 2)
        #expect(summary.overusing == 2)
    }
}
