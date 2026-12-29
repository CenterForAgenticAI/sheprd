import Foundation
import Testing
@testable import SheprdRemoteCore

struct ChatRailTests {
    private func rail(_ json: String) throws -> ChatRail { try JSONDecoder().decode(ChatRail.self, from: Data(json.utf8)) }

    @Test func readsEveryPartTheComputerSends() throws {
        guard case let .chatRail(pane, rail) = try WireTests.event("chat_rail") else { Issue.record("not a rail"); return }
        #expect(pane == "p1")
        let panel = try #require(rail.panels.first)
        #expect(panel.body.count == 17)
        #expect(panel.belowHeader?.fraction == 212.0 / 214.0)
        #expect(panel.failedChecks.map(\.title) == ["restores_tabs"])
        #expect(rail.listed.map(\.id) == ["chat/run-tests", "worktree/nightly"])
        #expect(rail.listed.last?.owner == "nightly.luau")
        let buttons = panel.body.compactMap { if case let .actions(buttons) = $0 { buttons } else { nil } }.joined()
        #expect(buttons.map(\.conditional) == [false, true])
    }

    @Test func leavesOutOnlyWhatItCannotRead() throws {
        let rail = try rail(#"""
        {"panels":[{"id":"a","title":"A","body":[
          {"type":"hologram"},
          {"type":"text","text":"kept","tone":"ultraviolet"},
          {"type":"actions","buttons":[
            {"label":"Bad","action":{"kind":"open_url","url":"http://example.com"}},
            {"label":"New","action":{"kind":"teleport"}},
            {"label":"Good","action":{"kind":"copy","text":"x"}}]}]},
          {"title":"no id"}]}
        """#)
        #expect(rail.panels.count == 1)
        let body = rail.panels[0].body
        #expect(body.count == 2)
        #expect(body[0] == .text("kept", tone: .normal, bold: false, mono: false))
        guard case let .actions(buttons) = body[1] else { Issue.record("no buttons"); return }
        #expect(buttons.map(\.label) == ["Good"])
    }

    @Test func saysWhatNeedsThePersonFirst() throws {
        #expect(RailVerdict(rail: ChatRail()) == nil)
        let failing = try rail(#"""
        {"panels":[{"id":"t","title":"Tests","body":[{"type":"list","id":"checks","items":[
          {"title":"one","dot":"danger"},{"title":"two","dot":"success"}]},
          {"type":"list","items":[{"title":"not a check","dot":"danger"}]}]}]}
        """#)
        let one = try #require(RailVerdict(rail: failing))
        #expect(one.headline == "1 thing to fix")
        #expect(one.rows.map(\.panel) == ["chat/t"])
        let pull = Home.PullRequest(number: 7, url: "https://github.com/acme/forecast/pull/7", tone: .attention)
        #expect(RailVerdict(rail: failing, branch: pull)?.headline == "2 things to fix")
    }

    @Test func aPickHoldsUntilItMatchesTheAgentOrItsPanelGoes() throws {
        var picks = RailPicks()
        picks.set("a", on: true, default: false)
        picks.choose("mode", "Failed", default: "All")
        #expect(picks.isOn("a", default: false))
        #expect(picks.choice("mode", default: "All") == "Failed")
        var store = RailPickStore<String>()
        store["p1", "chat/a"] = picks
        store["p1", "chat/b"] = picks
        store.keep("p1", listed: try rail(#"{"panels":[{"id":"a","title":"A"}]}"#))
        #expect(store["p1", "chat/a"] == picks)
        #expect(store["p1", "chat/b"] == RailPicks())
        store.forget { $0 == "p1" }
        #expect(store["p1", "chat/a"] == RailPicks())
        picks.set("a", on: false, default: false)
        picks.choose("mode", "All", default: "All")
        #expect(picks == RailPicks())
    }

    @Test func aGroupsFoldIsNamedByItsIdElseItsTitle() throws {
        let rail = try rail(#"""
        {"panels":[{"id":"t","title":"T","body":[{"type":"group","id":"g","title":"Later","items":[]},{"type":"group","title":"Later","items":[]}]}]}
        """#)
        let keys = rail.panels.flatMap(\.body).compactMap { if case let .group(key, _, _, _, _) = $0 { key } else { nil } }
        #expect(keys == ["g", "Later"])
    }

    @Test func segmentsFillTheBarWhateverTheMaximumSays() throws {
        let rail = try rail(#"""
        {"panels":[{"id":"t","title":"Tests","below_header":{"max":100,"segments":[
          {"label":"passed","value":3,"tone":"success"},{"label":"failed","value":1,"tone":"danger"}]}},
          {"id":"none","title":"None","below_header":{"segments":[{"label":"passed","value":0,"tone":"success"}]}}]}
        """#)
        #expect(rail.panels.map { $0.belowHeader?.shares } == [[0.75, 0.25], [0]])
    }
}
