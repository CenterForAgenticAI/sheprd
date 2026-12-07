import SheprdGitHub
import SheprdRemoteCore
import SwiftUI
import UIKit

/// Precomputed display data for a pull request row.
struct PullRequestRowData: Equatable {
    let id: String
    let pull: GitHubSearchPull
    let showsAuthor: Bool
    let places: [WorkspacePlace]
    let repoLine: String
    let ageText: String
    let whereText: String
    let hasWorkspace: Bool
    let accessibilityLabel: String

    static func make(id: String, pull: GitHubSearchPull, showsAuthor: Bool, places: [WorkspacePlace], now: Date) -> PullRequestRowData {
        let repoLine = "\(pull.repository) #\(pull.number)"
        let ageText = PullRequestLink.age(pull.updatedAt, now: now)
        let whereText: String
        let hasWorkspace: Bool
        if let first = places.first {
            let others = Set(places.map(\.device)).subtracting([first.device]).count
            whereText = others == 0 ? "Workspace on \(first.computer)" : "Workspace on \(first.computer) and \(others) more"
            hasWorkspace = true
        } else {
            whereText = "No workspace on any computer"
            hasWorkspace = false
        }
        let look = PullRequestLook(pull.state, draft: pull.isDraft)
        var parts = [repoLine, pull.title]
        if showsAuthor, let author = pull.author {
            parts.append(author)
        } else if let review = pull.reviewDecision.look {
            parts.append(review.label)
        } else {
            parts.append(look.label)
        }
        parts.append("\(pull.checks.failing) failing, \(pull.checks.pending) pending, \(pull.checks.passed) passed checks")
        parts.append(whereText)
        return PullRequestRowData(
            id: id,
            pull: pull,
            showsAuthor: showsAuthor,
            places: places,
            repoLine: repoLine,
            ageText: ageText,
            whereText: whereText,
            hasWorkspace: hasWorkspace,
            accessibilityLabel: parts.joined(separator: ", ")
        )
    }

    static func == (lhs: PullRequestRowData, rhs: PullRequestRowData) -> Bool {
        lhs.id == rhs.id && lhs.pull == rhs.pull && lhs.showsAuthor == rhs.showsAuthor
            && lhs.places == rhs.places && lhs.ageText == rhs.ageText
    }
}

/// Precomputed display data for an issue row.
struct IssueRowData: Equatable {
    let id: String
    let issue: GitHubSearchIssue
    let places: [WorkspacePlace]
    let repoComputers: [String]
    let repoLine: String
    let ageText: String
    let whereText: String
    let whereKind: WhereKind
    let hasThirdLine: Bool
    let accessibilityLabel: String

    enum WhereKind: Equatable {
        case worktree
        case repo
        case none
    }

    static func make(
        id: String,
        issue: GitHubSearchIssue,
        places: [WorkspacePlace],
        repoComputers: [String],
        now: Date
    ) -> IssueRowData {
        let repoLine = "\(issue.repository) #\(issue.number)"
        let ageText = PullRequestLink.age(issue.updatedAt, now: now)
        let whereText: String
        let whereKind: WhereKind
        if let first = places.first {
            let others = Set(places.map(\.device)).subtracting([first.device]).count
            whereText = others == 0 ? "Worktree on \(first.computer)" : "Worktree on \(first.computer) and \(others) more"
            whereKind = .worktree
        } else if !repoComputers.isEmpty {
            let names = repoComputers.prefix(2).joined(separator: ", ")
            let suffix = repoComputers.count > 2 ? " +\(repoComputers.count - 2)" : ""
            whereText = "Repo on \(names)\(suffix)"
            whereKind = .repo
        } else {
            whereText = "No checkout on any computer"
            whereKind = .none
        }
        let hasThirdLine = !issue.labels.isEmpty || issue.commentCount > 0
        var parts = [repoLine, issue.title]
        if !issue.labels.isEmpty { parts.append(issue.labels.prefix(3).map(\.name).joined(separator: ", ")) }
        if issue.commentCount > 0 { parts.append("\(issue.commentCount) comments") }
        parts.append(whereText)
        return IssueRowData(
            id: id,
            issue: issue,
            places: places,
            repoComputers: repoComputers,
            repoLine: repoLine,
            ageText: ageText,
            whereText: whereText,
            whereKind: whereKind,
            hasThirdLine: hasThirdLine,
            accessibilityLabel: parts.joined(separator: ", ")
        )
    }

    static func == (lhs: IssueRowData, rhs: IssueRowData) -> Bool {
        lhs.id == rhs.id && lhs.issue == rhs.issue && lhs.places == rhs.places
            && lhs.repoComputers == rhs.repoComputers && lhs.ageText == rhs.ageText
    }
}

