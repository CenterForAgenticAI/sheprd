import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

/// Home's UIKit list: rows keep their content until their agent changes,
/// a row's height is worked out once and holds, and an update that moves
/// rows waits for the list to come to rest.
@MainActor
final class HomeListTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func rows(now: Date? = nil) -> [HomeRow] {
        let now = now ?? self.now
        return DemoData.computers.flatMap { computer -> [HomeRow] in
            let workspaces = DemoData.home(of: computer.device, now: now)?.workspaces ?? []
            return workspaces.flatMap { workspace in
                workspace.chats.map { HomeRow.chat(ChatItem(computer: computer, workspace: workspace, chat: $0)) }
                    + workspace.terminals.filter { $0.agent != nil }
                    .map { HomeRow.agent(TerminalItem(computer: computer, workspace: workspace, terminal: $0)) }
            }
        }
    }

    private func sections(_ rows: [HomeRow]) -> [AgentSort.Section<HomeRow>] {
        var chats: [ChatItem] = [], agents: [TerminalItem] = []
        for row in rows {
            switch row {
            case let .chat(item): chats.append(item)
            case let .agent(item): agents.append(item)
            }
        }
        return HomeRow.sections(.recent, chats: chats, agents: agents)
    }

    private func state(_ builder: HomeListBuilder, _ rows: [HomeRow], folded: Set<String> = [], at now: Date? = nil) -> HomeListState {
        builder.state(
            sections(rows), sort: .recent, folded: { folded.contains($0) }, unpaired: [], now: now ?? self.now,
            pullRequest: { _ in nil }
        )
    }

    func testUnchangedRowsKeepTheirContent() throws {
        let builder = HomeListBuilder()
        let rows = rows()
        XCTAssertGreaterThan(rows.count, 2, "the demo lists several agents")
        let first = state(builder, rows)
        let again = state(builder, rows)
        for (id, content) in first.contents {
            XCTAssertTrue(again.contents[id] === content, "\(id) was built again though nothing changed")
        }

        // One chat goes unread: only its row is built again.
        var changed = rows
        guard let index = changed.firstIndex(where: { if case .chat = $0 { true } else { false } }),
              case var .chat(item) = changed[index] else { return XCTFail("the demo has a chat") }
        var chat = item.chat
        chat.unread = !(chat.unread ?? false)
        item = ChatItem(computer: item.computer, workspace: item.workspace, chat: chat)
        changed[index] = .chat(item)
        let after = state(builder, changed)
        for (id, content) in after.contents where id != changed[index].id {
            XCTAssertTrue(first.contents[id] === content, "\(id) was built again though it did not change")
        }
        let old = try XCTUnwrap(first.contents[changed[index].id])
        let new = try XCTUnwrap(after.contents[changed[index].id])
        XCTAssertFalse(old.looks(like: new), "the unread row draws differently")
        XCTAssertEqual(after.arrangement, first.arrangement, "no row moved")
    }

    func testAMinuteLaterRowsAreBuiltAgain() {
        let builder = HomeListBuilder()
        let rows = rows()
        let first = state(builder, rows)
        let later = state(builder, rows, at: now.addingTimeInterval(61))
        XCTAssertTrue(first.contents.contains { later.contents[$0.key] !== $0.value }, "times such as 5m age")
    }

    func testAFoldedSectionKeepsItsCountButNoRows() {
        let builder = HomeListBuilder()
        let rows = rows()
        let keys = Set(sections(rows).map { ChatList.key($0, sort: .recent) })
        let folded = state(builder, rows, folded: keys)
        XCTAssertTrue(folded.sections.allSatisfy(\.rows.isEmpty))
        XCTAssertEqual(folded.sections.reduce(0) { $0 + $1.count }, rows.count)
        XCTAssertTrue(folded.contents.isEmpty)
    }

    func testTheLastRowAndOnesBeforeACardHaveNoSeparator() {
        let builder = HomeListBuilder()
        let state = state(builder, rows())
        for ids in state.sections.map(\.rows) where !ids.isEmpty {
            XCTAssertTrue(state.unseparated.contains(ids[ids.count - 1]))
            for (index, id) in ids.dropLast().enumerated() {
                let beforeCard = state.contents[ids[index + 1]]?.card != nil
                XCTAssertEqual(state.unseparated.contains(id), beforeCard, id)
            }
        }
    }

    func testAQuestionIsACardAndAWorkingTurnCounts() throws {
        let contents = state(HomeListBuilder(), rows()).contents.values
        for content in contents {
            guard content.id.hasPrefix("chat/"), case let .chat(item)? = rows().first(where: { $0.id == content.id }) else { continue }
            XCTAssertEqual(content.card != nil, item.question != nil, content.id)
            if item.working, item.chat.summary?.turnStartedMs != nil {
                guard case .timer = content.face.trailing else { return XCTFail("\(content.id) works without its timer") }
            }
        }
        XCTAssertEqual(HomeRowContent.elapsed(42), "0:42")
        XCTAssertEqual(HomeRowContent.elapsed(12 * 60 + 5), "12:05")
        XCTAssertEqual(HomeRowContent.elapsed(3723), "1:02:03")
    }

    func testARowsLayoutIsWorkedOutOnceAndFitsItsText() throws {
        let traits = UITraitCollection(preferredContentSizeCategory: .large)
        let one = HomeRowStyle(traits: traits, titleLines: 1, detailLines: 1)
        let five = HomeRowStyle(traits: traits, titleLines: 5, detailLines: 5)
        let contents = state(HomeListBuilder(), rows()).contents.values.filter { $0.card == nil }
        XCTAssertFalse(contents.isEmpty)
        for content in contents {
            let short = content.layout(one, width: 360, leading: 20, trailing: 20)
            XCTAssertGreaterThanOrEqual(short.height, HomeRowStyle.minimumHeight)
            XCTAssertEqual(content.layout(one, width: 360, leading: 20, trailing: 20).height, short.height)
            let tall = content.layout(five, width: 360, leading: 20, trailing: 20)
            XCTAssertGreaterThanOrEqual(tall.height, short.height, "more lines never shorten a row")
            // Everything sits inside the row, the text right of the leading rail.
            for frame in [short.title, short.detail, short.rail] {
                XCTAssertGreaterThanOrEqual(frame.minY, 0, content.id)
                XCTAssertLessThanOrEqual(frame.maxY, short.height, content.id)
            }
            XCTAssertGreaterThan(short.title.minX, short.rail.maxX)
            XCTAssertLessThanOrEqual(short.title.maxX, short.chevron.minX)
            if !content.face.place.isEmpty {
                XCTAssertGreaterThanOrEqual(short.place.minY, short.detail.maxY, content.id)
                XCTAssertLessThanOrEqual(short.place.maxY, short.height, content.id)
            }
            if content.face.unread {
                XCTAssertGreaterThan(short.dot.width, 0, content.id)
                XCTAssertGreaterThanOrEqual(short.dot.minX, short.title.maxX, content.id)
                if short.time.width > 0 {
                    XCTAssertLessThan(short.dot.maxX, short.time.minX, content.id)
                }
            }
        }
    }

    func testTheListReadsTheModelButNotWhileScrolling() throws {
        final class Rows { var rows: [HomeRow] = [] }
        let source = Rows()
        source.rows = rows()
        let controller = HomeListController(model: AppModel(), window: nil)
        controller.loadViewIfNeeded()
        let sections = sections
        controller.show(
            HomeListFeed(sort: .recent) { (sections(source.rows), []) },
            titleLines: RowLines.titleDefault, detailLines: RowLines.detailDefault
        )
        controller.refresh()
        let listed = { controller.state.sections.reduce(0) { $0 + $1.rows.count } }
        XCTAssertEqual(listed(), source.rows.count)

        // A row goes while the person scrolls: nothing moves until the
        // list comes to rest.
        source.rows.removeLast()
        controller.isScrolling = { true }
        controller.modelChanged()
        XCTAssertTrue(controller.stale)
        XCTAssertEqual(listed(), source.rows.count + 1)

        controller.isScrolling = { false }
        controller.refresh()
        XCTAssertFalse(controller.stale)
        XCTAssertEqual(listed(), source.rows.count)
    }
}
