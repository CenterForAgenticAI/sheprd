import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

/// Closing a row: it shows it is closing, closes once, and a refusal
/// reaches the person wherever they are by then.
@MainActor
final class RowCloseTests: XCTestCase {
    private struct Refused: LocalizedError { var errorDescription: String? { "Refused" } }

    private func demo() throws -> (AppModel, CloseTarget) {
        let model = AppModel()
        model.fleet.startDemo()
        let chat = try XCTUnwrap(model.fleet.chatItems.first)
        return (model, .chat(chat.key, title: chat.chat.title))
    }

    private func wait(_ what: String, until done: () -> Bool) async throws {
        for _ in 0..<100 where !done() { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertTrue(done(), what)
    }

    func testRecentlyClosedHistoryRequiresHostSupportAndUsesCloseTime() throws {
        let old = try JSONDecoder().decode(ContinuationReply.self, from: Data("{}".utf8))
        XCTAssertNil(old.closed)
        let data = Data("""
        {"closed":true,"sessions":[{"id":"s","title":"Fix","agent":"claude","folder":"app",
         "messages":2,"missing":false,"updated":100,"closed_ms":250}]}
        """.utf8)
        let reply = try JSONDecoder().decode(ContinuationReply.self, from: data)
        XCTAssertEqual(reply.closed, true)
        let row = try XCTUnwrap(reply.sessions?.first)
        XCTAssertEqual(row.closed_ms, 250)
        XCTAssertEqual(row.updated, 100)
    }

    func testUndoCancelsOnlyTheOriginalChatClose() async throws {
        let (model, target) = try demo()
        var sent = 0
        model.close(target, undoWindow: .milliseconds(50)) { _ in sent += 1 }
        let first = try XCTUnwrap(model.pendingChatCloses.last)
        model.undoChatClose(first)
        XCTAssertTrue(model.closing.isEmpty)
        model.close(target, undoWindow: .seconds(1)) { _ in sent += 1 }
        model.undoChatClose(first)
        try await Task.sleep(for: .milliseconds(150))
        XCTAssertEqual(sent, 0)
        XCTAssertTrue(model.closing.contains(target.id))
        model.keepChatOpen(first.key)
        XCTAssertTrue(model.pendingChatCloses.isEmpty)
        XCTAssertTrue(model.closing.isEmpty)
    }

    func testReconnectInvalidatesDelayedChatClose() async throws {
        let (model, target) = try demo()
        model.close(target, undoWindow: .milliseconds(50)) { _ in XCTFail("Stale close") }
        model.fleet.updateDemo { machines in
            for index in machines.indices { machines[index].connectionID = UUID() }
        }
        try await wait("stale close cancelled") { model.closing.isEmpty }
        XCTAssertTrue(model.pendingChatCloses.isEmpty)
        XCTAssertNotNil(model.notice)
    }

    func testARefusalIsToldOnTheScreenWhileItShows() async throws {
        let (model, target) = try demo()
        let refusals = CloseRefusals()
        refusals.shown = true
        model.close(target, refusals: refusals, undoWindow: .zero) { _ in throw Refused() }
        XCTAssertEqual(model.closing, [target.id])
        try await wait("closing ends") { model.closing.isEmpty }
        XCTAssertEqual(refusals.reason, "Refused")
        XCTAssertNil(model.notice)
    }

    func testARefusalAfterLeavingTheScreenBecomesTheNotice() async throws {
        let (model, target) = try demo()
        let refusals = CloseRefusals()
        refusals.shown = true
        model.close(target, refusals: refusals, undoWindow: .zero) { _ in
            refusals.shown = false
            throw Refused()
        }
        try await wait("closing ends") { model.closing.isEmpty }
        XCTAssertNil(refusals.reason)
        XCTAssertEqual(model.notice, "Refused")
        XCTAssertEqual(model.noticeTitle, "It did not close")
    }

    func testARowClosesOnceAndShowsItUntilItLeavesTheLists() async throws {
        let (model, target) = try demo()
        var sent = 0
        model.close(target, undoWindow: .milliseconds(50)) { _ in sent += 1 }
        model.close(target, undoWindow: .milliseconds(50)) { _ in sent += 1 }
        try await wait("sent") { sent > 0 }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(sent, 1)
        XCTAssertEqual(model.closing, [target.id], "Still listed, so still closing")
        model.fleet.updateDemo { machines in for index in machines.indices { machines[index].home = nil } }
        try await wait("closing ends") { model.closing.isEmpty }
        XCTAssertNil(model.notice)
    }

    func testMovingFocusInASplitTabKeepsTheCloseInProgress() async throws {
        let (model, _) = try demo()
        let item = try XCTUnwrap(model.fleet.terminalItems.first { $0.closeTarget != nil })
        var first = try XCTUnwrap(item.terminal.firstPane)
        first.focused = false
        var second = first
        second.pane += "-split"
        second.focused = true
        let original = try XCTUnwrap(item.closeTarget)
        var sent: [CloseTarget] = []
        model.close(original) { sent.append($0) }
        var split = item.terminal
        split.panes = [first, second]
        var workspace = item.workspace
        workspace.terminals = [split]
        model.fleet.updateDemo { machines in
            let index = machines.firstIndex { $0.computer.device == item.computer.device }
            if let index { machines[index].home?.workspaces = [workspace] }
        }
        let updated = try XCTUnwrap(model.fleet.terminalItems.first { $0.id == item.id }?.closeTarget)
        XCTAssertNotEqual(original, updated, "The request now addresses another pane")
        XCTAssertTrue(model.closing.contains(updated.id))
        model.close(updated) { sent.append($0) }
        try await wait("sent") { !sent.isEmpty }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(sent, [original])
        XCTAssertEqual(model.closing, [updated.id])
        model.fleet.updateDemo { machines in for index in machines.indices { machines[index].home = nil } }
        try await wait("closing ends") { model.closing.isEmpty }
    }

    func testHomeHoldsStillWhileItAsks() async throws {
        let (model, _) = try demo()
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let controller = HomeListController(model: model, window: nil)
        window.rootViewController = controller
        window.isHidden = false
        window.layoutIfNeeded()
        defer { window.isHidden = true }
        controller.isScrolling = { false }
        // Rows of its own, so the person's sort and filters do not matter.
        var chats = model.fleet.chatItems
        XCTAssertGreaterThan(chats.count, 1)
        controller.show(
            HomeListFeed(sort: .recent) { (HomeRow.sections(.recent, chats: chats, agents: []), []) },
            titleLines: RowLines.titleDefault, detailLines: RowLines.detailDefault
        )
        controller.refresh()
        // Rows are measured again once one was laid out at its width.
        controller.view.layoutIfNeeded()
        try await Task.sleep(for: .milliseconds(500))
        let order = { controller.state.sections.flatMap(\.rows) }
        let before = order()
        // The row above the one asked about goes, which would move it up.
        let above = try XCTUnwrap(before.first), id = before[1]
        let target = try XCTUnwrap(controller.state.contents[id]?.close)

        controller.confirmClose(target, row: id)
        let dialog = try XCTUnwrap(controller.presentedViewController as? UIAlertController)
        let rect = controller.rect(ofRow: id)
        chats.removeAll { HomeRow.chat($0).id == above }
        controller.modelChanged()
        // One already on its way when the dialog opened.
        controller.refresh()
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertTrue(controller.stale)
        XCTAssertEqual(order(), before)
        XCTAssertEqual(controller.rect(ofRow: id), rect)

        dialog.dismiss(animated: false)
        try await wait("the list catches up") { order() == Array(before.dropFirst()) }
        XCTAssertFalse(controller.stale)
        XCTAssertNotEqual(controller.rect(ofRow: id), rect)
    }
}
