import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class LinkRouteTests: XCTestCase {
    private let computer = DemoData.studio

    private func terminal(
        pane: String,
        agentPane: String?,
        transcript: Bool,
        siblingTranscript: Bool = false
    ) throws -> TerminalItem {
        let json = """
        {
          "tab": "t1",
          "label": "zsh",
          "zoomed": false,
          "panes": [
            {"pane": "p1", "label": "sibling", "focused": true, "transcript": \(siblingTranscript)},
            {"pane": "\(pane)", "focused": false, "transcript": \(transcript)}
          ],
          "agent": \(agentPane.map { """
            {"name": "claude", "status": "working", "pane": "\($0)", "title": "Maya et strat", "transcript": \(transcript)}
            """ } ?? "null")
        }
        """
        let row = try JSONDecoder().decode(Home.TerminalRow.self, from: Data(json.utf8))
        let workspace = try JSONDecoder().decode(Home.Workspace.self, from: Data(#"{"id":"w1","label":"app","cwd":"/tmp/app","chats":[],"terminals":[]}"#.utf8))
        return TerminalItem(computer: computer, workspace: workspace, terminal: row)
    }

    func testNotificationFindsUnreadChatAfterRetaggingOfflineDespiteSameNameAndPane() throws {
        var first = DemoData.studio
        var second = DemoData.laptop
        second.name = first.name
        first.tags = ["work"]
        second.tags = ["work"]
        let url = ChatLink(computer: second.name, computerId: second.fingerprint.hex, pane: "p").url
        let link = try XCTUnwrap(ChatLink(url: url))

        let remote = Home.Tags(tags: ["Home"], updatedMs: 200)
        XCTAssertEqual(ComputerTags.step(for: second, remote: remote), .adopt)
        second.adopt(remote)
        let paired = [first, second]
        XCTAssertEqual(ComputerTags.shown(tag: "home", device: nil, among: paired), [second.device])
        XCTAssertEqual(ComputerTags.shown(tag: "work", device: nil, among: paired), [first.device])

        let workspace = try XCTUnwrap(DemoData.home(of: first.device)?.workspaces.first)
        var row = try XCTUnwrap(workspace.chats.first { $0.unread == true })
        row.pane = link.pane
        row.title = "Other chat"
        row.unread = false
        let other = ChatItem(computer: first, workspace: workspace, chat: row)
        row.title = "Reply here"
        row.unread = true
        let unread = ChatItem(computer: second, workspace: workspace, chat: row)
        let chats = [other, unread]
        let route = AppModel.route(for: link, computers: paired, terminals: [], chats: chats)
        XCTAssertEqual(route, .chat(unread.key, title: "Reply here"))
        XCTAssertEqual(chats.filter(\.unread).map(\.key), [unread.key])
        // Cold launch can precede the first chat snapshot. Unpairing must never redirect.
        XCTAssertEqual(AppModel.route(for: link, computers: paired, terminals: [], chats: []), .chat(unread.key, title: "Chat"))
        XCTAssertNil(AppModel.route(for: link, computers: [first], terminals: [], chats: [other]))
    }

    func testObservableTerminalAgentLinkOpensChatEvenWhenTerminalFlagIsSet() throws {
        let item = try terminal(pane: "p2", agentPane: "p2", transcript: true)
        let key = PaneKey(device: computer.device, pane: "p2")

        // Push notifications and Live Activities from older daemons set terminal: true.
        let legacyLink = ChatLink(computer: computer.name, computerId: computer.fingerprint.hex, pane: "p2", terminal: true)
        XCTAssertEqual(
            AppModel.route(for: legacyLink, device: computer.device, terminal: item, chat: nil),
            .chat(key, title: "Maya et strat")
        )

        let chatLink = ChatLink(computer: computer.name, computerId: computer.fingerprint.hex, pane: "p2", terminal: false)
        XCTAssertEqual(
            AppModel.route(for: chatLink, device: computer.device, terminal: item, chat: nil),
            .chat(key, title: "Maya et strat")
        )
    }

    func testSiblingObservableAgentInSplitTabOpensChat() throws {
        // Tab's primary agent is p2, while sibling pane p1 also runs an observable agent.
        let split = try terminal(pane: "p2", agentPane: "p2", transcript: true, siblingTranscript: true)
        let siblingKey = PaneKey(device: computer.device, pane: "p1")

        // New daemon alert / Live Activity sends terminal: false.
        let chatLink = ChatLink(computer: computer.name, computerId: computer.fingerprint.hex, pane: "p1", terminal: false)
        XCTAssertEqual(
            AppModel.route(for: chatLink, device: computer.device, terminal: split, chat: nil),
            .chat(siblingKey, title: "sibling")
        )

        // Legacy link with terminal: true still opens chat because pane reports transcript: true.
        let legacyLink = ChatLink(computer: computer.name, computerId: computer.fingerprint.hex, pane: "p1", terminal: true)
        XCTAssertEqual(
            AppModel.route(for: legacyLink, device: computer.device, terminal: split, chat: nil),
            .chat(siblingKey, title: "sibling")
        )

        // Even before home updates siblingTranscript, a chat link (terminal: false) opens chat.
        let staleSplit = try terminal(pane: "p2", agentPane: "p2", transcript: true, siblingTranscript: false)
        XCTAssertEqual(
            AppModel.route(for: chatLink, device: computer.device, terminal: staleSplit, chat: nil),
            .chat(siblingKey, title: "sibling")
        )
    }

    func testPlainTerminalAndNonAgentPaneStillOpenTerminal() throws {
        let nonObservable = try terminal(pane: "p2", agentPane: "p2", transcript: false)
        let key = PaneKey(device: computer.device, pane: "p2")
        let link = ChatLink(computer: computer.name, computerId: computer.fingerprint.hex, pane: "p2", terminal: true)
        XCTAssertEqual(
            AppModel.route(for: link, device: computer.device, terminal: nonObservable, chat: nil),
            .term(key, title: "zsh")
        )

        // A sibling pane in a split tab opens as terminal even when another pane runs Claude.
        let split = try terminal(pane: "p2", agentPane: "p2", transcript: true)
        let siblingLink = ChatLink(computer: computer.name, computerId: computer.fingerprint.hex, pane: "p1", terminal: true)
        XCTAssertEqual(
            AppModel.route(for: siblingLink, device: computer.device, terminal: split, chat: nil),
            .term(PaneKey(device: computer.device, pane: "p1"), title: "zsh")
        )

        // Cold launch before home arrives follows the link's terminal flag.
        XCTAssertEqual(
            AppModel.route(for: link, device: computer.device, terminal: nil, chat: nil),
            .term(key, title: "Terminal")
        )
        let coldChat = ChatLink(computer: computer.name, computerId: computer.fingerprint.hex, pane: "p2", terminal: false)
        XCTAssertEqual(
            AppModel.route(for: coldChat, device: computer.device, terminal: nil, chat: nil),
            .chat(key, title: "Chat")
        )
    }

    func testNavigateAvoidsStackingChatAndTerminalForTheSamePane() {
        let paneA = PaneKey(device: "d1", pane: "p1")
        let paneB = PaneKey(device: "d1", pane: "p2")
        var path: [Route] = [.chat(paneA, title: "Maya")]

        // Receiving a terminal route for the already-open pane replaces it rather than stacking.
        Route.navigate(.term(paneA, title: "zsh"), in: &path)
        XCTAssertEqual(path, [.term(paneA, title: "zsh")])

        // Switching back to chat replaces rather than stacking.
        Route.navigate(.chat(paneA, title: "Maya"), in: &path)
        XCTAssertEqual(path, [.chat(paneA, title: "Maya")])

        // If the user explicitly pushed Terminal from Chat, a notification for Chat pops back to it.
        path = [.chat(paneA, title: "Maya"), .term(paneA, title: "zsh")]
        Route.navigate(.chat(paneA, title: "Maya (updated)"), in: &path)
        XCTAssertEqual(path, [.chat(paneA, title: "Maya")])

        // Opening a different pane pushes normally.
        Route.navigate(.chat(paneB, title: "Other"), in: &path)
        XCTAssertEqual(path, [.chat(paneA, title: "Maya"), .chat(paneB, title: "Other")])
    }
}
