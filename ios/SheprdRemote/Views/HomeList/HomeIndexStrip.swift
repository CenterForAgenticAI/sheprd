import SheprdRemoteCore
import SwiftUI
import UIKit

/// Home's index on the list's trailing edge, in UIKit beside its table:
/// each section's letter, then a dot per agent in its status's color, so a
/// list of three sections still has a mark for every agent. A touch or a
/// drag along it scrolls there (`EdgeIndexStrip` is the SwiftUI original).
///
/// Its marks are bare layers, set again only when the entries they show
/// change, so the computers' updates cost it nothing otherwise.
final class HomeIndexStrip: UIView {
    var jump: (String) -> Void = { _ in }

    private var parts: [EdgeIndex.Part] = []
    private var entries: [EdgeIndex.Entry] = []
    private var shownHeight: CGFloat = -1
    private var marks: [CALayer] = []
    /// Where the marks start, centered on the strip.
    private var top: CGFloat = 0
    /// The entry under the finger, for the haptic as it changes.
    private var touched: String?
    private let haptic = UISelectionFeedbackGenerator()
    private var letters: [String: CGImage] = [:]

    static let letterHeight: CGFloat = 15
    static let dotHeight: CGFloat = 8
    static let width: CGFloat = 18

    override init(frame: CGRect) {
        super.init(frame: frame)
        // VoiceOver moves by the section headers instead, as with the
        // system index.
        accessibilityElementsHidden = true
        registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitDisplayScale.self]) { (strip: HomeIndexStrip, _) in
            strip.letters = [:]
            strip.shownHeight = -1
            strip.setNeedsLayout()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// Shows `parts`' entries.
    func show(_ parts: [EdgeIndex.Part]) {
        let changed = parts.count != self.parts.count || zip(parts, self.parts).contains { new, old in
            new.target != old.target || new.title != old.title || new.rows.count != old.rows.count
                || zip(new.rows, old.rows).contains { $0.id != $1.id || $0.status != $1.status }
        }
        guard changed else { return }
        self.parts = parts
        shownHeight = -1
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.height != shownHeight else { return }
        shownHeight = bounds.height
        let letters = CGFloat(parts.count)
        let dots = (bounds.height - letters * Self.letterHeight) / Self.dotHeight
        let next = EdgeIndex.entries(parts, capacity: parts.count + max(Int(dots), 0))
        entries = next
        draw()
    }

    private func draw() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        while marks.count < entries.count {
            let mark = CALayer()
            mark.contentsGravity = .center
            layer.addSublayer(mark)
            marks.append(mark)
        }
        let total = entries.reduce(0) { $0 + Self.height($1) }
        top = max(floor((bounds.height - total) / 2), 0)
        var y = top
        let scale = traitCollection.displayScale
        for (index, mark) in marks.enumerated() {
            guard index < entries.count else {
                mark.isHidden = true
                continue
            }
            mark.isHidden = false
            let height = Self.height(entries[index])
            switch entries[index].mark {
            case let .letter(letter):
                mark.frame = CGRect(x: 0, y: y, width: Self.width, height: height)
                mark.contentsScale = scale
                mark.contents = image(letter)
                mark.backgroundColor = nil
                mark.cornerRadius = 0
            case let .dot(status):
                mark.frame = CGRect(x: (Self.width - 5) / 2, y: y + (height - 5) / 2, width: 5, height: 5)
                mark.contents = nil
                mark.backgroundColor = UIColor(status.color).resolvedColor(with: traitCollection).cgColor
                mark.cornerRadius = 2.5
            }
            y += height
        }
    }

    private static func height(_ entry: EdgeIndex.Entry) -> CGFloat {
        if case .letter = entry.mark { letterHeight } else { dotHeight }
    }

    /// `letter` in the tint, drawn once.
    private func image(_ letter: String) -> CGImage? {
        if let image = letters[letter] { return image }
        let attributes: [NSAttributedString.Key: Any] = [
            .font: UIFont.systemFont(ofSize: 11, weight: .semibold),
            .foregroundColor: tintColor.resolvedColor(with: traitCollection),
        ]
        let size = (letter as NSString).size(withAttributes: attributes)
        let format = UIGraphicsImageRendererFormat(for: traitCollection)
        let image = UIGraphicsImageRenderer(size: size, format: format).image { _ in
            (letter as NSString).draw(at: .zero, withAttributes: attributes)
        }.cgImage
        letters[letter] = image
        return image
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        haptic.prepare()
        touches.first.map { touch($0.location(in: self).y) }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        touches.first.map { touch($0.location(in: self).y) }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) { touched = nil }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { touched = nil }

    /// Scrolls to the entry at `y` along the strip.
    private func touch(_ y: CGFloat) {
        var bottom = top
        for entry in entries {
            bottom += Self.height(entry)
            if y < bottom || entry == entries.last {
                guard touched != entry.target else { return }
                touched = entry.target
                haptic.selectionChanged()
                jump(entry.target)
                return
            }
        }
    }
}
