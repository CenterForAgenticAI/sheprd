import SheprdRemoteCore
import SwiftUI
import UIKit

/// Makes a non-animating CALayer for cached bitmaps.
func makeStaticLayer() -> CALayer {
    let layer = CALayer()
    layer.actions = [
        "contents": NSNull(), "position": NSNull(), "bounds": NSNull(),
        "hidden": NSNull(), "backgroundColor": NSNull(), "frame": NSNull(),
    ]
    layer.contentsGravity = .resize
    return layer
}

/// One workspace row in the Workspaces table: status mark, branch/name,
/// optional agent/terminal counts, uncommitted badge, PR pill, chevron.
/// Zero Auto Layout; only 2 UILabels + bare CALayers.
final class WorkspaceRowCell: UITableViewCell {
    static let reuseID = "WorkspaceRow"

    private let markLayer = makeStaticLayer()
    private let uncommittedLayer = makeStaticLayer()
    private let pillLayer = makeStaticLayer()
    private let chevronLayer = makeStaticLayer()
    private let separatorLayer = makeStaticLayer()
    private let titleLabel = UILabel()
    private let countsLabel = UILabel()

    private(set) var data: WorkspaceRowData?
    private var style: WorkspacesStyle?
    private var pillSize: CGSize = .zero

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        titleLabel.textColor = .label
        countsLabel.textColor = .secondaryLabel
        countsLabel.lineBreakMode = .byTruncatingTail
        for layer in [markLayer, uncommittedLayer, pillLayer, chevronLayer, separatorLayer] {
            contentView.layer.addSublayer(layer)
        }
        contentView.addSubview(titleLabel)
        contentView.addSubview(countsLabel)
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ data: WorkspaceRowData, style: WorkspacesStyle, last: Bool) {
        let changed = self.data != data || self.style !== style
        self.data = data
        self.style = style
        if separatorLayer.isHidden != last { separatorLayer.isHidden = last }
        guard changed else { return }

        let scale = traitCollection.displayScale
        for layer in [markLayer, uncommittedLayer, pillLayer, chevronLayer, separatorLayer] {
            layer.contentsScale = scale
        }

        let markImg = style.markImage(data.mark)
        markLayer.contents = markImg.cgImage
        if data.mark == .working, !UIAccessibility.isReduceMotionEnabled {
            if markLayer.animation(forKey: "orbit") == nil {
                let spin = CABasicAnimation(keyPath: "transform.rotation.z")
                spin.fromValue = 0
                spin.toValue = Double.pi * 2
                spin.duration = 1.2
                spin.repeatCount = .infinity
                spin.isRemovedOnCompletion = false
                markLayer.add(spin, forKey: "orbit")
            }
        } else {
            markLayer.removeAnimation(forKey: "orbit")
        }

        titleLabel.text = data.title
        titleLabel.font = data.monospacedTitle ? style.titleMono : style.title
        titleLabel.lineBreakMode = data.monospacedTitle ? .byTruncatingMiddle : .byTruncatingTail

        countsLabel.text = data.counts
        countsLabel.font = style.counts
        countsLabel.isHidden = data.counts == nil

        uncommittedLayer.isHidden = !data.uncommitted
        if data.uncommitted {
            uncommittedLayer.contents = style.uncommittedImage.cgImage
        }

        if let pr = data.pullRequest {
            let img = style.pullRequestPill(pr)
            pillLayer.contents = img.cgImage
            pillSize = img.size
            pillLayer.isHidden = false
        } else if data.unopenedCommits != nil {
            let img = style.unopenedPill()
            pillLayer.contents = img.cgImage
            pillSize = img.size
            pillLayer.isHidden = false
        } else {
            pillLayer.contents = nil
            pillSize = .zero
            pillLayer.isHidden = true
        }

        chevronLayer.contents = style.chevronImage?.cgImage
        separatorLayer.backgroundColor = UIColor.separator.resolvedColor(with: traitCollection).cgColor
        accessibilityLabel = data.accessibilityLabel
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let data, let style else { return }
        let bounds = contentView.bounds
        let leading: CGFloat = 20
        let trailing: CGFloat = 16
        let midY = bounds.midY

        CATransaction.begin()
        CATransaction.setDisableActions(true)

        let markSide: CGFloat = 10
        markLayer.bounds = CGRect(x: 0, y: 0, width: markSide, height: markSide)
        markLayer.position = CGPoint(x: leading + markSide / 2, y: midY)

        var rightX = bounds.width - trailing
        if let chevron = style.chevronImage {
            let cs = chevron.size
            rightX -= cs.width
            chevronLayer.frame = CGRect(x: rightX, y: floor(midY - cs.height / 2), width: cs.width, height: cs.height)
            rightX -= 10
        }

        if !pillLayer.isHidden {
            rightX -= pillSize.width
            pillLayer.frame = CGRect(x: rightX, y: floor(midY - pillSize.height / 2), width: pillSize.width, height: pillSize.height)
            rightX -= 6
        }

        if data.uncommitted {
            let uSide: CGFloat = 20
            rightX -= uSide
            uncommittedLayer.frame = CGRect(x: rightX, y: floor(midY - uSide / 2), width: uSide, height: uSide)
            rightX -= 6
        }

        let textX = leading + markSide + 10
        let textW = max(rightX - textX, 0)
        let titleH = ceil(style.title.lineHeight)
        if data.counts != nil {
            let countsH = ceil(style.counts.lineHeight)
            let totalH = titleH + 1 + countsH
            let topY = floor(midY - totalH / 2)
            titleLabel.frame = CGRect(x: textX, y: topY, width: textW, height: titleH)
            countsLabel.frame = CGRect(x: textX, y: topY + titleH + 1, width: textW, height: countsH)
        } else {
            titleLabel.frame = CGRect(x: textX, y: floor(midY - titleH / 2), width: textW, height: titleH)
        }

        let hairline = 1 / max(traitCollection.displayScale, 1)
        separatorLayer.frame = CGRect(
            x: textX, y: bounds.height - hairline,
            width: max(bounds.width - textX, 0), height: hairline
        )

        CATransaction.commit()
    }
}

