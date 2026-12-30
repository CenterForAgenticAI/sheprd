import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

@MainActor
final class WorkspaceAttentionTests: XCTestCase {
    func testPillSelectsTheCurrentComputerWithoutFoldingAndHidesOnReuse() throws {
        let header = WorkspacesMachineHeaderView(reuseIdentifier: nil)
        let style = WorkspacesStyle(traits: UITraitCollection(preferredContentSizeCategory: .large))
        var selected: String?
        func configure(_ computer: Computer, waiting: Int) {
            let status = LinkStatus.online(origin: "demo")
            let data = MachineHeaderData(
                id: computer.device, device: computer.device, computer: computer, displayName: computer.name,
                collapsed: true, isRemoteHost: false, status: status, presentedStatus: status,
                waiting: waiting, cpu: nil, memory: nil, held: nil, tags: []
            )
            header.show(data, style: style, toggle: { XCTFail("Unexpected collapse") },
                        showAttention: { selected = computer.device }, menu: { UIMenu() })
        }
        configure(DemoData.studio, waiting: 2)
        let button = try XCTUnwrap(header.contentView.subviews.compactMap { $0 as? UIButton }
            .first { $0.accessibilityLabel?.contains("Needs you") == true })
        XCTAssertFalse(button.isHidden)
        configure(DemoData.laptop, waiting: 1)
        button.sendActions(for: .touchUpInside)
        XCTAssertEqual(selected, DemoData.laptop.device)
        configure(DemoData.laptop, waiting: 0)
        XCTAssertTrue(button.isHidden)
    }

    func testRequestsPrecedeRepliesAndScopesRespectVisibleComputers() throws {
        let json = """
        {"id":"w","label":"app","cwd":"/tmp/app","chats":[
          {"pane":"ask","tab":"a","title":"Approve","status":"blocked","unread":true},
          {"pane":"reply","tab":"b","title":"Done","status":"done","unread":true},
          {"pane":"read","tab":"c","title":"Seen","status":"done","label_target":"parent"},
          {"pane":"worker","tab":"d","title":"Report","status":"done","managed":true,"creator":"parent","unread":true},
          {"pane":"waiting","tab":"e","title":"Ask","status":"blocked","managed":true,"creator":"parent","unread":true}
        ],"terminals":[
          {"tab":"t","label":"Tests","zoomed":false,"panes":[{"pane":"p","focused":true}],
           "agent":{"name":"claude","status":"done","pane":"p","unread":true}}
        ]}
        """
        let workspace = try JSONDecoder().decode(Home.Workspace.self, from: Data(json.utf8))
        let chats = workspace.chats.map { ChatItem(computer: DemoData.studio, workspace: workspace, chat: $0) }
        let terminal = TerminalItem(computer: DemoData.laptop, workspace: workspace, terminal: try XCTUnwrap(workspace.terminals.first))
        let shown: Set<String> = [DemoData.studio.device, DemoData.laptop.device]
        let single = WorkspaceAttention(scope: .computer(DemoData.studio.device), shown: shown, chats: chats, agents: [terminal])
        XCTAssertEqual(single.requests, [.chat(chats[0]), .chat(chats[4])])
        XCTAssertEqual(single.replies, [.chat(chats[1])])
        let all = WorkspaceAttention(scope: .shown, shown: shown, chats: chats, agents: [terminal])
        XCTAssertEqual(all.replies, [.chat(chats[1]), .agent(terminal)])
        let hidden = WorkspaceAttention(scope: .shown, shown: [], chats: chats, agents: [terminal])
        XCTAssertTrue(hidden.requests.isEmpty && hidden.replies.isEmpty)
    }

    func testSplitTerminalRowsKeepTheirOwnIdentityAndRoute() throws {
        let json = """
        {"id":"w","label":"app","cwd":"/app","chats":[],"terminals":[
          {"tab":"t","label":"Shell","zoomed":false,"agent":{"pane":"a","status":"working"},"panes":[
            {"pane":"a","focused":true},
            {"pane":"b","focused":false,"agent":{"pane":"b","status":"blocked","unread":true}},
            {"pane":"c","focused":false,"agent":{"pane":"c","title":"Tests","status":"done","unread":true,"transcript":true}}
          ]}
        ]}
        """
        let workspace = try JSONDecoder().decode(Home.Workspace.self, from: Data(json.utf8))
        let computer = DemoData.studio
        var tab = try XCTUnwrap(workspace.terminals.first)
        func attention() -> WorkspaceAttention {
            let item = TerminalItem(computer: computer, workspace: workspace, terminal: tab)
            return WorkspaceAttention(scope: .shown, shown: [computer.device], chats: [], agents: [item])
        }
        let result = attention()
        guard case let .agent(ask)? = result.requests.first, case let .agent(done)? = result.replies.first else {
            return XCTFail("Both waiting split panes should be listed")
        }
        XCTAssertEqual(ask.route, .term(PaneKey(device: computer.device, pane: "b"), title: "Shell"))
        XCTAssertEqual(done.route, .chat(PaneKey(device: computer.device, pane: "c"), title: "Tests"))
        // Resolve the destination again from the original tab, as the chat screen does.
        let key = PaneKey(device: computer.device, pane: "c")
        var pending = PendingFavorites<PaneKey>()
        _ = pending.begin(key, favorite: true)
        let original = TerminalItem(computer: computer, workspace: workspace, terminal: tab)
        let selected = try XCTUnwrap(original.selecting(key, pending: pending))
        XCTAssertEqual(HomeRow.agent(selected).favoriteTarget, FavoriteTarget(key: key, favorite: true))
        XCTAssertEqual(selected.route, done.route)
        XCTAssertNotEqual(original.agent?.favorite, true)
        var older = tab
        older.panes[2].agent = nil
        older.panes[2].transcript = true
        let legacy = TerminalItem(computer: computer, workspace: workspace, terminal: older)
        let unknown = try XCTUnwrap(legacy.selecting(key, pending: pending))
        XCTAssertNil(HomeRow.agent(unknown).favoriteTarget)

        tab.agent?.status = .blocked
        let both = attention().requests
        XCTAssertEqual(both.count, 2)
        XCTAssertEqual(Set(both.map(\.attentionID)).count, both.count)
    }
}
