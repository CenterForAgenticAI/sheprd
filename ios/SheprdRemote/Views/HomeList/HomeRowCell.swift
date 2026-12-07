import SheprdRemoteCore
import SwiftUI
import UIKit

/// A chat or terminal agent in Home's list, drawn as `ChatRowLabel` and
/// `AgentTerminalRowLabel` draw it, at the speed of a plain table row.
///
/// Showing a row sets finished text and pictures (`HomeRowContent`) and
/// places them at frames worked out once per row and width
/// (`HomeRowLayout`): no Auto Layout, no text measured, and no picture
/// drawn while scrolling. Only the text is in views; the tile, badge,
/// pills, dot, chevron, and separator are bare layers showing cached
/// bitmaps, which a cell going in and out of reuse does not have to tell
/// about traits, visibility, or touches.
final class HomeRowCell: UITableViewCell {
    static let reuseID = "HomeRow"

    private let dot = HomeRowCell.layer()
    private let tile = HomeRowCell.layer()
    private let disc = HomeRowCell.layer()
    private let draft = HomeRowCell.layer()
    private let pill = HomeRowCell.layer()
    private let chevron = HomeRowCell.layer()
    private let separator = HomeRowCell.layer()
    private var tags: [CALayer] = []
    private let title = UILabel()
    private let time = UILabel()
    private let detail = UILabel()
    /// A working agent's three pulsing dots as bare `CALayer`s (zero `UIImageView`
    /// or SF Symbol effect engine allocations during cell reuse).
    private var dotLayers: [CALayer] = []
    private var dotsShown = false

