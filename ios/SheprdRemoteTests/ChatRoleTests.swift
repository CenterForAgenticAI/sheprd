import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

/// Roles in the chat's table, and in what the cache keeps.
@MainActor
final class ChatRoleTests: XCTestCase {
    private let key = PaneKey(device: "computer", pane: "chat")
    private let auditor = AgentRole(id: "auditor", name: "Auditor", icon: "shield", color: "teal")

    private func transcript(roles: Roles?) -> Transcript {
        var chat = Transcript(agent: "Claude")
        chat.entries = [
            Entry(id: 1, kind: .user(text: "Add a limit", files: 0)), Entry(id: 2, kind: .agent(text: "Added.")),
            Entry(id: 3, kind: .user(text: "Can it be bypassed?", files: 0)), Entry(id: 4, kind: .agent(text: "Yes.")),
        ]
        chat.roles = roles
        return chat
    }

    private func rows(_ roles: Roles?) -> [String] {
        let store = ChatStore(key: key, cached: .init(cursor: nil, transcript: transcript(roles: roles)))
        let controller = ChatTableController(key: key, store: store, model: AppModel())
        controller.configure(.init(shownTurns: 5, filter: TurnFilterState(), problem: nil))
        controller.loadViewIfNeeded()
        controller.view.frame = CGRect(x: 0, y: 0, width: 375, height: 600)
        controller.viewWillAppear(false)
        defer { controller.viewDidDisappear(false) }
        controller.view.layoutIfNeeded()
        return (controller.table.dataSource as? UITableViewDiffableDataSource<Int, String>)?.snapshot().itemIdentifiers ?? []
    }

    func testASwitchStandsOverItsPromptAndTheRoleOverItsAnswer() throws {
        let ids = rows(Roles(stretches: [RoleStretch(), RoleStretch(after: 2, role: auditor)]))
        let prompt = try XCTUnwrap(ids.firstIndex(of: "prompt/3"))
        XCTAssertEqual(ids[prompt - 1], "role-switch/3")
        XCTAssertEqual(ids[prompt + 1], "role/3")
        // In place of the rule that starts a turn, not beside it.
        XCTAssertFalse(ids[prompt - 2].hasPrefix("div/"))
        XCTAssertFalse(ids.contains("role/1"))
        XCTAssertFalse(rows(nil).contains { $0.hasPrefix("role") })
        XCTAssertFalse(rows(Roles()).contains { $0.hasPrefix("role") })
    }

    func testChangingOnlyTheAgentRefreshesTheRoleByline() {
        let original = ChatTableController.roleBylineSignature(auditor, agent: "Claude")
        XCTAssertEqual(original, ChatTableController.roleBylineSignature(auditor, agent: "Claude"))
        XCTAssertNotEqual(original, ChatTableController.roleBylineSignature(auditor, agent: "Codex"))
    }

    /// An app before roles was sent other changes in place of theirs, so a
    /// chat it cached must be read again and not resumed.
    func testAChatCachedBeforeRolesIsNotResumed() throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        defer { try? FileManager.default.removeItem(at: root) }
        let file = root.appending(path: "\(Cache.name(key.device))/chats/\(Cache.name(key.pane)).json")
        let cursor = Cursor(epoch: UUID(), seq: 7)
        for reads in [nil, true] as [Bool?] {
            Cache.store(Cache.CachedChat(cursor: cursor, transcript: transcript(roles: nil), readsRoles: reads), to: file)
            let kept = try XCTUnwrap(Cache(folder: root).chat(key.device, pane: key.pane))
            XCTAssertEqual(kept.cursor, reads == true ? cursor : nil)
            XCTAssertEqual(kept.transcript.entries.count, 4)
        }
    }
}