/// A host pairing row under a computer section.
final class WorkspacesHostCell: UITableViewCell {
    static let reuseID = "WorkspacesHost"

    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let detailLabel = UILabel()
    private let actionButton = UIButton(type: .system)
    private var onAction: (() -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        iconView.image = UIImage(systemName: "server.rack")
        iconView.tintColor = .secondaryLabel
        iconView.contentMode = .scaleAspectFit
        titleLabel.lineBreakMode = .byTruncatingTail
        detailLabel.numberOfLines = 2
        detailLabel.lineBreakMode = .byTruncatingTail
        var config = UIButton.Configuration.tinted()
        config.buttonSize = .small
        actionButton.configuration = config
        actionButton.addTarget(self, action: #selector(tappedAction), for: .touchUpInside)
        for view in [iconView, titleLabel, detailLabel, actionButton] {
            contentView.addSubview(view)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ data: HostRowData, style: WorkspacesStyle, onPair: @escaping () -> Void) {
        onAction = onPair
        titleLabel.font = style.title
        titleLabel.text = data.host.name
        detailLabel.font = style.counts
        detailLabel.text = data.detail
        detailLabel.textColor = data.failed ? .systemRed : .secondaryLabel
        if let actionTitle = data.actionTitle {
            var config = actionButton.configuration ?? .tinted()
            config.title = actionTitle
            config.buttonSize = .small
            actionButton.configuration = config
            actionButton.isEnabled = !data.posting
            actionButton.isHidden = false
        } else {
            actionButton.isHidden = true
        }
        setNeedsLayout()
    }

    @objc private func tappedAction() {
        onAction?()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let bounds = contentView.bounds
        let pad: CGFloat = 20
        iconView.frame = CGRect(x: pad, y: floor(bounds.midY - 10), width: 22, height: 20)
        var rightX = bounds.width - 16
        if !actionButton.isHidden {
            let size = actionButton.sizeThatFits(CGSize(width: 120, height: 32))
            rightX -= size.width
            actionButton.frame = CGRect(x: rightX, y: floor(bounds.midY - size.height / 2), width: size.width, height: size.height)
            rightX -= 10
        }
        let textX = pad + 32
        let textW = max(rightX - textX, 0)
        let titleH = titleLabel.sizeThatFits(CGSize(width: textW, height: 30)).height
        let detailH = detailLabel.sizeThatFits(CGSize(width: textW, height: 40)).height
        let total = titleH + 2 + detailH
        let top = floor(bounds.midY - total / 2)
        titleLabel.frame = CGRect(x: textX, y: top, width: textW, height: titleH)
        detailLabel.frame = CGRect(x: textX, y: top + titleH + 2, width: textW, height: detailH)
    }
}

/// Computer section header: collapse chevron, icon, name, status/waiting pill,
/// CPU/MEM load gauges, tags, and ellipsis menu + long-press context menu.
final class WorkspacesMachineHeaderView: UITableViewHeaderFooterView, UIContextMenuInteractionDelegate {
    static let reuseID = "WorkspacesMachineHeader"

    private let chevronLayer = makeStaticLayer()
    private let iconLayer = makeStaticLayer()
    private let nameLabel = UILabel()
    private let statusIconLayer = makeStaticLayer()
    private let waitingButton = UIButton(type: .custom)
    private var onAttention: (() -> Void)?
    private let banLabel = UILabel()
    private var spinner: UIActivityIndicatorView?
    private let menuButton = UIButton(type: .system)

    // Load gauges (CPU & MEM) drawn with labels + bare capsule layers.
    private let cpuTitle = UILabel()
    private let cpuTrack = makeStaticLayer()
    private let cpuFill = makeStaticLayer()
    private let cpuValue = UILabel()
    private let memTitle = UILabel()
    private let memTrack = makeStaticLayer()
    private let memFill = makeStaticLayer()
    private let memValue = UILabel()
    private let heldLabel = UILabel()
    private var tagLayers: [CALayer] = []

    private var data: MachineHeaderData?
    private var style: WorkspacesStyle?
    private var onToggle: (() -> Void)?
    private var makeMenu: (() -> UIMenu)?

    override init(reuseIdentifier: String?) {
        super.init(reuseIdentifier: reuseIdentifier)
        nameLabel.textColor = .label
        nameLabel.lineBreakMode = .byTruncatingTail
        banLabel.text = "Relay ban"
        banLabel.textColor = .systemRed
        cpuTitle.text = "CPU"
        memTitle.text = "MEM"
        for label in [cpuTitle, cpuValue, memTitle, memValue, heldLabel] {
            label.textColor = .secondaryLabel
            label.lineBreakMode = .byTruncatingTail
        }
        for track in [cpuTrack, cpuFill, memTrack, memFill] {
            track.cornerRadius = 2.5
        }
        for layer in [chevronLayer, iconLayer, statusIconLayer, cpuTrack, cpuFill, memTrack, memFill] {
            contentView.layer.addSublayer(layer)
        }
        for view in [nameLabel, banLabel, cpuTitle, cpuValue, memTitle, memValue, heldLabel] {
            contentView.addSubview(view)
        }

        let ellipsis = UIImage(systemName: "ellipsis.circle", withConfiguration: UIImage.SymbolConfiguration(textStyle: .title3))
        menuButton.setImage(ellipsis, for: .normal)
        menuButton.tintColor = .label
        menuButton.showsMenuAsPrimaryAction = true
        contentView.addSubview(menuButton)
        waitingButton.addTarget(self, action: #selector(showWaiting), for: .touchUpInside)
        contentView.addSubview(waitingButton)

        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
        tap.cancelsTouchesInView = false
        contentView.addGestureRecognizer(tap)
        contentView.addInteraction(UIContextMenuInteraction(delegate: self))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(
        _ data: MachineHeaderData,
        style: WorkspacesStyle,
        toggle: @escaping () -> Void,
        showAttention: @escaping () -> Void,
        menu: @escaping () -> UIMenu
    ) {
        onAttention = showAttention
        onToggle = toggle
        makeMenu = menu
        menuButton.menu = menu()
        menuButton.accessibilityLabel = "\(data.displayName) actions"
        let changed = self.data != data || self.style !== style
        self.data = data
        self.style = style
        guard changed else { return }

        let scale = traitCollection.displayScale
        for layer in [chevronLayer, iconLayer, statusIconLayer] + tagLayers {
            layer.contentsScale = scale
        }

        chevronLayer.contents = (data.collapsed ? style.chevronRightSmall : style.chevronDownSmall)?.cgImage
        iconLayer.contents = (data.isRemoteHost ? style.serverIcon : style.laptopIcon)?.cgImage
        nameLabel.font = style.machineTitle
        nameLabel.text = data.displayName

        // Status
        statusIconLayer.isHidden = true
        waitingButton.isHidden = true
        banLabel.isHidden = true
        spinner?.stopAnimating()
        spinner?.isHidden = true
        switch data.presentedStatus {
        case .online:
            statusIconLayer.contents = style.onlineDot.cgImage
            statusIconLayer.isHidden = false
            if data.waiting > 0 {
                waitingButton.setImage(style.waitingPill(data.waiting), for: .normal)
                waitingButton.accessibilityLabel = "Needs you on \(data.displayName), \(data.waiting)"
                waitingButton.accessibilityHint = "Shows requests and unread replies"
                waitingButton.isHidden = false
            }
        case .connecting:
            if spinner == nil {
                let s = UIActivityIndicatorView(style: .medium)
                s.transform = CGAffineTransform(scaleX: 0.75, y: 0.75)
                contentView.addSubview(s)
                spinner = s
            }
            spinner?.isHidden = false
            spinner?.startAnimating()
        case .relayBanned:
            statusIconLayer.contents = style.banIcon?.cgImage
            statusIconLayer.isHidden = false
            banLabel.font = style.counts
            banLabel.isHidden = false
        case .offline:
            statusIconLayer.contents = style.offlineIcon?.cgImage
            statusIconLayer.isHidden = false
        case .revoked:
            statusIconLayer.contents = style.revokedIcon?.cgImage
            statusIconLayer.isHidden = false
        case .outdated:
            statusIconLayer.contents = style.outdatedIcon?.cgImage
            statusIconLayer.isHidden = false
        }

        // Load gauges
        let hasLoad = data.cpu != nil && data.memory != nil
        for view in [cpuTitle, cpuValue, memTitle, memValue] { view.isHidden = !hasLoad }
        for layer in [cpuTrack, cpuFill, memTrack, memFill] { layer.isHidden = !hasLoad }
        if let cpu = data.cpu, let mem = data.memory {
            cpuTitle.font = style.caption2Bold
            memTitle.font = style.caption2Bold
            cpuValue.font = style.caption2Mono
            memValue.font = style.caption2Mono
            cpuValue.text = "\(cpu)%"
            memValue.text = "\(mem)%"
            let trackColor = UIColor.quaternaryLabel.resolvedColor(with: traitCollection).cgColor
            let normalFill = UIColor.secondaryLabel.resolvedColor(with: traitCollection).cgColor
            let hotFill = UIColor.systemOrange.resolvedColor(with: traitCollection).cgColor
            cpuTrack.backgroundColor = trackColor
            memTrack.backgroundColor = trackColor
            cpuFill.backgroundColor = cpu >= 80 ? hotFill : normalFill
            memFill.backgroundColor = mem >= 80 ? hotFill : normalFill
        }

        heldLabel.font = style.caption2
        heldLabel.text = data.held
        heldLabel.isHidden = data.held == nil

        // Tag pills
        while tagLayers.count < data.tags.count {
            let layer = makeStaticLayer()
            layer.contentsScale = scale
            contentView.layer.addSublayer(layer)
            tagLayers.append(layer)
        }
        for (i, layer) in tagLayers.enumerated() {
            if i < data.tags.count {
                layer.isHidden = false
                layer.contents = style.tagPill(data.tags[i]).cgImage
            } else {
                layer.isHidden = true
            }
        }

        setNeedsLayout()
    }

    @objc private func showWaiting() { onAttention?() }

    @objc private func tapped(_ gesture: UITapGestureRecognizer) {
        let point = gesture.location(in: contentView)
        if !waitingButton.isHidden, waitingButton.frame.contains(point) { return }
        if menuButton.frame.insetBy(dx: -8, dy: -8).contains(point) { return }
        onToggle?()
    }

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configurationForMenuAtLocation location: CGPoint
    ) -> UIContextMenuConfiguration? {
        UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { [weak self] _ in
            self?.makeMenu?()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let data, let style else { return }
        let bounds = contentView.bounds
        let x0: CGFloat = 4
        let menuSize: CGFloat = 28
        let rightLimit = bounds.width - 4 - menuSize - 8
        let topY: CGFloat = 8
        let line1H = style.machineLine1Height
        let line1Mid = topY + line1H / 2

        CATransaction.begin()
        CATransaction.setDisableActions(true)

        menuButton.frame = CGRect(x: bounds.width - 4 - menuSize, y: floor(line1Mid - menuSize / 2), width: menuSize, height: menuSize)

        var x = x0
        if let chev = data.collapsed ? style.chevronRightSmall : style.chevronDownSmall {
            let s = chev.size
            chevronLayer.frame = CGRect(x: x, y: floor(line1Mid - s.height / 2), width: s.width, height: s.height)
            x += s.width + 8
        }
        if let icon = data.isRemoteHost ? style.serverIcon : style.laptopIcon {
            let s = icon.size
            iconLayer.frame = CGRect(x: x, y: floor(line1Mid - s.height / 2), width: s.width, height: s.height)
            x += s.width + 8
        }

        // Right-aligned status before menu button
        var statusX = rightLimit
        switch data.presentedStatus {
        case .online:
            let dotSide: CGFloat = 8
            statusX -= dotSide
            statusIconLayer.frame = CGRect(x: statusX, y: floor(line1Mid - dotSide / 2), width: dotSide, height: dotSide)
            if data.waiting > 0 {
                let ps = style.waitingPill(data.waiting).size
                statusX -= 6 + ps.width
                let height = max(ps.height, Tokens.Size.tapTargetIOS)
                waitingButton.frame = CGRect(x: statusX, y: max(0, floor(line1Mid - height / 2)), width: ps.width, height: height)
            }
            statusX -= 8
        case .connecting:
            if let spinner {
                statusX -= 18
                spinner.center = CGPoint(x: statusX + 9, y: line1Mid)
                statusX -= 8
            }
        case .relayBanned:
            let bw = banLabel.sizeThatFits(CGSize(width: 100, height: line1H)).width
            statusX -= bw
            banLabel.frame = CGRect(x: statusX, y: topY, width: bw, height: line1H)
            if let ban = style.banIcon {
                statusX -= 4 + ban.size.width
                statusIconLayer.frame = CGRect(x: statusX, y: floor(line1Mid - ban.size.height / 2), width: ban.size.width, height: ban.size.height)
            }
            statusX -= 8
        case .offline, .revoked, .outdated:
            let img: UIImage? = switch data.presentedStatus {
            case .offline: style.offlineIcon
            case .revoked: style.revokedIcon
            case .outdated: style.outdatedIcon
            default: nil
            }
            if let img {
                let s = img.size
                statusX -= s.width
                statusIconLayer.frame = CGRect(x: statusX, y: floor(line1Mid - s.height / 2), width: s.width, height: s.height)
                statusX -= 8
            }
        }

        nameLabel.frame = CGRect(x: x, y: topY, width: max(statusX - x, 0), height: line1H)

        var y = topY + line1H
        if data.cpu != nil || data.held != nil {
            y += 4
            let loadH = style.machineLoadHeight
            let loadMid = y + loadH / 2
            var lx = x0
            if let cpu = data.cpu, let mem = data.memory {
                lx = layoutGauge(
                    x: lx, y: y, midY: loadMid, height: loadH,
                    title: cpuTitle, track: cpuTrack, fill: cpuFill, value: cpuValue, percent: cpu
                )
                lx += 12
                lx = layoutGauge(
                    x: lx, y: y, midY: loadMid, height: loadH,
                    title: memTitle, track: memTrack, fill: memFill, value: memValue, percent: mem
                )
            }
            if data.held != nil {
                let hw = heldLabel.sizeThatFits(CGSize(width: 140, height: loadH)).width
                heldLabel.frame = CGRect(x: max(lx + 8, rightLimit - hw), y: y, width: hw, height: loadH)
            }
            y += loadH
        }

        if !data.tags.isEmpty {
            y += 4
            var tx = x0
            let maxX = rightLimit
            let pillH = style.tagPillHeight
            for (i, tag) in data.tags.enumerated() where i < tagLayers.count {
                let ps = style.tagPill(tag).size
                if tx > x0, tx + ps.width > maxX {
                    tx = x0
                    y += pillH + 4
                }
                tagLayers[i].frame = CGRect(x: tx, y: y, width: ps.width, height: ps.height)
                tx += ps.width + 4
            }
        }

        CATransaction.commit()
    }

    private func layoutGauge(
        x: CGFloat, y: CGFloat, midY: CGFloat, height: CGFloat,
        title: UILabel, track: CALayer, fill: CALayer, value: UILabel, percent: Int
    ) -> CGFloat {
        var cx = x
        let tw = ceil(title.sizeThatFits(CGSize(width: 50, height: height)).width)
        title.frame = CGRect(x: cx, y: y, width: tw, height: height)
        cx += tw + 5
        let barW: CGFloat = 34
        let barH: CGFloat = 5
        let barY = floor(midY - barH / 2)
        track.frame = CGRect(x: cx, y: barY, width: barW, height: barH)
        let frac = CGFloat(min(max(percent, 0), 100)) / 100
        fill.frame = CGRect(x: cx, y: barY, width: barW * frac, height: barH)
        cx += barW + 5
        let vw = ceil(value.sizeThatFits(CGSize(width: 50, height: height)).width)
        value.frame = CGRect(x: cx, y: y, width: vw, height: height)
        return cx + vw
    }
}

/// Repository section header: cached initial tile, repository name, and `+` button.
final class WorkspacesRepoHeaderView: UITableViewHeaderFooterView {
    static let reuseID = "WorkspacesRepoHeader"

    private let avatarLayer = makeStaticLayer()
    private let titleLabel = UILabel()
    private let addButton = UIButton(type: .system)
    private var onAdd: (() -> Void)?

    override init(reuseIdentifier: String?) {
        super.init(reuseIdentifier: reuseIdentifier)
        titleLabel.textColor = .label
        titleLabel.lineBreakMode = .byTruncatingTail
        contentView.layer.addSublayer(avatarLayer)
        contentView.addSubview(titleLabel)
        let plus = UIImage(systemName: "plus", withConfiguration: UIImage.SymbolConfiguration(textStyle: .subheadline))
        addButton.setImage(plus, for: .normal)
        addButton.addTarget(self, action: #selector(tappedAdd), for: .touchUpInside)
        contentView.addSubview(addButton)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ data: RepoHeaderData, style: WorkspacesStyle, onAdd: (() -> Void)?) {
        self.onAdd = onAdd
        avatarLayer.contentsScale = traitCollection.displayScale
        avatarLayer.contents = style.repoAvatar(data.label).cgImage
        titleLabel.font = style.repoTitle
        titleLabel.text = data.label
        addButton.isHidden = onAdd == nil
        addButton.accessibilityLabel = "New worktree of \(data.label)"
        setNeedsLayout()
    }

    @objc private func tappedAdd() {
        onAdd?()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let bounds = contentView.bounds
        let midY = bounds.midY
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        avatarLayer.frame = CGRect(x: 4, y: floor(midY - 10), width: 20, height: 20)
        var rightX = bounds.width - 4
        if !addButton.isHidden {
            let btnW: CGFloat = 28
            rightX -= btnW
            addButton.frame = CGRect(x: rightX, y: floor(midY - 14), width: btnW, height: 28)
            rightX -= 4
        }
        let titleX: CGFloat = 32
        titleLabel.frame = CGRect(x: titleX, y: 0, width: max(rightX - titleX, 0), height: bounds.height)
        CATransaction.commit()
    }
}

/// Herdr session sub-header when a computer runs multiple sessions.
final class WorkspacesSessionHeaderView: UITableViewHeaderFooterView {
    static let reuseID = "WorkspacesSessionHeader"

    private let iconLayer = makeStaticLayer()
    private let titleLabel = UILabel()
    private var iconSize: CGSize = .zero

    override init(reuseIdentifier: String?) {
        super.init(reuseIdentifier: reuseIdentifier)
        titleLabel.textColor = .secondaryLabel
        titleLabel.lineBreakMode = .byTruncatingTail
        contentView.layer.addSublayer(iconLayer)
        contentView.addSubview(titleLabel)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(name: String, style: WorkspacesStyle) {
        iconLayer.contentsScale = traitCollection.displayScale
        if let img = style.sessionIcon {
            iconLayer.contents = img.cgImage
            iconSize = img.size
        }
        titleLabel.font = style.repoTitle
        titleLabel.text = name
        accessibilityLabel = "Herdr session \(name)"
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let bounds = contentView.bounds
        let midY = bounds.midY
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        iconLayer.frame = CGRect(x: 4, y: floor(midY - iconSize.height / 2), width: iconSize.width, height: iconSize.height)
        let tx = 4 + iconSize.width + 6
        titleLabel.frame = CGRect(x: tx, y: 0, width: max(bounds.width - tx - 4, 0), height: bounds.height)
        CATransaction.commit()
    }
}