/// Pure UIKit Pull Request row with manual layout and cached bitmaps.
final class PullRequestRowCell: UITableViewCell {
    static let reuseID = "PullRequestRow"

    private let stateLayer = makeStaticLayer()
    private let metaIconLayer = makeStaticLayer()
    private let failIconLayer = makeStaticLayer()
    private let pendingIconLayer = makeStaticLayer()
    private let passIconLayer = makeStaticLayer()
    private let whereIconLayer = makeStaticLayer()
    private let chevronLayer = makeStaticLayer()
    private let separatorLayer = makeStaticLayer()

    private let repoLabel = UILabel()
    private let ageLabel = UILabel()
    private let titleLabel = UILabel()
    private let metaLabel = UILabel()
    private let failLabel = UILabel()
    private let pendingLabel = UILabel()
    private let passLabel = UILabel()
    private let whereLabel = UILabel()

    private(set) var data: PullRequestRowData?
    private var style: GitHubRowStyle?
    private var stateIconSize: CGSize = .zero
    private var metaIconSize: CGSize = .zero
    private var whereIconSize: CGSize = .zero

    static func height(for data: PullRequestRowData, width: CGFloat, style: GitHubRowStyle) -> CGFloat {
        let contentWidth = max(width - 20 - 16 - (style.chevronImage?.size.width ?? 8) - 10, 80)
        let titleH = style.titleHeight(data.pull.title, width: contentWidth)
        return 12 + style.line1Height + 5 + titleH + 5 + style.line3Height + 5 + style.line4Height + 12
    }

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        repoLabel.textColor = .secondaryLabel
        repoLabel.lineBreakMode = .byTruncatingMiddle
        ageLabel.textColor = .secondaryLabel
        ageLabel.textAlignment = .right
        titleLabel.textColor = .label
        titleLabel.numberOfLines = 2
        titleLabel.lineBreakMode = .byTruncatingTail
        metaLabel.lineBreakMode = .byTruncatingTail
        for label in [failLabel, pendingLabel, passLabel] {
            label.textColor = .secondaryLabel
        }
        whereLabel.lineBreakMode = .byTruncatingTail

