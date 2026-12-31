import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

/// Managed agents in Home's list: lines under their caller, folding only
/// reports, never counted, and never hiding a question.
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
        let state = state(HomeListBuilder(), try items(workers: 4, working: 4))
        let section = try XCTUnwrap(state.sections.first)
        XCTAssertEqual(section.count, 1)
        XCTAssertEqual(section.rows.count, 5)
        XCTAssertEqual(state.workers, Set(section.rows.dropFirst()))
        let nested = section.rows.dropFirst().compactMap { state.contents[$0]?.face }
        XCTAssertEqual(nested.map { $0.nested?.first }, [true, false, false, false])
        XCTAssertEqual(nested.map { $0.nested?.continues }, [true, true, true, false])
        XCTAssertTrue(nested.allSatisfy { $0.rail == nil && $0.line?.glyph == .working })
        XCTAssertEqual(state.unseparated, Set(section.rows.dropFirst()))
    }

    func testReportDisclosureKeepsItsPlaceAndLatestTime() throws {
        let builder = HomeListBuilder()
        var chats = try items(workers: 5, unread: true, working: 1)
        chats[3].lastAnswer = now
        let folded = state(builder, chats)
        let rows = try XCTUnwrap(folded.sections.first?.rows)
        XCTAssertEqual(rows.count, 3)
        let header = try XCTUnwrap(folded.contents[try XCTUnwrap(rows.last)])
        let caller = try XCTUnwrap(header.folds)
        XCTAssertEqual(caller, rows.first)
        XCTAssertEqual(header.face.nested?.expanded, false)
        XCTAssertEqual(header.face.line?.clock, .ago(now))
        builder.toggleWorkers(of: caller)
        let open = state(builder, chats)
        let expanded = try XCTUnwrap(open.sections.first?.rows)
        XCTAssertEqual(Array(expanded.prefix(3)), rows)
        XCTAssertEqual(open.contents[header.id]?.face.nested?.expanded, true)
        XCTAssertTrue(open.unseparated.contains(header.id))
        let reports = expanded.dropFirst(3).compactMap { open.contents[$0] }
        XCTAssertEqual(reports.count, 4)
        XCTAssertTrue(reports.allSatisfy { $0.face.line?.glyph == .reported && $0.route != nil })
        XCTAssertEqual(reports.first?.face.nested?.first, true)
        XCTAssertEqual(reports.last?.face.nested?.continues, false)
        builder.toggleWorkers(of: caller)
        XCTAssertEqual(state(builder, chats).sections.first?.rows, rows)
    }

    func testUnreadWorkerWithRunningShellKeepsItsBackgroundMark() throws {
        var chats = try items(workers: 1, unread: true)
        let worker = chats[1]
        var chat = worker.chat
        chat.summary?.running = 1
        chats[1] = ChatItem(computer: worker.computer, workspace: worker.workspace, chat: chat)
        let list = state(HomeListBuilder(), chats)
        let content = try XCTUnwrap(list.contents[try XCTUnwrap(list.workers.first)])
        XCTAssertNil(content.folds)
        XCTAssertEqual(content.face.line?.glyph, .background)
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

    func testAWorkerGetsTheWholeLineAfterItsGlyphAtEveryTextSize() throws {
        let state = state(HomeListBuilder(), try items(workers: 1, working: 1))
        let content = try XCTUnwrap(state.contents[try XCTUnwrap(state.workers.first)])
        for size in [UIContentSizeCategory.large, .accessibilityExtraExtraExtraLarge] {
            let style = HomeRowStyle(traits: UITraitCollection(preferredContentSizeCategory: size), titleLines: 2, detailLines: 2)
            let layout = content.layout(style, width: 362, leading: 20, trailing: 20)
            XCTAssertGreaterThanOrEqual(layout.height, 44)
            XCTAssertGreaterThan(layout.title.width, 0)
            XCTAssertEqual(layout.title.maxX, 342)
            XCTAssertTrue(layout.status.isEmpty)
            XCTAssertEqual(layout.glyph.minX, 20)
            XCTAssertGreaterThan(layout.title.minX, layout.glyph.maxX)
            XCTAssertEqual(layout.connector.minX, layout.glyph.midX)
        }
    }

    func testReportTimeMovesBelowTheCountWhenSpaceIsTight() throws {
        let state = state(HomeListBuilder(), try items(workers: 10))
        let content = try XCTUnwrap(state.contents[try XCTUnwrap(state.workers.first)])
        let traits = UITraitCollection(preferredContentSizeCategory: .accessibilityLarge)
        let style = HomeRowStyle(traits: traits, titleLines: 1, detailLines: 1)
        let layout = content.layout(style, width: 300, leading: 20, trailing: 20)
        XCTAssertGreaterThan(layout.status.minY, layout.title.maxY)
        XCTAssertLessThan(layout.status.maxX, layout.accessory.minX)
        XCTAssertLessThanOrEqual(layout.status.maxY, layout.height)
    }
}
