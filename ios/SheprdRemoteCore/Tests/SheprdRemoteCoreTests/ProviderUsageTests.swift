import Foundation
import SheprdRemoteCore
import Testing

struct ProviderUsageTests {
    @Test func decodesWirePayloadAndUnknownWindowKind() throws {
        let json = """
        {
          "enabled": true,
          "updated_ms": 1760000000000,
          "busy": false,
          "providers": [
            {
              "id": "claude",
              "name": "Claude",
              "email": "dev@example.com",
              "plan": "Max",
              "windows": [
                {
                  "kind": "weekly",
                  "label": "Weekly",
                  "used_percent": 84.25,
                  "resets_at_ms": 1760300000000,
                  "length_seconds": 604800
                },
                {
                  "kind": "future_window_type",
                  "label": "Opus",
                  "used_percent": 50.0
                }
              ],
              "balances": [
                {
                  "label": "Extra",
                  "text": "$12.50 of $50.00",
                  "remaining_percent": 75.0
                }
              ],
              "dashboard_url": "https://claude.ai/settings/usage"
            }
          ]
        }
        """
        let decoded = try JSONDecoder().decode(ProviderUsage.self, from: Data(json.utf8))
        #expect(decoded.enabled)
        #expect(decoded.providers.count == 1)
        let claude = try #require(decoded.providers.first)
        #expect(claude.id == "claude")
        #expect(claude.plan == "Max")
        #expect(claude.windows.count == 2)
        #expect(claude.windows[0].kind == .weekly)
        #expect(claude.windows[0].percentUsed == 84)
        #expect(claude.windows[0].percentLeft == 16)
        #expect(claude.windows[1].kind == .named)
        #expect(claude.balances.first?.remainingPercent == 75.0)
    }

    @Test func paceDetectsDeficitAndReserve() throws {
        let now = Date(timeIntervalSince1970: 1_760_000_000)
        // Halfway through a 7-day window (3.5 days left): even pace is 50%.
        let halfWeekMs = UInt64((now.timeIntervalSince1970 + 3.5 * 86_400) * 1000)

        let overusing = UsageWindow(
            kind: .weekly,
            label: "Weekly",
            usedPercent: 75,
            resetsAtMs: halfWeekMs,
            lengthSeconds: 7 * 86_400
        )
        let overPace = try #require(overusing.pace(at: now))
        #expect(overPace.isOverusing)
        #expect(overusing.isOverusing(at: now))
        #expect(overPace.runsOutIn != nil)
        #expect(overPace.describe(usedPercent: 75).contains("25% in deficit"))
        #expect(overPace.describe(usedPercent: 75).contains("Runs out in"))

        let healthy = UsageWindow(
            kind: .weekly,
            label: "Weekly",
            usedPercent: 30,
            resetsAtMs: halfWeekMs,
            lengthSeconds: 7 * 86_400
        )
        let okPace = try #require(healthy.pace(at: now))
        #expect(!okPace.isOverusing)
        #expect(!healthy.isOverusing(at: now))
        #expect(okPace.runsOutIn == nil)
        #expect(okPace.describe(usedPercent: 30) == "20% in reserve · Lasts until reset")
    }

    @Test func paceIsNilTooEarlyInWindowAndRanOutDescribesExhausted() throws {
        let now = Date(timeIntervalSince1970: 1_760_000_000)
        // Only 10 seconds elapsed of a 5-hour window (< 1%).
        let justStartedMs = UInt64((now.timeIntervalSince1970 + 18_000 - 10) * 1000)
        let early = UsageWindow(
            kind: .session,
            label: "Session",
            usedPercent: 10,
            resetsAtMs: justStartedMs,
            lengthSeconds: 18_000
        )
        #expect(early.pace(at: now) == nil)

        let halfWindowMs = UInt64((now.timeIntervalSince1970 + 9_000) * 1000)
        let spent = UsageWindow(
            kind: .session,
            label: "Session",
            usedPercent: 100,
            resetsAtMs: halfWindowMs,
            lengthSeconds: 18_000
        )
        let pace = try #require(spent.pace(at: now))
        #expect(pace.describe(usedPercent: 100) == "Ran out")
    }

    @Test func countdownFormatsMinutesHoursAndDays() {
        #expect(UsageWindow.countdown(47 * 60) == "47m")
        #expect(UsageWindow.countdown(2 * 3600 + 53 * 60) == "2h 53m")
        #expect(UsageWindow.countdown(4 * 86_400 + 11 * 3600) == "4d 11h")
    }

    @Test func demoUsageAndSummaryReportOverusing() throws {
        let now = Date(timeIntervalSince1970: 1_760_000_000)
        let studio = try #require(DemoData.providerUsage(of: DemoData.studio.device, now: now))
        let laptop = try #require(DemoData.providerUsage(of: DemoData.laptop.device, now: now))
        #expect(DemoData.providerUsage(of: "other", now: now) == nil)

        let summary = ProviderUsageSummary(snapshots: [studio, laptop], at: now)
        #expect(summary.connected == 4)
        #expect(summary.overusing == 1)
        #expect(summary.highestUsedPercent == 84)
        #expect(summary.settingsValue == "1 overusing")

        let sorted = studio.sortedProviders(at: now)
        #expect(sorted.first?.id == "claude")
    }
}