        for layer in [stateLayer, metaIconLayer, failIconLayer, pendingIconLayer, passIconLayer, whereIconLayer, chevronLayer, separatorLayer] {
            contentView.layer.addSublayer(layer)
        }
        for label in [repoLabel, ageLabel, titleLabel, metaLabel, failLabel, pendingLabel, passLabel, whereLabel] {
            contentView.addSubview(label)
        }
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ data: PullRequestRowData, style: GitHubRowStyle, last: Bool) {
        let changed = self.data != data || self.style !== style
        self.data = data
        self.style = style
        if separatorLayer.isHidden != last { separatorLayer.isHidden = last }
        guard changed else { return }

        let scale = traitCollection.displayScale
        for layer in [stateLayer, metaIconLayer, failIconLayer, pendingIconLayer, passIconLayer, whereIconLayer, chevronLayer, separatorLayer] {
            layer.contentsScale = scale
        }

        let look = PullRequestLook(data.pull.state, draft: data.pull.isDraft)
        if let stateImg = style.symbol(look.symbol, color: look.color) {
            stateLayer.contents = stateImg.cgImage
            stateIconSize = stateImg.size
        }

        repoLabel.font = style.repoFont
        repoLabel.text = data.repoLine
        ageLabel.font = style.captionFont
        ageLabel.text = data.ageText

        titleLabel.font = style.titleFont
        titleLabel.text = data.pull.title

        if data.showsAuthor, let author = data.pull.author {
            let av = style.avatar(login: author, side: 16)
            metaIconLayer.contents = av.cgImage
            metaIconSize = av.size
            metaIconLayer.isHidden = false
            metaLabel.font = style.captionFont
            metaLabel.textColor = .secondaryLabel
            metaLabel.text = author
        } else if let review = data.pull.reviewDecision.look {
            if let sym = style.symbol(review.symbol, color: review.color, weight: .medium) {
                metaIconLayer.contents = sym.cgImage
                metaIconSize = sym.size
                metaIconLayer.isHidden = false
            } else {
                metaIconLayer.isHidden = true
            }
            metaLabel.font = style.captionMedium
            metaLabel.textColor = UIColor(review.color)
            metaLabel.text = review.label
        } else {
            metaIconLayer.isHidden = true
            metaIconSize = .zero
            metaLabel.font = style.captionFont
            metaLabel.textColor = .secondaryLabel
            metaLabel.text = look.label
        }

        let checks = data.pull.checks
        configureCheck(count: checks.failing, icon: style.failIcon, iconLayer: failIconLayer, label: failLabel, font: style.captionBoldMono)
        configureCheck(count: checks.pending, icon: style.pendingIcon, iconLayer: pendingIconLayer, label: pendingLabel, font: style.captionBoldMono)
        configureCheck(count: checks.passed, icon: style.passIcon, iconLayer: passIconLayer, label: passLabel, font: style.captionBoldMono)

        let wIcon = data.hasWorkspace ? style.laptopIcon : style.icloudIcon
        whereIconLayer.contents = wIcon?.cgImage
        whereIconSize = wIcon?.size ?? .zero
        whereLabel.font = style.caption2Font
        whereLabel.textColor = data.hasWorkspace ? .secondaryLabel : .tertiaryLabel
        whereLabel.text = data.whereText

        chevronLayer.contents = style.chevronImage?.cgImage
        separatorLayer.backgroundColor = UIColor.separator.resolvedColor(with: traitCollection).cgColor
        accessibilityLabel = data.accessibilityLabel
        setNeedsLayout()
    }

    private func configureCheck(count: Int, icon: UIImage?, iconLayer: CALayer, label: UILabel, font: UIFont) {
        let show = count > 0
        iconLayer.isHidden = !show
        label.isHidden = !show
        if show {
            iconLayer.contents = icon?.cgImage
            label.font = font
            label.text = "\(count)"
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let data, let style else { return }
        let bounds = contentView.bounds
        let x0: CGFloat = 20
        var rightEdge = bounds.width - 16

        CATransaction.begin()
        CATransaction.setDisableActions(true)

        if let chev = style.chevronImage {
            rightEdge -= chev.size.width
            chevronLayer.frame = CGRect(x: rightEdge, y: floor(bounds.midY - chev.size.height / 2), width: chev.size.width, height: chev.size.height)
            rightEdge -= 10
        }
        let contentW = max(rightEdge - x0, 40)

        // Line 1: state icon + repo + age
        var y: CGFloat = 12
        let l1H = style.line1Height
        let l1Mid = y + l1H / 2
        stateLayer.frame = CGRect(x: x0, y: floor(l1Mid - stateIconSize.height / 2), width: stateIconSize.width, height: stateIconSize.height)
        let ageW = ceil(ageLabel.sizeThatFits(CGSize(width: 80, height: l1H)).width)
        ageLabel.frame = CGRect(x: rightEdge - ageW, y: y, width: ageW, height: l1H)
        let repoX = x0 + stateIconSize.width + 6
        repoLabel.frame = CGRect(x: repoX, y: y, width: max(rightEdge - ageW - 4 - repoX, 0), height: l1H)

        // Line 2: title (up to 2 lines)
        y += l1H + 5
        let titleH = style.titleHeight(data.pull.title, width: contentW)
        titleLabel.frame = CGRect(x: x0, y: y, width: contentW, height: titleH)

        // Line 3: author/review + checks on right
        y += titleH + 5
        let l3H = style.line3Height
        let l3Mid = y + l3H / 2
        var checksLeft = rightEdge
        checksLeft = layoutCheckRight(x: checksLeft, y: y, midY: l3Mid, height: l3H, icon: style.passIcon, iconLayer: passIconLayer, label: passLabel)
        checksLeft = layoutCheckRight(x: checksLeft, y: y, midY: l3Mid, height: l3H, icon: style.pendingIcon, iconLayer: pendingIconLayer, label: pendingLabel)
        checksLeft = layoutCheckRight(x: checksLeft, y: y, midY: l3Mid, height: l3H, icon: style.failIcon, iconLayer: failIconLayer, label: failLabel)

        var metaX = x0
        if !metaIconLayer.isHidden {
            metaIconLayer.frame = CGRect(x: metaX, y: floor(l3Mid - metaIconSize.height / 2), width: metaIconSize.width, height: metaIconSize.height)
            metaX += metaIconSize.width + (data.showsAuthor ? 6 : 4)
        }
        metaLabel.frame = CGRect(x: metaX, y: y, width: max(checksLeft - 4 - metaX, 0), height: l3H)

        // Line 4: workspace location
        y += l3H + 5
        let l4H = style.line4Height
        let l4Mid = y + l4H / 2
        whereIconLayer.frame = CGRect(x: x0, y: floor(l4Mid - whereIconSize.height / 2), width: whereIconSize.width, height: whereIconSize.height)
        let wx = x0 + whereIconSize.width + 4
        whereLabel.frame = CGRect(x: wx, y: y, width: max(rightEdge - wx, 0), height: l4H)

        let hairline = 1 / max(traitCollection.displayScale, 1)
        separatorLayer.frame = CGRect(x: x0, y: bounds.height - hairline, width: max(bounds.width - x0, 0), height: hairline)

        CATransaction.commit()
    }

    private func layoutCheckRight(
        x: CGFloat, y: CGFloat, midY: CGFloat, height: CGFloat,
        icon: UIImage?, iconLayer: CALayer, label: UILabel
    ) -> CGFloat {
        guard !label.isHidden else { return x }
        let lw = ceil(label.sizeThatFits(CGSize(width: 44, height: height)).width)
        let lx = x - lw
        label.frame = CGRect(x: lx, y: y, width: lw, height: height)
        let isz = icon?.size ?? CGSize(width: 12, height: 12)
        let ix = lx - 3 - isz.width
        iconLayer.frame = CGRect(x: ix, y: floor(midY - isz.height / 2), width: isz.width, height: isz.height)
        return ix - 8
    }
}

