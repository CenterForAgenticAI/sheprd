import SheprdRemoteCore
import SwiftUI
import UIKit
import XCTest
@testable import SheprdRemote

@MainActor
final class ComposerTypingTests: XCTestCase {
    private let phone = CGRect(x: 0, y: 0, width: 402, height: 874)
    private let pad = CGRect(x: 0, y: 0, width: 1032, height: 1376)

    func testComposerDisablesInlinePredictionsAndKeepsSystemAutocorrection() {
        let view = PicturesTextView()
        XCTAssertEqual(view.inlinePredictionType, .no)
        XCTAssertEqual(view.autocorrectionType, .default)
    }

    func testRefreshDuringKeyboardEditPreservesTextAndCaretUntilDraftChanges() {
        let draft = TurnReviewDraft()
        draft.text = "typ here"
        let field = ComposerField(placeholder: "", text: Binding(get: { draft.text }, set: { draft.text = $0 }),
                                  focused: .constant(false)) { _ in }
        let coordinator = field.makeCoordinator()
        let view = PicturesTextView()
        coordinator.updateText(in: view)
        XCTAssertEqual(view.text, "typ here")

        // Refresh between the keyboard editing the view and its delegate callback.
        view.text = "type here"
        view.selectedRange = NSRange(location: 4, length: 0)
        coordinator.updateText(in: view)
        XCTAssertEqual(view.text, "type here")
        XCTAssertEqual(view.selectedRange, NSRange(location: 4, length: 0))
        coordinator.textViewDidChange(view)
        XCTAssertEqual(draft.text, "type here")

        // A real external edit can even return to the previous draft before the next render.
        draft.text = "typ here"
        coordinator.updateText(in: view)
        XCTAssertEqual(view.text, draft.text)
        XCTAssertEqual(view.selectedRange, NSRange(location: draft.text.utf16.count, length: 0))
    }

    func testSharedDraftWaitsForLocalEditAndResumesAfterSync() {
        let draft = TurnReviewDraft()
        draft.text = "typ"
        let gate = ComposerField.SharedDraftGate()
        let field = ComposerField(placeholder: "", text: Binding(get: { draft.text }, set: { draft.text = $0 }),
                                  focused: .constant(false), sharedDraftGate: gate) { _ in }
        let coordinator = field.makeCoordinator()
        let view = PicturesTextView()
        coordinator.updateText(in: view)
        var shared = DraftSync()
        let other = UUID()
        shared.restored(draft.text)
        XCTAssertNil(shared.observe(Draft(text: "typ", editor: other), typed: draft.text))

        // Simulate a remote edit between the local mutation and delegate callback.
        view.text = "type"
        let remote = Draft(text: "hello", editor: other)
        XCTAssertFalse(gate.canObserve())
        XCTAssertTrue(gate.waiting)
        coordinator.updateText(in: view)
        XCTAssertEqual(view.text, "type")
        coordinator.textViewDidChange(view)
        XCTAssertTrue(gate.canObserve())
        XCTAssertFalse(gate.waiting)
        XCTAssertNil(shared.observe(remote, typed: draft.text))
        XCTAssertEqual(draft.text, "type")
        XCTAssertNotNil(shared.edited(draft.text))
        shared.delivered(draft.text, reached: true)
        XCTAssertEqual(shared.observe(Draft(text: "next", editor: other), typed: draft.text), "next")

        // A deliberate clear still wins over an unpublished edit.
        view.text = "typed"
        XCTAssertFalse(gate.canObserve())
        draft.text = ""
        coordinator.updateText(in: view)
        XCTAssertEqual(view.text, "")
        XCTAssertTrue(gate.canObserve())
    }

    func testMarkedTextSurvivesRefreshThenExternalInsertionUsesUTF16() throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = UIWindow(windowScene: scene)
        let controller = UIViewController()
        window.rootViewController = controller
        let view = PicturesTextView()
        view.frame = controller.view.bounds
        controller.view.addSubview(view)
        window.isHidden = false
        defer { view.resignFirstResponder(); window.isHidden = true }

        let draft = TurnReviewDraft()
        let gate = ComposerField.SharedDraftGate()
        let field = ComposerField(placeholder: "", text: Binding(get: { draft.text }, set: { draft.text = $0 }),
                                  focused: .constant(true), sharedDraftGate: gate) { _ in }
        let coordinator = field.makeCoordinator()
        view.delegate = coordinator
        coordinator.updateText(in: view)
        XCTAssertTrue(view.becomeFirstResponder())
        view.insertText("A")
        XCTAssertEqual(draft.text, "A")
        view.setMarkedText("かな", selectedRange: NSRange(location: 1, length: 0))
        let selection = view.selectedRange
        XCTAssertFalse(gate.canObserve())
        coordinator.updateText(in: view)
        let marked = try XCTUnwrap(view.markedTextRange)
        XCTAssertEqual(view.text(in: marked), "かな")
        XCTAssertEqual(view.selectedRange, selection)
        view.unmarkText()
        XCTAssertNil(view.markedTextRange)
        XCTAssertTrue(gate.canObserve())

        draft.text = "🎉 next"
        coordinator.parent.insertion = .constant("🎉".utf16.count)
        coordinator.updateText(in: view)
        XCTAssertEqual(view.text, draft.text)
        XCTAssertEqual(view.selectedRange, NSRange(location: 2, length: 0))
    }

    func testOnlyAKeyboardTakingTheBottomOfTheScreenCovers() {
        XCTAssertTrue(ComposerTyping.covers(CGRect(x: 0, y: 538, width: 402, height: 336), screen: phone))
        XCTAssertTrue(ComposerTyping.covers(CGRect(x: 0, y: 950, width: 1032, height: 426), screen: pad))
        // Put away, a floating keyboard, and a hardware keyboard's shortcut bar.
        XCTAssertFalse(ComposerTyping.covers(CGRect(x: 0, y: 874, width: 402, height: 336), screen: phone))
        XCTAssertFalse(ComposerTyping.covers(CGRect(x: 600, y: 900, width: 320, height: 260), screen: pad))
        XCTAssertFalse(ComposerTyping.covers(CGRect(x: 0, y: 1307, width: 1032, height: 69), screen: pad))
        XCTAssertFalse(ComposerTyping.covers(.zero, screen: phone))
    }

    func testTypingFollowsBothTheKeyboardAndTheComposersFocus() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let chrome = ChatChromeState()
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        func show(focused: Bool) {
            window.rootViewController = UIHostingController(rootView: Color.clear.modifier(ComposerTyping(focused: focused, chrome: chrome)))
            window.isHidden = false
            window.layoutIfNeeded()
        }
        func keyboard(up: Bool) {
            let screen = scene.screen.bounds
            let frame = CGRect(x: 0, y: up ? screen.height - 336 : screen.height, width: screen.width, height: 336)
            NotificationCenter.default.post(name: UIResponder.keyboardWillChangeFrameNotification, object: scene.screen,
                                            userInfo: [UIResponder.keyboardFrameEndUserInfoKey: frame])
        }
        func settle() async throws { try await Task.sleep(for: .milliseconds(200)) }

        show(focused: true)
        try await settle()
        XCTAssertFalse(chrome.typing)
        keyboard(up: true)
        try await settle()
        XCTAssertTrue(chrome.typing)
        keyboard(up: false)
        try await settle()
        XCTAssertFalse(chrome.typing)

        // Another field's keyboard leaves the chat as it is.
        show(focused: false)
        try await settle()
        keyboard(up: true)
        try await settle()
        XCTAssertFalse(chrome.typing)
    }
}
