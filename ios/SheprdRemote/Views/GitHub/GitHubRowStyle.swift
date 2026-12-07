import SheprdGitHub
import SheprdRemoteCore
import SwiftUI
import UIKit

/// Shared fonts, metrics, and cached bitmaps for the Pull Requests and Issues
/// UIKit tables (`PullRequestsTableController` and `IssuesTableController`).
@MainActor
final class GitHubRowStyle {
    let traits: UITraitCollection
    let art: HomeRowArt
    let titleFont: UIFont
    let repoFont: UIFont
    let captionFont: UIFont
    let captionMedium: UIFont
    let captionBoldMono: UIFont
    let captionMono: UIFont
    let caption2Font: UIFont
    let labelPillFont: UIFont

    let chevronImage: UIImage?
    let laptopIcon: UIImage?
    let icloudIcon: UIImage?
    let branchIcon: UIImage?
    let commentIcon: UIImage?
    let failIcon: UIImage?
    let pendingIcon: UIImage?
    let passIcon: UIImage?

    let line1Height: CGFloat
    let line3Height: CGFloat
    let line4Height: CGFloat
    let labelPillHeight: CGFloat

    private var avatars: [String: UIImage] = [:]
    private var labelPills: [String: UIImage] = [:]
    private var lookIcons: [String: UIImage] = [:]
    private var titleHeights: [String: CGFloat] = [:]
    private var titleHeightsWidth: CGFloat = 0

    init(traits: UITraitCollection) {
        self.traits = traits
        art = HomeRowArt(traits: traits)
        titleFont = .preferredFont(forTextStyle: .body, compatibleWith: traits)
        let cap = UIFont.preferredFont(forTextStyle: .caption1, compatibleWith: traits)
        captionFont = cap
        captionMedium = Self.weighted(cap, .medium)
        captionBoldMono = .monospacedDigitSystemFont(ofSize: cap.pointSize, weight: .semibold)
        captionMono = .monospacedDigitSystemFont(ofSize: cap.pointSize, weight: .regular)
        repoFont = .monospacedSystemFont(ofSize: cap.pointSize, weight: .regular)
        let cap2 = UIFont.preferredFont(forTextStyle: .caption2, compatibleWith: traits)
        caption2Font = cap2
        labelPillFont = Self.weighted(cap2, .semibold)

        let footnote = UIFont.preferredFont(forTextStyle: .footnote, compatibleWith: traits)
        chevronImage = art.painted("chevron.right", font: footnote, color: .tertiaryLabel, weight: .semibold)
        laptopIcon = art.painted("laptopcomputer", font: cap2, color: .secondaryLabel)
        icloudIcon = art.painted("icloud", font: cap2, color: .tertiaryLabel)
        branchIcon = art.painted("arrow.triangle.branch", font: cap2, color: .tintColor)
        commentIcon = art.painted("bubble.left", font: cap, color: .secondaryLabel)
        failIcon = art.painted("xmark.circle.fill", font: cap, color: .systemRed, weight: .semibold)
        pendingIcon = art.painted("clock.fill", font: cap, color: .systemYellow, weight: .semibold)
        passIcon = art.painted("checkmark.circle.fill", font: cap, color: .systemGreen, weight: .semibold)

        line1Height = ceil(max(cap.lineHeight, repoFont.lineHeight))
        line3Height = ceil(max(cap.lineHeight, 16))
        line4Height = ceil(cap2.lineHeight)
        labelPillHeight = ceil(cap2.lineHeight) + 4
    }

    func symbol(_ name: String, color: Color, weight: UIImage.SymbolWeight = .semibold) -> UIImage? {
        let key = "\(name)/\(color.description)/\(weight.rawValue)"
        if let image = lookIcons[key] { return image }
        let image = art.painted(name, font: captionFont, color: UIColor(color), weight: weight)
        if let image { lookIcons[key] = image }
        return image
    }

