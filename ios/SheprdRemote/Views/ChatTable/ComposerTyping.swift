import SwiftUI
import UIKit

/// Tells the chat's chrome while the on-screen keyboard is up for the
/// composer, so the pills, suggestions, and credit line make room for the
/// conversation. A hardware keyboard covers nothing and hides nothing.
struct ComposerTyping: ViewModifier {
    let focused: Bool
    let chrome: ChatChromeState
    @State private var covered = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Whether a keyboard at `frame` takes the bottom of `screen`: not an
    /// iPad's floating keyboard, nor the shortcut bar of a hardware one.
    nonisolated static func covers(_ frame: CGRect, screen: CGRect) -> Bool {
        let shown = frame.intersection(screen)
        return !shown.isNull && shown.width >= screen.width - 1 && shown.height > 120
    }

    func body(content: Content) -> some View {
        content
            .animation(Self.motion(reduceMotion: reduceMotion), value: chrome.typing)
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
                guard let screen = note.object as? UIScreen,
                      let frame = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
                covered = Self.covers(frame, screen: screen.bounds)
            }
            .onChange(of: focused && covered) { _, typing in chrome.typing = typing }
            .onDisappear { chrome.typing = false }
    }

    static func motion(reduceMotion: Bool) -> Animation {
        reduceMotion ? .easeOut(duration: Tokens.Motion.quick) : .snappy(duration: Tokens.Motion.quick)
    }
}
