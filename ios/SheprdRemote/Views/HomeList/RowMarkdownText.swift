import SheprdRemoteCore
import SwiftUI
import UIKit

/// An agent row's title or preview with its inline Markdown drawn
/// (`RowMarkdown`): bold, italic, monospaced code on a tint, and links in
/// the accent colour. Links stay untappable; the whole row opens the chat.
enum RowMarkdownText {
    /// For Home's UIKit list, in `font` and `color`.
    static func attributed(_ text: String, font: UIFont, color: UIColor) -> NSAttributedString {
        let out = NSMutableAttributedString()
        for span in RowMarkdown.spans(text) {
            var traits = font.fontDescriptor.symbolicTraits
            if span.bold { traits.insert(.traitBold) }
            if span.italic { traits.insert(.traitItalic) }
            var spanFont = font.fontDescriptor.withSymbolicTraits(traits).map { UIFont(descriptor: $0, size: font.pointSize) } ?? font
            var attributes: [NSAttributedString.Key: Any] = [.foregroundColor: span.link ? UIColor.tintColor : color]
            if span.code {
                spanFont = .monospacedSystemFont(ofSize: font.pointSize * 0.94, weight: span.bold ? .semibold : .regular)
                attributes[.backgroundColor] = UIColor.tertiarySystemFill
            }
            attributes[.font] = spanFont
            out.append(NSAttributedString(string: span.text, attributes: attributes))
        }
        return out
    }

    /// For the SwiftUI rows, keeping the font the view sets.
    static func text(_ text: String) -> Text {
        var out = AttributedString()
        for span in RowMarkdown.spans(text) {
            var part = AttributedString(span.text)
            var intent: InlinePresentationIntent = []
            if span.bold { intent.insert(.stronglyEmphasized) }
            if span.italic { intent.insert(.emphasized) }
            if span.code {
                intent.insert(.code)
                part.backgroundColor = Color(uiColor: .tertiarySystemFill)
            }
            if !intent.isEmpty { part.inlinePresentationIntent = intent }
            if span.link { part.foregroundColor = .accentColor }
            out += part
        }
        return Text(out)
    }
}
