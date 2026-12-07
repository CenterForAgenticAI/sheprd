import SwiftUI
import XCTest
@testable import SheprdRemote

/// The agent banner's window takes the touches on the banner and lets the
/// rest through. SwiftUI content hit-tests as its hosting view itself, so
/// a window that passed through every hit on that view let the banner's
/// own buttons, Close and Open chat, take no touch at all.
@MainActor
final class AgentBannerWindowTests: XCTestCase {
    func testOnlyAnActiveAppCanReplaceClipboardText() {
        let board = UIPasteboard.withUniqueName()
        defer { UIPasteboard.remove(withName: board.name) }
        board.string = "Original"
        for state in [UIApplication.State.background, .inactive] {
            XCTAssertFalse(AgentControl.copy("Replacement", to: board, while: state))
            XCTAssertEqual(board.string, "Original")
        }
        XCTAssertTrue(AgentControl.copy("Replacement", to: board, while: .active))
        XCTAssertEqual(board.string, "Replacement")
    }

    func testPasteConfirmationTemporarilyTakesPrecedenceOverGuide() {
        let agents = AgentControl()
        let guide = AgentControl.Banner(computer: "Mac A", text: "Look here", note: true, from: .chat(pane: "a"))
        let paste = AgentControl.Banner(computer: "Mac B", text: "Copied", note: true, from: .chat(pane: "b"), showsOverGuide: true)
        agents.guide = guide
        agents.highlight = .haptics
        agents.banner = paste
        XCTAssertEqual(agents.visibleBanner, paste)

        agents.dismiss(guide)
        XCTAssertEqual(agents.visibleBanner, paste)
        agents.dismiss(paste)
        XCTAssertEqual(agents.visibleBanner, guide)
        XCTAssertEqual(agents.highlight, .haptics)
        agents.dismiss(guide)
        XCTAssertNil(agents.visibleBanner)
        XCTAssertNil(agents.highlight)
    }

    func testTouchesOnTheBannerReachItAndOthersFallThrough() throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = PassThroughWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 400, height: 800)
        let host = UIHostingController(rootView: Button("Close") {}.frame(width: 120, height: 44).frame(maxHeight: .infinity, alignment: .top))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true }
        host.view.layoutIfNeeded()
        let onButton = CGPoint(x: 200, y: 22)

        // What the old check saw: the hosting view itself, even on a button.
        XCTAssertTrue(host.view.hitTest(host.view.convert(onButton, from: window), with: nil) === host.view)

        // No banner shown: everything falls through.
        XCTAssertNil(window.hitTest(onButton, with: nil))
        // The banner's frame takes its touches, and only those.
        window.touchable = CGRect(x: 0, y: 0, width: 400, height: 100)
        XCTAssertNotNil(window.hitTest(onButton, with: nil))
        XCTAssertNil(window.hitTest(CGPoint(x: 200, y: 400), with: nil))
    }
}
