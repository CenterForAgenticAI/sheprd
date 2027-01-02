import Foundation
import Testing
@testable import SheprdRemoteCore

/// How a time limit counts down, and what a phone sends to set one.
struct TimeLimitTests {
    private let now = Date(timeIntervalSince1970: 1_000)

    @Test func countsAStartedSecondAndNeverGoesBelowZero() {
        #expect(TimeLimit(endsMs: 1_060_000).left(at: now) == 60)
        #expect(TimeLimit(endsMs: 1_000_001).left(at: now) == 1)
        #expect(TimeLimit(endsMs: 900_000).left(at: now) == 0)
        #expect([0, 48, 2519, 3600, 36_061].map(TimeLimit.clock) == ["0:00", "0:48", "41:59", "1:00:00", "10:01:01"])
        #expect(TimeLimit.choices.map(TimeLimit.name) == ["15 min", "30 min", "1 hour", "2 hours", "4 hours", "8 hours"])
    }

    @Test func addingTimeCountsFromTheEndNotFromThisPhonesClock() throws {
        // By this phone's clock the limit is long past.
        let limit = TimeLimit(endsMs: 1_060_000)
        #expect(limit.extended() == TimeLimit(endsMs: 1_960_000))
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        let sent = String(decoding: try encoder.encode(ChatCommand.extendTimeLimit(limit)), as: UTF8.self)
        #expect(sent == #"{"command":"extend_time_limit","seconds":900}"#)
        var chat = Transcript(agent: "Claude")
        chat.timeLimit = limit
        let more = try #require(Expected(.extendTimeLimit(limit)))
        #expect(!more.shown(in: chat) && more.answerSuffices)
        chat.timeLimit = limit.extended()
        #expect(more.shown(in: chat))
    }

    @Test func asksAsThePersonAndLeavesTheTimeOutToTurnItOff() throws {
        func sent(_ seconds: Int?) throws -> String {
            let encoder = JSONEncoder()
            encoder.outputFormatting = .sortedKeys
            return String(decoding: try encoder.encode(ChatCommand.setTimeLimit(seconds: seconds)), as: UTF8.self)
        }
        #expect(try sent(3600) == #"{"command":"set_time_limit","loosen":true,"seconds":3600}"#)
        #expect(try sent(nil) == #"{"command":"set_time_limit","loosen":true}"#)
    }

    @Test func aTimerShowsBeforeTheComputerConfirmsIt() throws {
        var chat = Transcript(agent: "Claude")
        let hour = try #require(Expected(.setTimeLimit(seconds: 3600)))
        #expect(!hour.shown(in: chat))
        hour.apply(to: &chat)
        #expect(hour.shown(in: chat))
        #expect((3590...3600).contains(chat.timeLimit?.left(at: .now) ?? 0))
        // The computer's clock is a little off, which is still the same limit.
        chat.timeLimit?.endsMs += 60_000
        #expect(hour.shown(in: chat))
        // Adding the smallest step is not shown by the limit it replaces.
        let more = try #require(Expected(.setTimeLimit(seconds: 3600 + TimeLimit.step)))
        #expect(more.slot == hour.slot && !more.shown(in: chat))
        chat.timeLimit?.reached = true
        #expect(!hour.shown(in: chat))
        let off = try #require(Expected(.setTimeLimit(seconds: nil)))
        #expect(!off.shown(in: chat))
        off.apply(to: &chat)
        #expect(chat.timeLimit == nil && off.shown(in: chat))
    }

    @Test func onlyAChatThatKeepsLimitsOffersOne() {
        var chat = Transcript(agent: "Claude")
        #expect(!chat.offersTimeLimit)
        chat.commands = [SlashCommand(name: "timer", description: "")]
        #expect(chat.offersTimeLimit)
        chat.readOnly = true
        #expect(!chat.offersTimeLimit)
    }
}
