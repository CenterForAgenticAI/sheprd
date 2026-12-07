import SheprdRemoteCore
import SwiftUI
import UIKit

/// A chat or terminal agent in Home's list, drawn as `ChatRowLabel` and
/// `AgentTerminalRowLabel` draw it, at the speed of a plain table row.
///
/// Showing a row sets finished text and pictures (`HomeRowContent`) and
/// places them at frames worked out once per row and width
/// (`HomeRowLayout`): no Auto Layout, no text measured, and no picture
/// drawn while scrolling. Only the text is in views; the status rail,
/// pills, unread dot, chevron, and separator are bare layers showing cached
/// bitmaps, which a cell going in and out of reuse does not have to tell
/// about traits, visibility, or touches.
final class HomeRowCell: UITableViewCell {
    static let reuseID = "HomeRow"

    private let rail = HomeRowCell.layer()
    private let dot = HomeRowCell.layer()
    private let draft = HomeRowCell.layer()
    private let pill = HomeRowCell.layer()
    private let chevron = HomeRowCell.layer()
    private let separator = HomeRowCell.layer()
    private var tags: [CALayer] = []
    private let title = UILabel()
    private let time = UILabel()
    private let detail = UILabel()
    private let place = UILabel()

    private(set) var content: HomeRowContent?
    private var style: HomeRowStyle?
    /// Says the width and margins it was laid out at, so the list can
    /// measure the rows it has not shown at the same.
    var reportsGeometry: ((RowGeometry) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        rail.cornerRadius = HomeRowStyle.railWidth / 2
        dot.cornerRadius = HomeRowStyle.dotSide / 2
        for label in [title, detail, place] {
            label.lineBreakMode = .byTruncatingTail
        }
        place.numberOfLines = 1
        time.textAlignment = .right
        let layer = contentView.layer
        for sublayer in [rail, dot, draft, pill, chevron, separator] {
            layer.addSublayer(sublayer)
        }
        for label in [title, time, detail, place] {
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
        for layer in [rail, dot, draft, pill, chevron, separator] + tags {
            layer.contentsScale = scale
        }
        rail.isHidden = face.rail == nil
        if let status = face.rail {
            if style.differentiateWithoutColor, let symbol = status.railSymbol {
                rail.backgroundColor = nil
                rail.cornerRadius = 0
                rail.contentsGravity = .resizeAspect
                rail.contents = style.art.painted(
                    symbol, font: style.caption, color: UIColor(status.color), weight: .semibold
                )?.cgImage
            } else {
                rail.contents = nil
                rail.cornerRadius = HomeRowStyle.railWidth / 2
                rail.contentsGravity = .resize
                rail.backgroundColor = UIColor(status.color).resolvedColor(with: traits).cgColor
            }
        } else {
            rail.contents = nil
            rail.backgroundColor = nil
        }
        dot.backgroundColor = tintColor.resolvedColor(with: traits).cgColor
        dot.isHidden = !face.unread
        title.attributedText = text.title
        title.numberOfLines = style.titleLines
        detail.attributedText = text.detail
        detail.numberOfLines = style.detailLines
        place.attributedText = text.place
        place.isHidden = face.place.isEmpty
        draft.isHidden = !face.drafted
        if face.drafted { draft.contents = style.art.painted("pencil.circle.fill", font: style.footnote, color: tintColor)?.cgImage }
        time.font = HomeRowLayout.timeFont(face, style)
        switch face.trailing {
        case .timer: time.textColor = UIColor(Home.AgentStatus.working.color)
        case .time(_, unread: true): time.textColor = tintColor
        case .time(_, unread: false), .none: time.textColor = .secondaryLabel
        }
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
        rail.frame = layout.rail
        dot.frame = layout.dot
        title.frame = layout.title
        draft.frame = layout.draft
        time.frame = layout.time
        detail.frame = layout.detail
        place.frame = layout.place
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

    /// A SwiftUI list row's insets, which leave the leading status rail room
    /// before the text.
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
