import Foundation

extension DemoData {
    /// Realistic LLM provider plan usage for demo computers so Settings > LLM
    /// Providers showcases connected providers, daily/weekly limits, pace ticks,
    /// balances, and overusing warnings without a live host.
    public static func providerUsage(of device: String, now: Date = .now) -> ProviderUsage? {
        let nowMs = UInt64(max(0, now.timeIntervalSince1970 * 1000))
        let hourMs: UInt64 = 3_600_000
        let dayMs: UInt64 = 86_400_000

        switch device {
        case studio.device:
            return ProviderUsage(
                enabled: true,
                updatedMs: nowMs - 120_000,
                busy: false,
                providers: [
                    ProviderReading(
                        id: "claude",
                        name: "Claude",
                        email: "dev@sheprd.example",
                        plan: "Max",
                        windows: [
                            UsageWindow(
                                kind: .session,
                                label: "Session",
                                usedPercent: 76,
                                resetsAtMs: nowMs + 2 * hourMs + 18 * 60_000,
                                lengthSeconds: 5 * 3600
                            ),
                            UsageWindow(
                                kind: .weekly,
                                label: "Weekly",
                                usedPercent: 84,
                                resetsAtMs: nowMs + 3 * dayMs + 6 * hourMs,
                                lengthSeconds: 7 * 86_400
                            ),
                            UsageWindow(
                                kind: .named,
                                label: "Opus",
                                usedPercent: 62,
                                resetsAtMs: nowMs + 3 * dayMs + 6 * hourMs,
                                lengthSeconds: 7 * 86_400
                            ),
                        ],
                        dashboardURL: "https://claude.ai/settings/usage",
                        statusURL: "https://status.anthropic.com"
                    ),
                    ProviderReading(
                        id: "codex",
                        name: "Codex",
                        email: "dev@sheprd.example",
                        plan: "Pro",
                        windows: [
                            UsageWindow(
                                kind: .session,
                                label: "Session",
                                usedPercent: 18,
                                resetsAtMs: nowMs + 3 * hourMs + 42 * 60_000,
                                lengthSeconds: 5 * 3600
                            ),
                            UsageWindow(
                                kind: .weekly,
                                label: "Weekly",
                                usedPercent: 41,
                                resetsAtMs: nowMs + 2 * dayMs + 14 * hourMs,
                                lengthSeconds: 7 * 86_400
                            ),
                        ],
                        dashboardURL: "https://chatgpt.com/codex/settings/usage",
                        statusURL: "https://status.openai.com"
                    ),
                    ProviderReading(
                        id: "openrouter",
                        name: "OpenRouter",
                        plan: "Credits",
                        balances: [
                            UsageBalance(
                                label: "Balance",
                                text: "$34.80 of $50.00",
                                remainingPercent: 69.6
                            ),
                        ],
                        dashboardURL: "https://openrouter.ai/activity"
                    ),
                ]
            )
        case laptop.device:
            return ProviderUsage(
                enabled: true,
                updatedMs: nowMs - 240_000,
                busy: false,
                providers: [
                    ProviderReading(
                        id: "gemini",
                        name: "Gemini",
                        email: "dev@sheprd.example",
                        plan: "AI Pro",
                        windows: [
                            UsageWindow(
                                kind: .daily,
                                label: "Daily",
                                usedPercent: 35,
                                resetsAtMs: nowMs + 9 * hourMs,
                                lengthSeconds: 86_400
                            ),
                        ]
                    ),
                ]
            )
        default:
            return nil
        }
    }
}