/// Pure UIKit Issue row with manual layout and cached label-pill bitmaps.
final class IssueRowCell: UITableViewCell {
    static let reuseID = "IssueRow"

    private let stateLayer = makeStaticLayer()
    private var pillLayers: [CALayer] = []
    private let commentIconLayer = makeStaticLayer()
    private let whereIconLayer = makeStaticLayer()
    private let chevronLayer = makeStaticLayer()
    private let separatorLayer = makeStaticLayer()

    private let repoLabel = UILabel()
    private let ageLabel = UILabel()
    private let titleLabel = UILabel()
    private let commentLabel = UILabel()
    private let whereLabel = UILabel()

    private(set) var data: IssueRowData?
    private var style: GitHubRowStyle?
    private var stateIconSize: CGSize = .zero
    private var whereIconSize: CGSize = .zero
    private var pillSizes: [CGSize] = []

    static func height(for data: IssueRowData, width: CGFloat, style: GitHubRowStyle) -> CGFloat {
        let contentWidth = max(width - 20 - 16 - (style.chevronImage?.size.width ?? 8) - 10, 80)
        let titleH = style.titleHeight(data.issue.title, width: contentWidth)
        var h: CGFloat = 12 + style.line1Height + 5 + titleH + 5 + style.line4Height + 12
        if data.hasThirdLine {
            h += 5 + max(style.labelPillHeight, style.line1Height)
        }
        return h
    }

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        repoLabel.textColor = .secondaryLabel
        repoLabel.lineBreakMode = .byTruncatingMiddle
        ageLabel.textColor = .secondaryLabel
        ageLabel.textAlignment = .right
        titleLabel.textColor = .label
        titleLabel.numberOfLines = 2
        titleLabel.lineBreakMode = .byTruncatingTail
        commentLabel.textColor = .secondaryLabel
        whereLabel.lineBreakMode = .byTruncatingTail

