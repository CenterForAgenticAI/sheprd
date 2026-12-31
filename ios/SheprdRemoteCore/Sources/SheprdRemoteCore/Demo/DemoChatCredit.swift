import Foundation

extension DemoData {
    /// A demo chat's plan credit, the numbers of the wire fixture
    /// (`Fixtures/v2/chat_credit.json`), so the line under the composer,
    /// the pickers' factors, and the suggestion show with no computer. Any
    /// draft reads as a light task here.
    public static func chatCredit(draft: String) -> ChatCredit {
        ChatCredit(
            family: "claude-opus-5-5",
            prompt: "1.1%",
            chat: ChatCredit.Spent(amount: "11%", dollars: "$4.12"),
            hour: "4.5%",
            basis: .partly,
            spans: 18,
            factors: [
                "effort": ["low": "~0.6×", "max": "~1.7×"],
                "model": ["haiku": "~0.03×", "sonnet": "~0.4×"],
            ],
            suggestion: draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? nil
                : ChatCredit.Suggestion(need: .light, option: "model", choice: "sonnet", name: "Sonnet", factor: "~0.4×"),
            pace: ChatCredit.Pace(
                rate: "1.5×",
                ratio: 1.5,
                window: .weekly,
                runsOut: "1d 4h",
                resetsIn: "3d 12h",
                exhausted: false
            ),
            day: ChatCredit.Day(
                total: "50%",
                hours: [1, 0, 2, 1, 0, 0, 0, 0, 1, 3, 4, 2, 1, 2, 5, 8, 4, 1, 0, 1, 2, 3, 6, 3]
                    .enumerated().map { index, used in
                        ChatCredit.Day.Hour(
                            start: 1_735_689_600_000 + Int64(index) * 3_600_000,
                            used: Double(used),
                            amount: "\(used)%"
                        )
                    }
            )
        )
    }
}
