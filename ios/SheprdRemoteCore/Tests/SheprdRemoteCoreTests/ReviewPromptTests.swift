import Foundation
import Testing
@testable import SheprdRemoteCore

struct ReviewPromptTests {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)
    private let utc: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        return calendar
    }()

    private func day(_ count: Int) -> Date { start.addingTimeInterval(Double(count) * 86400) }

    private func use(_ prompt: inout ReviewPrompt, from first: Int, days: Int = 5, reads: Int = 10) {
        for offset in 0..<days { prompt.used(now: day(first + offset), calendar: utc) }
        for _ in 0..<reads { prompt.readFinishedChat() }
    }

    @Test func asksOnlyAfterEnoughDaysAndChats() {
        var fewDays = ReviewPrompt()
        use(&fewDays, from: 0, days: 4)
        #expect(!fewDays.due(now: day(4)))
        var fewReads = ReviewPrompt()
        use(&fewReads, from: 0, reads: 9)
        #expect(!fewReads.due(now: day(4)))
        fewReads.readFinishedChat()
        #expect(fewReads.due(now: day(4)))
    }

    @Test func aDayCountsOnce() {
        var prompt = ReviewPrompt()
        for minute in 0..<9 { prompt.used(now: start.addingTimeInterval(Double(minute) * 60), calendar: utc) }
        #expect(prompt.days == 1)
    }

    @Test func troubleHoldsItBackForAWeek() {
        var prompt = ReviewPrompt()
        use(&prompt, from: 0)
        prompt.hadTrouble(at: day(5))
        // An older crash, reported late, does not shorten the wait.
        prompt.hadTrouble(at: day(1))
        #expect(!prompt.due(now: day(11)))
        #expect(prompt.due(now: day(12)))
    }

    @Test func askingAgainTakesMonthsAndFreshUse() {
        var prompt = ReviewPrompt()
        use(&prompt, from: 0)
        prompt.didAsk(now: day(5))
        #expect(!prompt.due(now: day(200)))
        use(&prompt, from: 6)
        #expect(!prompt.due(now: day(124)))
        #expect(prompt.due(now: day(125)))
    }

    @Test func survivesSaving() throws {
        var prompt = ReviewPrompt()
        use(&prompt, from: 0)
        prompt.hadTrouble(at: day(2))
        #expect(try JSONDecoder().decode(ReviewPrompt.self, from: JSONEncoder().encode(prompt)) == prompt)
    }

    @Test func theIssueFormCarriesVersionsOnly() {
        #expect(AppFeedback.issueURL(version: "1.0.1", system: "iOS 26.4")?.absoluteString
            == "https://github.com/sheprd-labs/sheprd/issues/new?template=mobile_report.yml&version=1.0.1&system=iOS%2026.4")
    }
}