        for layer in [stateLayer, commentIconLayer, whereIconLayer, chevronLayer, separatorLayer] {
            contentView.layer.addSublayer(layer)
        }
        for label in [repoLabel, ageLabel, titleLabel, commentLabel, whereLabel] {
            contentView.addSubview(label)
        }
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ data: IssueRowData, style: GitHubRowStyle, last: Bool) {
        let changed = self.data != data || self.style !== style
        self.data = data
        self.style = style
        if separatorLayer.isHidden != last { separatorLayer.isHidden = last }
        guard changed else { return }

        let scale = traitCollection.displayScale
        for layer in [stateLayer, commentIconLayer, whereIconLayer, chevronLayer, separatorLayer] + pillLayers {
            layer.contentsScale = scale
        }

        let look = IssueLook(data.issue.state, reason: data.issue.stateReason)
        if let stateImg = style.symbol(look.symbol, color: look.color) {
            stateLayer.contents = stateImg.cgImage
            stateIconSize = stateImg.size
        }

        repoLabel.font = style.repoFont
        repoLabel.text = data.repoLine
        ageLabel.font = style.captionFont
        ageLabel.text = data.ageText

        titleLabel.font = style.titleFont
        titleLabel.text = data.issue.title

        let labels = Array(data.issue.labels.prefix(3))
        while pillLayers.count < labels.count {
            let layer = makeStaticLayer()
            layer.contentsScale = scale
            contentView.layer.addSublayer(layer)
            pillLayers.append(layer)
        }
        pillSizes = []
        for (index, layer) in pillLayers.enumerated() {
            if index < labels.count {
                let img = style.issueLabelPill(labels[index])
                layer.contents = img.cgImage
                layer.isHidden = false
                pillSizes.append(img.size)
            } else {
                layer.isHidden = true
            }
        }

        let hasComments = data.issue.commentCount > 0
        commentIconLayer.isHidden = !hasComments
        commentLabel.isHidden = !hasComments
        if hasComments {
            commentIconLayer.contents = style.commentIcon?.cgImage
            commentLabel.font = style.captionMono
            commentLabel.text = "\(data.issue.commentCount)"
        }

        let wIcon: UIImage?
        switch data.whereKind {
        case .worktree:
            wIcon = style.laptopIcon
            whereLabel.textColor = .secondaryLabel
        case .repo:
            wIcon = style.branchIcon
            whereLabel.textColor = tintColor
        case .none:
            wIcon = style.icloudIcon
            whereLabel.textColor = .tertiaryLabel
        }
        whereIconLayer.contents = wIcon?.cgImage
        whereIconSize = wIcon?.size ?? .zero
        whereLabel.font = style.caption2Font
        whereLabel.text = data.whereText

        chevronLayer.contents = style.chevronImage?.cgImage
        separatorLayer.backgroundColor = UIColor.separator.resolvedColor(with: traitCollection).cgColor
        accessibilityLabel = data.accessibilityLabel
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let data, let style else { return }
        let bounds = contentView.bounds
        let x0: CGFloat = 20
        var rightEdge = bounds.width - 16

        CATransaction.begin()
        CATransaction.setDisableActions(true)

        if let chev = style.chevronImage {
            rightEdge -= chev.size.width
            chevronLayer.frame = CGRect(x: rightEdge, y: floor(bounds.midY - chev.size.height / 2), width: chev.size.width, height: chev.size.height)
            rightEdge -= 10
        }
        let contentW = max(rightEdge - x0, 40)

        var y: CGFloat = 12
        let l1H = style.line1Height
        let l1Mid = y + l1H / 2
        stateLayer.frame = CGRect(x: x0, y: floor(l1Mid - stateIconSize.height / 2), width: stateIconSize.width, height: stateIconSize.height)
        let ageW = ceil(ageLabel.sizeThatFits(CGSize(width: 80, height: l1H)).width)
        ageLabel.frame = CGRect(x: rightEdge - ageW, y: y, width: ageW, height: l1H)
        let repoX = x0 + stateIconSize.width + 6
        repoLabel.frame = CGRect(x: repoX, y: y, width: max(rightEdge - ageW - 4 - repoX, 0), height: l1H)

        y += l1H + 5
        let titleH = style.titleHeight(data.issue.title, width: contentW)
        titleLabel.frame = CGRect(x: x0, y: y, width: contentW, height: titleH)

        if data.hasThirdLine {
            y += titleH + 5
            let l3H = max(style.labelPillHeight, style.line1Height)
            let l3Mid = y + l3H / 2
            var pillsMaxX = rightEdge
            if !commentLabel.isHidden {
                let cw = ceil(commentLabel.sizeThatFits(CGSize(width: 48, height: l3H)).width)
                let cx = rightEdge - cw
                commentLabel.frame = CGRect(x: cx, y: y, width: cw, height: l3H)
                let cs = style.commentIcon?.size ?? CGSize(width: 12, height: 12)
                let ix = cx - 4 - cs.width
                commentIconLayer.frame = CGRect(x: ix, y: floor(l3Mid - cs.height / 2), width: cs.width, height: cs.height)
                pillsMaxX = ix - 6
            }
            var px = x0
            for (index, sz) in pillSizes.enumerated() where index < pillLayers.count {
                if px + sz.width > pillsMaxX, index > 0 {
                    pillLayers[index].isHidden = true
                    continue
                }
                pillLayers[index].isHidden = false
                let w = min(sz.width, max(pillsMaxX - px, 0))
                pillLayers[index].frame = CGRect(x: px, y: floor(l3Mid - sz.height / 2), width: w, height: sz.height)
                px += w + 6
            }
            y += l3H + 5
        } else {
            y += titleH + 5
        }

        let l4H = style.line4Height
        let l4Mid = y + l4H / 2
        whereIconLayer.frame = CGRect(x: x0, y: floor(l4Mid - whereIconSize.height / 2), width: whereIconSize.width, height: whereIconSize.height)
        let wx = x0 + whereIconSize.width + 4
        whereLabel.frame = CGRect(x: wx, y: y, width: max(rightEdge - wx, 0), height: l4H)

        let hairline = 1 / max(traitCollection.displayScale, 1)
        separatorLayer.frame = CGRect(x: x0, y: bounds.height - hairline, width: max(bounds.width - x0, 0), height: hairline)

        CATransaction.commit()
    }
}
