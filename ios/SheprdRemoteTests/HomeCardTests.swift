import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

@MainActor
final class HomeCardTests: XCTestCase {
    private let approval = Permission(id: 1, title: "Allow GitHub to run a tool?", options: [
        .init(id: "once", kind: .allowOnce, name: "Allow once"),
        .init(id: "session", kind: .allowAlways, name: "Allow for this session"),
        .init(id: "always", kind: .allowAlways, name: "Always allow"),
        .init(id: "no", kind: .rejectOnce, name: "Decline"),
    ])

    private func sample() throws -> ChatItem {
        let computer = DemoData.studio
        let home = try XCTUnwrap(DemoData.home(of: computer.device))
        let workspace = try XCTUnwrap(home.workspaces.first { !$0.chats.isEmpty })
        return ChatItem(computer: computer, workspace: workspace, chat: try XCTUnwrap(workspace.chats.first))
    }

    func testApprovalOptionsFitInOrderAndKeepTheirActions() throws {
        let item = try sample()
        let style = HomeRowStyle(traits: UITraitCollection(preferredContentSizeCategory: .large), titleLines: 1, detailLines: 1)
        let cell = HomeCardCell(style: .default, reuseIdentifier: nil)
        var answers: [String] = []
        cell.answer = { answers.append($0.id) }
        for width: CGFloat in [720, 362] {
            let layout = HomeCardLayout(item, asked: approval, style: style, width: width, problem: "Try again", offline: false)
            let frames = layout.buttons
            XCTAssertEqual(frames.count, approval.options.count)
            XCTAssertEqual(Set(frames.map(\.minY)).count, width == 720 ? 1 : 2)
            XCTAssertLessThan(try XCTUnwrap(frames.last).maxY, layout.problem.minY)
            cell.frame = CGRect(x: 0, y: 0, width: width, height: layout.height)
            cell.show(item, asked: approval, layout: layout, state: HomeCardState(), style: style)
            cell.layoutIfNeeded()
            answers.removeAll()
            for (option, frame) in zip(approval.options, frames) {
                XCTAssertGreaterThanOrEqual(frame.width, TextMeasure.width(option.name, font: style.cardTitle))
                let center = CGPoint(x: frame.midX, y: frame.midY)
                let button = try XCTUnwrap(cell.contentView.hitTest(center, with: nil) as? CardPillButton)
                XCTAssertEqual(button.currentTitle, option.name)
                button.sendActions(for: .touchUpInside)
            }
            XCTAssertEqual(answers, approval.options.map(\.id))
        }
    }

    func testNarrowCardWrapsSessionLabelAndMovesFollowingChoicesDown() throws {
        let item = try sample()
        let traits = UITraitCollection(preferredContentSizeCategory: .accessibilityExtraLarge)
        let style = HomeRowStyle(traits: traits, titleLines: 1, detailLines: 1)
        let layout = HomeCardLayout(item, asked: approval, style: style, width: 320, problem: nil, offline: false)
        let session = try XCTUnwrap(approval.options.firstIndex { $0.id == "session" })
        XCTAssertEqual(layout.buttons[session].width, layout.question.width)
        XCTAssertGreaterThanOrEqual(layout.buttons[session].height, 2 * style.cardTitle.lineHeight)
        for (above, below) in zip(layout.buttons, layout.buttons.dropFirst()) {
            XCTAssertLessThan(above.maxY, below.minY)
        }
        XCTAssertLessThan(try XCTUnwrap(layout.buttons.last).maxY, layout.card.maxY)
    }
}
