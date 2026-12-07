import Foundation
import Testing
@testable import SheprdRemoteCore

/// An agent run in a terminal tab lists on Home and opens its own pane.
struct TerminalAgentTests {
    @Test func decodesTheAgentsPaneAndTitle() throws {
        guard case let .home(home) = try WireTests.event("home") else { Issue.record("not home"); return }
        let terminal = try #require(home.workspaces.first?.terminals.first)
        #expect(terminal.agent?.pane == "p2")
        #expect(terminal.agent?.title == "Fix the build")
        #expect(terminal.agent?.preview == "Fixed the build.\nPushed it.")
        #expect(terminal.agentPane?.pane == "p2")
        #expect(terminal.agent?.opensAsChat == true)
    }

    @Test func terminalAgentLabelsCombineWithTheCheckout() throws {
        guard case let .home(home) = try WireTests.event("home") else { Issue.record("not home"); return }
        var workspace = try #require(home.workspaces.first)
        let oldAgent = try #require(workspace.terminals.first?.agent)
        #expect(workspace.rowLabels(agent: oldAgent.labels).isEmpty)
        workspace.labels = ["Release"]
        let data = Data(#"{"name":"codex","status":"idle","labels":["CLI","release"]}"#.utf8)
        let agent = try JSONDecoder().decode(Home.TerminalRow.DetectedAgent.self, from: data)
        #expect(workspace.rowLabels(agent: agent.labels) == ["CLI", "release"])
    }

    @Test func opensTheAgentsPaneRatherThanTheFocusedOne() {
        var terminal = row(agentPane: "p2")
        #expect(terminal.agentPane?.pane == "p2")
        // An older computer names no pane; a pane gone since is not opened.
        terminal.agent?.pane = nil
        #expect(terminal.agentPane?.pane == "p1")
        terminal.agent?.pane = "p9"
        #expect(terminal.agentPane?.pane == "p1")
    }

    @Test func decodesAnAgentFromAnOlderComputer() throws {
        let json = Data(#"{"name":"claude","status":"working"}"#.utf8)
        let agent = try JSONDecoder().decode(Home.TerminalRow.DetectedAgent.self, from: json)
        #expect(agent.status == .working)
        #expect(agent.pane == nil)
        #expect(agent.title == nil)
        #expect(agent.preview == nil)
        #expect(!agent.opensAsChat)
    }

    @Test func opensAsAChatOnlyWhenTheComputerSaysSoForAPane() throws {
        let decode = { (json: String) in
            try JSONDecoder().decode(Home.TerminalRow.DetectedAgent.self, from: Data(json.utf8))
        }
        #expect(try decode(#"{"name":"claude","status":"idle","pane":"p1","transcript":true}"#).opensAsChat)
        #expect(try !decode(#"{"name":"claude","status":"idle","transcript":true}"#).opensAsChat)
        #expect(try !decode(#"{"name":"claude","status":"idle","pane":"p1","transcript":false}"#).opensAsChat)
    }

    @Test func splitTerminalRowChecksPerPaneTranscript() throws {
        let json = """
        {
          "tab": "t1",
          "label": "zsh",
          "zoomed": false,
          "panes": [
            {"pane": "p1", "focused": true, "transcript": true},
            {"pane": "p2", "focused": false, "transcript": true},
            {"pane": "p3", "focused": false}
          ],
          "agent": {"name": "codex", "status": "blocked", "pane": "p1", "transcript": true}
        }
        """
        let terminal = try JSONDecoder().decode(Home.TerminalRow.self, from: Data(json.utf8))
        #expect(terminal.opensAsChat(pane: "p1"))
        #expect(terminal.opensAsChat(pane: "p2"))
        #expect(!terminal.opensAsChat(pane: "p3"))
    }

    private func row(agentPane: String) -> Home.TerminalRow {
        Home.TerminalRow(
            tab: "t1",
            label: "zsh",
            cwd: nil,
            zoomed: false,
            panes: [
                .init(pane: "p1", label: nil, cwd: nil, focused: true),
                .init(pane: "p2", label: nil, cwd: nil, focused: false),
            ],
            agent: .init(name: "claude", status: .idle, pane: agentPane, title: nil)
        )
    }
}
