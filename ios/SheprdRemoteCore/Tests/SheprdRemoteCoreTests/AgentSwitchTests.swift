import Foundation
@testable import SheprdRemoteCore
import Testing

/// Switching a chat to another agent it offers, as the desktop's agent
/// button does.
struct AgentSwitchTests {
    @Test func switchEncodesAsTheChatCommand() throws {
        let data = try JSONEncoder().encode(ChatCommand.setAgent("codex"))
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: String])
        #expect(json == ["command": "set_agent", "agent": "codex"])
    }

    @Test func theSwitchShowsAtOnceOnlyForAnOfferedAgent() throws {
        let json = #"{"agent":"Claude","harnesses":{"available":["claude","codex"],"current":"claude"}}"#
        let before = try JSONDecoder().decode(Transcript.self, from: Data(json.utf8))
        let switching = try #require(Expected(.setAgent("codex")))
        #expect(!switching.shown(in: before))
        var after = before
        switching.apply(to: &after)
        #expect(after.harnesses?.current == "codex")
        #expect(switching.shown(in: after))

        var unchanged = before
        Expected.agent("gemini").apply(to: &unchanged)
        #expect(unchanged == before)
        // A newer pick replaces the older one still on its way.
        #expect(Expected.agent("codex").slot == Expected.agent("claude").slot)
    }
}

/// Picking another agent while one answers switches for the next prompt.
struct NextAgentTests {
    private func transcript(_ json: String) throws -> Transcript {
        try JSONDecoder().decode(Transcript.self, from: Data(json.utf8))
    }

    @Test func aScheduledSwitchEncodesWhenIdle() throws {
        let data = try JSONEncoder().encode(ChatCommand.switchAgentWhenIdle("codex"))
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(json["command"] as? String == "switch_agent")
        #expect(json["agent"] as? String == "codex")
        #expect(json["when_idle"] as? Bool == true)
        // It is done once the computer takes it, not when the chat shows it.
        #expect(Expected(.switchAgentWhenIdle("codex")) == nil)
    }

    @Test func theNextAgentWaitsForTheTurnItWasPickedIn() throws {
        let working = try transcript(#"{"agent":"Claude","status":{"state":"working"},"turn":{"started_ms":7},"harnesses":{"available":["claude","codex"],"current":"claude"}}"#)
        let idle = try transcript(#"{"agent":"Claude","status":{"state":"idle"},"harnesses":{"available":["claude","codex"],"current":"claude"}}"#)
        #expect(NextAgent(picking: "codex", in: idle) == nil)
        let next = try #require(NextAgent(picking: "codex", in: working))
        #expect(next.waiting(in: working) == "codex")
        #expect(next.waiting(in: idle) == nil)
        let switched = try transcript(#"{"agent":"Codex","status":{"state":"working"},"turn":{"started_ms":7},"harnesses":{"available":["claude","codex"],"current":"codex"}}"#)
        #expect(next.waiting(in: switched) == nil)
        let later = try transcript(#"{"agent":"Claude","status":{"state":"working"},"turn":{"started_ms":9},"harnesses":{"available":["claude","codex"],"current":"claude"}}"#)
        #expect(next.waiting(in: later) == nil)
    }
}
