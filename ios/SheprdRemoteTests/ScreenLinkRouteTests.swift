import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class ScreenLinkRouteTests: XCTestCase {
    func testDesktopTmuxLinksUseTheListedPhonePane() throws {
        let fleet = Fleet(sessions: Sessions())
        fleet.startDemo()
        let item = try XCTUnwrap(fleet.chatItems.first)
        let device = item.computer.device
        let address = "tmux-0123abcd-0123-4567-89ab-0123456789ab"
        let key = PaneKey(device: device, pane: "tmux:\(address)")
        var chat = item.chat
        chat.pane = key.pane
        var terminal = try XCTUnwrap(fleet.terminalItems.first?.terminal)
        var pane = try XCTUnwrap(terminal.firstPane)
        pane.pane = key.pane
        terminal.panes = [pane]
        var workspace = item.workspace
        workspace.chats = [chat]
        workspace.terminals = [terminal]
        fleet.updateDemo { machines in
            if let index = machines.firstIndex(where: { $0.computer.device == device }) {
                machines[index].home?.workspaces = [workspace]
            }
        }
        func route(_ kind: String) throws -> Route? {
            let url = try XCTUnwrap(URL(string: "sheprd://\(kind)/core:\(address)"))
            return AgentControl.route(for: try XCTUnwrap(ScreenLink.screen(url)), on: device, fleet: fleet)
        }
        XCTAssertEqual(try route("chat"), .chat(key, title: chat.title))
        XCTAssertEqual(try route("term"), .term(key, title: terminal.label))
    }
}