    /// Circular 16pt author initial avatar matching `PullRequestAvatar`.
    func avatar(login: String, side: CGFloat = 16) -> UIImage {
        if let image = avatars[login] { return image }
        let palette: [UIColor] = [
            .systemIndigo, .systemTeal, .systemPink, .systemOrange, .systemBlue,
            .systemPurple, .systemMint, .systemRed, .systemCyan, .systemBrown,
        ]
        let sum = login.lowercased().unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0xFFFF }
        let tint = palette[sum % palette.count].resolvedColor(with: traits)
        let initial = login.first.map { String($0).uppercased() } ?? "?"
        let font = UIFont.systemFont(ofSize: side * 0.48, weight: .bold)
        let roundedFont: UIFont = font.fontDescriptor.withDesign(.rounded).map { UIFont(descriptor: $0, size: side * 0.48) } ?? font
        let format = UIGraphicsImageRendererFormat(for: traits)
        format.opaque = false
        let image = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { _ in
            tint.setFill()
            UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: side, height: side)).fill()
            let attrs: [NSAttributedString.Key: Any] = [.font: roundedFont, .foregroundColor: UIColor.white]
            let size = (initial as NSString).size(withAttributes: attrs)
            (initial as NSString).draw(at: CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2), withAttributes: attrs)
        }
        avatars[login] = image
        return image
    }

    /// Cached capsule pill matching `IssueLabelPill`.
    func issueLabelPill(_ label: GitHubIssueLabel) -> UIImage {
        let key = "\(label.name)/\(label.color ?? "")"
        if let image = labelPills[key] { return image }
        let color = IssueLabelPill.color(from: label.color).map { UIColor($0) } ?? .secondaryLabel
        let ink = color.resolvedColor(with: traits)
        let attrs: [NSAttributedString.Key: Any] = [.font: labelPillFont, .foregroundColor: ink]
        let measured = (label.name as NSString).size(withAttributes: attrs)
        let width = min(ceil(measured.width) + 14, 140)
        let size = CGSize(width: width, height: labelPillHeight)
        let format = UIGraphicsImageRendererFormat(for: traits)
        format.opaque = false
        let image = UIGraphicsImageRenderer(size: size, format: format).image { _ in
            ink.withAlphaComponent(0.16).setFill()
            UIBezierPath(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: size.height / 2).fill()
            let drawRect = CGRect(x: 7, y: 2, width: width - 14, height: size.height - 4)
            (label.name as NSString).draw(with: drawRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: attrs, context: nil)
        }
        labelPills[key] = image
        return image
    }

    /// Exact title height at `width`, up to 2 lines (cached per style & width).
    func titleHeight(_ title: String, width: CGFloat) -> CGFloat {
        let rounded = width.rounded()
        if titleHeightsWidth != rounded {
            titleHeightsWidth = rounded
            titleHeights.removeAll(keepingCapacity: true)
        }
        if let cached = titleHeights[title] { return cached }
        let attr = NSAttributedString(string: title, attributes: [.font: titleFont])
        let h = max(ceil(titleFont.lineHeight), TextMeasure.height(attr, width: width, lines: 2))
        if titleHeights.count > 600 { titleHeights.removeAll(keepingCapacity: true) }
        titleHeights[title] = h
        return h
    }

    private static func weighted(_ font: UIFont, _ weight: UIFont.Weight) -> UIFont {
        let descriptor = font.fontDescriptor.addingAttributes([.traits: [UIFontDescriptor.TraitKey.weight: weight]])
        return UIFont(descriptor: descriptor, size: font.pointSize)
    }
}

/// Section header with title and optional trailing "shown of total" count.
final class GitHubSectionHeaderView: UITableViewHeaderFooterView {
    static let reuseID = "GitHubSectionHeader"

    private let titleLabel = UILabel()
    private let countLabel = UILabel()

    override init(reuseIdentifier: String?) {
        super.init(reuseIdentifier: reuseIdentifier)
        titleLabel.textColor = .secondaryLabel
        countLabel.textColor = .secondaryLabel
        countLabel.textAlignment = .right
        contentView.addSubview(titleLabel)
        contentView.addSubview(countLabel)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(title: String, shown: Int, total: Int) {
        let font = UIFont.preferredFont(forTextStyle: .footnote, compatibleWith: traitCollection)
        titleLabel.font = font
        titleLabel.text = title.uppercased()
        countLabel.font = .monospacedDigitSystemFont(ofSize: font.pointSize, weight: .regular)
        if total > shown {
            countLabel.text = "\(shown) of \(total)"
            countLabel.isHidden = false
        } else {
            countLabel.isHidden = true
        }
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let bounds = contentView.bounds
        let x0: CGFloat = 16
        let right = bounds.width - 16
        var countW: CGFloat = 0
        if !countLabel.isHidden {
            countW = ceil(countLabel.sizeThatFits(CGSize(width: 140, height: bounds.height)).width)
            countLabel.frame = CGRect(x: right - countW, y: 0, width: countW, height: bounds.height)
        }
        let titleW = max(right - x0 - (countW > 0 ? countW + 8 : 0), 0)
        titleLabel.frame = CGRect(x: x0, y: 0, width: titleW, height: bounds.height)
    }
}

/// Warning banner row shown when a GitHub refresh failed with stale data kept.
final class GitHubWarningCell: UITableViewCell {
    static let reuseID = "GitHubWarning"

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        var config = defaultContentConfiguration()
        config.text = "GitHub could not be read. These may be out of date."
        config.image = UIImage(systemName: "exclamationmark.triangle")
        config.textProperties.font = .preferredFont(forTextStyle: .footnote)
        config.textProperties.color = .secondaryLabel
        config.imageProperties.tintColor = .secondaryLabel
        contentConfiguration = config
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }
}
