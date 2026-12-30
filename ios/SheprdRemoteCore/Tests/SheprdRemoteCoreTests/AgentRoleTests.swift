import Foundation
import Testing
@testable import SheprdRemoteCore

/// Which role a prompt shows, and what a phone sends to pick one.
struct AgentRoleTests {
    private let builder = AgentRole(id: "builder", name: "Builder", icon: "hammer", color: "orange")
    private let auditor = AgentRole(id: "auditor", name: "Auditor", icon: "shield", color: "teal")

    @Test func aRolePickedWhileATurnRunsTakesOverWithTheNextPrompt() throws {
        let roles = Roles(stretches: [RoleStretch(role: builder), RoleStretch(after: 2, role: auditor), RoleStretch(after: 6)])
        let shown = PromptRole.of(roles, prompts: [1, 4, 5, 7])
        #expect(shown[1] == PromptRole(role: builder, was: nil, switched: false))
        #expect(shown[4]?.switchText == "Now Auditor · was Builder")
        #expect(shown[5]?.switched == false)
        #expect(shown[7]?.switchText == "No role · was Auditor")
        #expect(roles.current == nil)
        #expect(PromptRole.of(nil, prompts: [1]).isEmpty)
    }

    @Test func pickingOneSendsItWholeAndEndingItSendsNone() throws {
        let text = #"{"id":"a","name":"A","icon":"eye","color":"blue","instructions":"Look.","modes":["plan"]}"#
        let brief = try JSONDecoder().decode(RoleBrief.self, from: Data(text.utf8))
        #expect(brief.modeLabel == "plan")
        func sent(_ role: RoleBrief?) throws -> [String: Any] {
            let data = try JSONEncoder().encode(ChatCommand.setRole(role))
            return try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        }
        let picked = try sent(brief)
        #expect(picked["command"] as? String == "set_role")
        #expect((picked["role"] as? [String: Any])?["instructions"] as? String == "Look.")
        #expect(try Set(sent(nil).keys) == ["command"])
    }

    @Test func aPickShowsBeforeTheComputerConfirmsIt() throws {
        let brief = RoleBrief(id: "auditor", name: "Auditor", instructions: "Look.")
        let picking = try #require(Expected(.setRole(brief)))
        var chat = Transcript(agent: "Claude")
        // A chat program that keeps no roles shows none.
        picking.apply(to: &chat)
        #expect(chat.roles == nil)
        chat.roles = Roles()
        #expect(!picking.shown(in: chat))
        picking.apply(to: &chat)
        #expect(chat.roles?.current?.id == "auditor")
        #expect(picking.shown(in: chat))
        let ending = try #require(Expected(.setRole(nil)))
        #expect(ending.slot == picking.slot)
        ending.apply(to: &chat)
        #expect(chat.roles?.current == nil && ending.shown(in: chat))
    }

    @Test func itsFirstLineSaysWhatItDoes() {
        func summary(_ text: String) -> String { RoleBrief(id: "a", name: "A", instructions: text).summary }
        #expect(summary("\nYou are the builder: you turn plans into code.\n\n- Test.") == "You turn plans into code.")
        #expect(summary("Note: be brief.") == "Note: be brief.")
    }

    @Test func aRoleOfALaterVersionStillReads() throws {
        let role = try JSONDecoder().decode(AgentRole.self, from: Data(#"{"id":"x","name":"X"}"#.utf8))
        #expect(role.icon == "other" && role.color == "other")
    }
}