    private(set) var content: HomeRowContent?
    private var style: HomeRowStyle?
    /// Says the width and margins it was laid out at, so the list can
    /// measure the rows it has not shown at the same.
    var reportsGeometry: ((RowGeometry) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        dot.cornerRadius = 5
        for label in [title, detail] {
            label.lineBreakMode = .byTruncatingTail
        }
        time.textAlignment = .right
        let layer = contentView.layer
        for sublayer in [dot, tile, disc, draft, pill, chevron, separator] {
            layer.addSublayer(sublayer)
        }
        for label in [title, time, detail] {
            contentView.addSubview(label)
        }
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// A layer that shows a bitmap and never animates a change.
    private static func layer() -> CALayer {
        let layer = CALayer()
        layer.actions = [
            "contents": NSNull(), "position": NSNull(), "bounds": NSNull(), "hidden": NSNull(),
            "backgroundColor": NSNull(), "frame": NSNull(),
        ]
        layer.contentsGravity = .resize
        return layer
    }

    /// Shows `content` in `style`, with the separator under it unless
    /// `last` in its section.
    func show(_ content: HomeRowContent, style: HomeRowStyle, last: Bool, now: Date) {
        let changed = self.content !== content || self.style !== style
        self.content = content
        self.style = style
        if separator.isHidden != last { separator.isHidden = last }
        guard changed else { return }
        let face = content.face
        let text = content.text(style)
        let traits = traitCollection
        let scale = traits.displayScale
        for layer in [dot, tile, disc, draft, pill, chevron, separator] + tags {
            layer.contentsScale = scale
        }
        dot.backgroundColor = tintColor.resolvedColor(with: traits).cgColor
        dot.isHidden = !face.unread
        tile.contents = style.art.tile(face.mark).cgImage
        disc.isHidden = face.badge == nil
        disc.contents = face.badge.map { style.art.disc($0).cgImage } ?? nil
        showDots(face.badge == .working)
        title.attributedText = text.title
        title.numberOfLines = style.titleLines
        detail.attributedText = text.detail
        detail.numberOfLines = style.detailLines
        draft.isHidden = !face.drafted
        if face.drafted { draft.contents = style.art.painted("pencil.circle.fill", font: style.title, color: tintColor)?.cgImage }
        time.font = HomeRowLayout.timeFont(face, style)
        if case .time(_, unread: true) = face.trailing { time.textColor = tintColor } else { time.textColor = .secondaryLabel }
        time.text = content.trailingText(now: now)
        time.isHidden = time.text == nil
        pill.contents = face.pill.map { HomeRowLayout.pill($0, style).cgImage } ?? nil
        pill.isHidden = face.pill == nil
        while tags.count < face.tags.count {
            let layer = Self.layer()
            layer.contentsScale = scale
            contentView.layer.addSublayer(layer)
            tags.append(layer)
        }
        for (index, layer) in tags.enumerated() {
            layer.isHidden = index >= face.tags.count
            if index < face.tags.count { layer.contents = HomeRowLayout.tag(face.tags[index], style).cgImage }
        }
        chevron.contents = style.chevronImage?.cgImage
        separator.backgroundColor = UIColor.separator.resolvedColor(with: traits).cgColor
        accessibilityLabel = face.accessibility
        setNeedsLayout()
    }

    /// Moves the working badge's dots using pure GPU `CALayer` opacity animations.
    private func showDots(_ shown: Bool) {
        if shown, dotLayers.isEmpty {
            let white = UIColor.white.cgColor
            for _ in 0..<3 {
                let d = Self.layer()
                d.backgroundColor = white
                d.cornerRadius = 1.25
                contentView.layer.addSublayer(d)
                dotLayers.append(d)
            }
        }
        guard shown != dotsShown else { return }
        dotsShown = shown
        let reduceMotion = UIAccessibility.isReduceMotionEnabled
        for (i, d) in dotLayers.enumerated() {
            d.isHidden = !shown
            if shown, !reduceMotion {
                if d.animation(forKey: "pulse") == nil {
                    let anim = CAKeyframeAnimation(keyPath: "opacity")
                    anim.values = [0.35, 1.0, 0.35, 0.35]
                    anim.keyTimes = [0, 0.25, 0.55, 1.0]
                    anim.duration = 1.1
                    anim.beginTime = CACurrentMediaTime() + Double(i) * 0.22
                    anim.repeatCount = .infinity
                    anim.isRemovedOnCompletion = false
                    d.add(anim, forKey: "pulse")
                }
            } else {
                d.removeAnimation(forKey: "pulse")
                d.opacity = 1
            }
        }
    }

    /// Moves a running turn's time on, without laying anything out again.
    func tick(_ now: Date) {
        guard let content, case .timer = content.face.trailing else { return }
        time.text = content.trailingText(now: now)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let content, let style else { return }
        let geometry = RowGeometry(cell: self)
        reportsGeometry?(geometry)
        let layout = content.layout(style, width: geometry.width, leading: geometry.leading, trailing: geometry.trailing)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        dot.frame = layout.dot
        tile.frame = layout.tile
        disc.frame = layout.disc
        if dotsShown, dotLayers.count == 3 {
            let side: CGFloat = 2.5
            let gap: CGFloat = 1.5
            let total = side * 3 + gap * 2
            let startX = layout.disc.midX - total / 2
            let y = layout.disc.midY - side / 2
            for (i, d) in dotLayers.enumerated() {
                d.frame = CGRect(x: startX + CGFloat(i) * (side + gap), y: y, width: side, height: side)
            }
        }
        title.frame = layout.title
        draft.frame = layout.draft
        time.frame = layout.time
        detail.frame = layout.detail
        pill.frame = layout.pill
        for (layer, frame) in zip(tags, layout.tags) { layer.frame = frame }
        chevron.frame = layout.chevron
        let hairline = 1 / max(traitCollection.displayScale, 1)
        separator.frame = CGRect(
            x: layout.separator, y: contentView.bounds.height - hairline,
            width: max(contentView.bounds.width - layout.separator, 0), height: hairline
        )
        CATransaction.commit()
    }
}

/// The width a row's content has and its margins, which its layout depends
/// on. The margins are a list row's, whatever the cell's own say.
struct RowGeometry: Equatable {
    var width: CGFloat
    var leading: CGFloat
    var trailing: CGFloat

    /// A SwiftUI list row's insets, which leave the unread dot room
    /// before the tile.
    static let inset: CGFloat = 20

    @MainActor
    init(cell: UITableViewCell) {
        width = cell.contentView.bounds.width
        leading = Self.inset
        trailing = Self.inset
    }

    init(width: CGFloat, leading: CGFloat, trailing: CGFloat) {
        self.width = width
        self.leading = leading
        self.trailing = trailing
    }
}
