import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

/// Managed agents in Home's list: lines under their caller, folded past
/// three, never counted, and never hiding a question.
@MainActor
final class HomeWorkerTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func items(workers: Int, asking: Bool = false, unread: Bool = false, working: Int = 0, leadUnread: Bool = false) throws -> [ChatItem] {
        let demo = try XCTUnwrap(DemoData.computers.first)
        let workspaces = try XCTUnwrap(DemoData.home(of: demo.device, now: now)).workspaces
        let question = try XCTUnwrap(workspaces.flatMap(\.chats).compactMap { $0.summary?.question }.first)
        let place = try XCTUnwrap(workspaces.first)
        let sample = try XCTUnwrap(workspaces.flatMap(\.chats).first { $0.summary != nil })
        func chat(_ pane: String) -> Home.ChatRow {
            var chat = sample
            chat.pane = pane
            chat.tab = pane
            chat.title = "Task \(pane)"
            chat.status = .idle
            chat.favorite = nil
            chat.unread = nil
            chat.labelTarget = pane
            chat.summary?.question = nil
            chat.summary?.questions = 0
            chat.summary?.status = .idle
            chat.summary?.standing = .idle
            chat.summary?.running = nil
            chat.summary?.inbox = nil
            return chat
        }
        var chats = [chat("lead")]
        chats[0].unread = leadUnread
        for index in 0..<workers {
            var worker = chat("w\(index)")
            worker.creator = "lead"
            worker.managed = true
            worker.unread = unread
            if asking, index == 0 { worker.summary?.question = question }
            if index < working {
                worker.status = .working
                worker.summary?.status = .working
                worker.summary?.standing = .working
            }
            chats.append(worker)
        }
        return chats.map { ChatItem(computer: demo, workspace: place, chat: $0, lastAnswer: now.addingTimeInterval(-60)) }
    }

    private func state(_ builder: HomeListBuilder, _ items: [ChatItem], sort: AgentSort = .recent) -> HomeListState {
        builder.state(
            HomeRow.sections(sort, chats: items.nested(), agents: []), sort: sort, folded: { _ in false }, unpaired: [], now: now,
            pullRequest: { _ in nil }
        )
    }

    func testWorkersListUnderTheirCallerAndCountForNothing() throws {
        let state = state(HomeListBuilder(), try items(workers: 2, unread: true))
        let section = try XCTUnwrap(state.sections.first)
        XCTAssertEqual(section.count, 1)
        XCTAssertEqual(section.rows.count, 3)
        XCTAssertEqual(state.workers, Set(section.rows.dropFirst()))
        let nested = section.rows.dropFirst().compactMap { state.contents[$0]?.face }
        XCTAssertEqual(nested.map { $0.nested?.continues }, [true, false])
        XCTAssertTrue(nested.allSatisfy { $0.rail == nil && $0.line?.words == "Reported" })
        // Only the last line parts from what follows.
        XCTAssertEqual(state.unseparated, Set(section.rows))
    }

    func testMoreThanThreeFoldUntilTapped() throws {
        let builder = HomeListBuilder()
        let items = try items(workers: 5)
        let folded = try XCTUnwrap(state(builder, items).sections.first?.rows)
        XCTAssertEqual(folded.count, 5)
        let caller = try XCTUnwrap(state(builder, items).contents[try XCTUnwrap(folded.last)]?.folds)
        XCTAssertEqual(caller, folded.first)
        builder.toggleWorkers(of: caller)
        XCTAssertEqual(state(builder, items).sections.first?.rows.count, 7)
    }

    func testAWorkersQuestionShowsInFullAndLiftsItsCaller() throws {
        let state = state(HomeListBuilder(), try items(workers: 5, asking: true), sort: .priority)
        let section = try XCTUnwrap(state.sections.first)
        XCTAssertEqual(section.status, .blocked)
        XCTAssertNotNil(state.contents[try XCTUnwrap(section.rows.last)]?.card)
    }

    func testACallerAtRestWaitsOnItsWorkers() throws {
        let items = try items(workers: 2, working: 1)
        let caller = try XCTUnwrap(items.nested().first)
        XCTAssertEqual(caller.statusLine.words, "Waiting on 1 agent")
        XCTAssertEqual(HomeRow.chat(caller).status, .working)
        XCTAssertEqual(caller.workers.map(\.chat.pane), ["w0", "w1"])
    }

    func testAnUnreadCallerWaitsOnItsWorkersToo() throws {
        let caller = try XCTUnwrap(try items(workers: 1, working: 1, leadUnread: true).nested().first)
        XCTAssertEqual(caller.statusLine.words, "Waiting on 1 agent")
        XCTAssertEqual(HomeRow.chat(caller).status, .working)
        XCTAssertTrue(caller.unread)
    }

    func testAWorkersQuestionShowsItsOwnPullRequest() throws {
        var chats = try items(workers: 1, asking: true)
        let worker = chats[1]
        var other = worker.workspace
        other.id = "worker-workspace"
        chats[1] = ChatItem(computer: worker.computer, workspace: other, chat: worker.chat)
        let caller = try XCTUnwrap(chats.nested().first)
        var asked: [String] = []
        _ = HomeRowContent.workers(of: caller, expanded: false, pullRequest: { asked.append($0.id); return nil }, now: now, offline: false)
        XCTAssertEqual(asked, caller.workers.map(\.workspace.id))
    }

    func testAccountCountsAnUnreadWorkerWhoseCallerIsSettled() throws {
        var chats = try items(workers: 1, unread: true)
        let lead = chats[0]
        var chat = lead.chat
        let json = """
        {"session":"00000000-0000-0000-0000-000000000001","revision":1,"settled":true,
         "limited":false,"scheduled":false,"changed":false,"attempted":false,"expired":false}
        """
        chat.summary?.inbox = try JSONDecoder().decode(ChatInbox.self, from: Data(json.utf8))
        XCTAssertTrue(chats.nested().filter(\.unread).isEmpty)
        chats[0] = ChatItem(computer: lead.computer, workspace: lead.workspace, chat: chat)
        XCTAssertEqual(chats.nested().filter(\.unread).map(\.chat.pane), ["w0"])
    }

    func testUnreadOnlyKeepsACallerWhoseWorkerAsks() throws {
        XCTAssertEqual(try items(workers: 1, asking: true, unread: true).nested().map(\.listsAsUnread), [true])
        XCTAssertEqual(try items(workers: 1, unread: true).nested().map(\.listsAsUnread), [false])
    }

    func testSelectingKeepsWorkersInTheirCallersSection() throws {
        let sections = HomeRow.sections(.priority, chats: try items(workers: 2, working: 1).nested(), agents: [])
        XCTAssertEqual(sections.map(\.status), [.working])
        XCTAssertEqual(sections.first?.selectableChats.map(\.chat.pane), ["lead", "w0", "w1"])
    }

    func testALineKeepsItsTitleBesideTheStatusAtEveryTextSize() throws {
        let state = state(HomeListBuilder(), try items(workers: 1))
        let content = try XCTUnwrap(state.contents[try XCTUnwrap(state.workers.first)])
        for size in [UIContentSizeCategory.large, .accessibilityExtraExtraExtraLarge] {
            let style = HomeRowStyle(traits: UITraitCollection(preferredContentSizeCategory: size), titleLines: 2, detailLines: 2)
            let layout = content.layout(style, width: 362, leading: 20, trailing: 20)
            XCTAssertGreaterThanOrEqual(layout.height, 44)
            XCTAssertGreaterThan(layout.title.width, 0)
            XCTAssertLessThanOrEqual(layout.title.maxX, layout.glyph.minX)
            XCTAssertGreaterThanOrEqual(layout.title.minX, layout.connector.maxX)
        }
    }
}
