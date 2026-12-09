import UIKit

/// Section header for a DigitalOcean VM currently being created or whose setup
/// failed: server icon, VM name, region/size detail, and a live spinner or error
/// mark. Matches `WorkspacesMachineHeaderView`'s spacing and typography.
final class WorkspacesDeployingHeaderView: UITableViewHeaderFooterView {
    static let reuseID = "WorkspacesDeployingHeader"

    private let iconLayer = makeStaticLayer()
    private let nameLabel = UILabel()
    private let detailLabel = UILabel()
    private let statusIconLayer = makeStaticLayer()
    private var spinner: UIActivityIndicatorView?
    private let dismissButton = UIButton(type: .system)

    private var data: DeployingHeaderData?
    private var style: WorkspacesStyle?
    private var onTap: (() -> Void)?
    private var onDismiss: (() -> Void)?

    override init(reuseIdentifier: String?) {
        super.init(reuseIdentifier: reuseIdentifier)
        nameLabel.textColor = .label
        nameLabel.lineBreakMode = .byTruncatingTail
        detailLabel.textColor = .secondaryLabel
        detailLabel.lineBreakMode = .byTruncatingTail
        contentView.layer.addSublayer(iconLayer)
        contentView.layer.addSublayer(statusIconLayer)
        contentView.addSubview(nameLabel)
        contentView.addSubview(detailLabel)

        let xmark = UIImage(systemName: "xmark.circle.fill", withConfiguration: UIImage.SymbolConfiguration(textStyle: .title3))
        dismissButton.setImage(xmark, for: .normal)
        dismissButton.tintColor = .secondaryLabel
        dismissButton.accessibilityLabel = "Dismiss failed server deploy"
        dismissButton.addTarget(self, action: #selector(tappedDismiss), for: .touchUpInside)
        contentView.addSubview(dismissButton)

        let tap = UITapGestureRecognizer(target: self, action: #selector(tappedHeader))
        contentView.addGestureRecognizer(tap)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(
        _ data: DeployingHeaderData,
        style: WorkspacesStyle,
        onTap: @escaping () -> Void,
        onDismiss: @escaping () -> Void
    ) {
        self.onTap = onTap
        self.onDismiss = onDismiss
        let changed = self.data != data || self.style !== style
        self.data = data
        self.style = style
        guard changed else { return }

        let scale = traitCollection.displayScale
        iconLayer.contentsScale = scale
        statusIconLayer.contentsScale = scale
        iconLayer.contents = style.serverIcon?.cgImage
        nameLabel.font = style.machineTitle
        nameLabel.text = data.name
        detailLabel.font = style.caption2
        detailLabel.text = data.detail

        if data.failed {
            spinner?.stopAnimating()
            spinner?.isHidden = true
            statusIconLayer.contents = style.revokedIcon?.cgImage
            statusIconLayer.isHidden = false
            dismissButton.isHidden = false
        } else {
            statusIconLayer.isHidden = true
            dismissButton.isHidden = true
            if spinner == nil {
                let indicator = UIActivityIndicatorView(style: .medium)
                indicator.transform = CGAffineTransform(scaleX: 0.75, y: 0.75)
                contentView.addSubview(indicator)
                spinner = indicator
            }
            spinner?.isHidden = false
            spinner?.startAnimating()
        }
        setNeedsLayout()
    }

    @objc private func tappedHeader(_ gesture: UITapGestureRecognizer) {
        let point = gesture.location(in: contentView)
        if !dismissButton.isHidden, dismissButton.frame.insetBy(dx: -8, dy: -8).contains(point) { return }
        onTap?()
    }

    @objc private func tappedDismiss() {
        onDismiss?()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let data, let style else { return }
        let bounds = contentView.bounds
        let x0: CGFloat = 4
        let topY: CGFloat = 8
        let line1H = style.machineLine1Height
        let line1Mid = topY + line1H / 2
        var rightX = bounds.width - 4

        CATransaction.begin()
        CATransaction.setDisableActions(true)

        if !dismissButton.isHidden {
            let btnSize: CGFloat = 28
            rightX -= btnSize
            dismissButton.frame = CGRect(x: rightX, y: floor(line1Mid - btnSize / 2), width: btnSize, height: btnSize)
            rightX -= 8
        }

        if data.failed {
            if let img = style.revokedIcon {
                let s = img.size
                rightX -= s.width
                statusIconLayer.frame = CGRect(x: rightX, y: floor(line1Mid - s.height / 2), width: s.width, height: s.height)
                rightX -= 8
            }
        } else if let spinner {
            rightX -= 18
            spinner.center = CGPoint(x: rightX + 9, y: line1Mid)
            rightX -= 8
        }

        var x = x0
        if let icon = style.serverIcon {
            let s = icon.size
            iconLayer.frame = CGRect(x: x, y: floor(line1Mid - s.height / 2), width: s.width, height: s.height)
            x += s.width + 8
        }

        nameLabel.frame = CGRect(x: x, y: topY, width: max(rightX - x, 0), height: line1H)
        let detailY = topY + line1H + 4
        detailLabel.frame = CGRect(x: x0, y: detailY, width: max(bounds.width - x0 - 8, 0), height: style.machineLoadHeight)

        CATransaction.commit()
    }
}

/// Live status row under a deploying DigitalOcean VM header: current step title,
/// elapsed time, progress bar (or error summary), and trailing chevron.
final class WorkspacesDeployingCell: UITableViewCell {
    static let reuseID = "WorkspacesDeploying"

    private let titleLabel = UILabel()
    private let elapsedLabel = UILabel()
    private let subtitleLabel = UILabel()
    private let progressTrack = makeStaticLayer()
    private let progressFill = makeStaticLayer()
    private let chevronLayer = makeStaticLayer()

    private(set) var data: DeployingRowData?
    private var style: WorkspacesStyle?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        titleLabel.lineBreakMode = .byTruncatingTail
        elapsedLabel.textColor = .secondaryLabel
        elapsedLabel.textAlignment = .right
        subtitleLabel.textColor = .secondaryLabel
        subtitleLabel.lineBreakMode = .byTruncatingTail
        progressTrack.cornerRadius = 2.5
        progressFill.cornerRadius = 2.5
        contentView.layer.addSublayer(progressTrack)
        contentView.layer.addSublayer(progressFill)
        contentView.layer.addSublayer(chevronLayer)
        contentView.addSubview(titleLabel)
        contentView.addSubview(elapsedLabel)
        contentView.addSubview(subtitleLabel)
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ data: DeployingRowData, style: WorkspacesStyle) {
        let changed = self.data != data || self.style !== style
        self.data = data
        self.style = style
        guard changed else { return }

        let scale = traitCollection.displayScale
        chevronLayer.contentsScale = scale
        chevronLayer.contents = style.chevronImage?.cgImage

        titleLabel.font = style.title
        titleLabel.text = data.title
        titleLabel.textColor = data.failed ? .systemRed : .label

        elapsedLabel.font = style.caption2Mono
        elapsedLabel.text = data.elapsed
        elapsedLabel.isHidden = data.elapsed == nil

        subtitleLabel.font = style.counts
        subtitleLabel.text = data.subtitle

        let hasProgress = data.progress != nil
        progressTrack.isHidden = !hasProgress
        progressFill.isHidden = !hasProgress
        if hasProgress {
            progressTrack.backgroundColor = UIColor.quaternaryLabel.resolvedColor(with: traitCollection).cgColor
            progressFill.backgroundColor = tintColor.resolvedColor(with: traitCollection).cgColor
        }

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

        var rightX = bounds.width - trailing
        if let chevron = style.chevronImage {
            let cs = chevron.size
            rightX -= cs.width
            chevronLayer.frame = CGRect(x: rightX, y: floor(midY - cs.height / 2), width: cs.width, height: cs.height)
            rightX -= 10
        }

        let contentW = max(rightX - leading, 0)
        let titleH = ceil(style.title.lineHeight)
        let subH = ceil(style.counts.lineHeight)
        let barH: CGFloat = 5
        let hasProgress = data.progress != nil
        let totalH = hasProgress ? (titleH + 6 + barH + 6 + subH) : (titleH + 3 + subH)
        var y = floor(midY - totalH / 2)

        var titleW = contentW
        if let elapsed = data.elapsed, !elapsed.isEmpty {
            let ew = ceil(elapsedLabel.sizeThatFits(CGSize(width: 72, height: titleH)).width)
            elapsedLabel.frame = CGRect(x: rightX - ew, y: y + floor((titleH - style.caption2Mono.lineHeight) / 2), width: ew, height: ceil(style.caption2Mono.lineHeight))
            titleW = max(contentW - ew - 8, 0)
        }
        titleLabel.frame = CGRect(x: leading, y: y, width: titleW, height: titleH)
        y += titleH

        if let progress = data.progress {
            y += 6
            let clamped = CGFloat(min(max(progress, 0.04), 1.0))
            progressTrack.frame = CGRect(x: leading, y: y, width: contentW, height: barH)
            progressFill.frame = CGRect(x: leading, y: y, width: contentW * clamped, height: barH)
            y += barH + 6
        } else {
            y += 3
        }

        subtitleLabel.frame = CGRect(x: leading, y: y, width: contentW, height: subH)

        CATransaction.commit()
    }
}

/// Placeholder/action row shown under an uncollapsed computer that currently has
/// no workspaces (for example, a newly created DigitalOcean VM still connecting
/// or before any workspace/project has been opened on it).
final class WorkspacesEmptyMachineCell: UITableViewCell {
    static let reuseID = "WorkspacesEmptyMachine"

    private let titleLabel = UILabel()
    private let subtitleLabel = UILabel()
    private let chevronLayer = makeStaticLayer()

    private(set) var data: EmptyMachineRowData?
    private var style: WorkspacesStyle?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        titleLabel.textColor = .secondaryLabel
        titleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.textColor = .tertiaryLabel
        subtitleLabel.lineBreakMode = .byTruncatingTail
        contentView.layer.addSublayer(chevronLayer)
        contentView.addSubview(titleLabel)
        contentView.addSubview(subtitleLabel)
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ data: EmptyMachineRowData, style: WorkspacesStyle) {
        let changed = self.data != data || self.style !== style
        self.data = data
        self.style = style
        guard changed else { return }

        chevronLayer.contentsScale = traitCollection.displayScale
        chevronLayer.contents = style.chevronImage?.cgImage
        titleLabel.font = style.title
        titleLabel.text = data.title
        subtitleLabel.font = style.counts
        subtitleLabel.text = data.subtitle
        accessibilityLabel = data.accessibilityLabel
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let style else { return }
        let bounds = contentView.bounds
        let leading: CGFloat = 20
        let trailing: CGFloat = 16
        let midY = bounds.midY

        CATransaction.begin()
        CATransaction.setDisableActions(true)

        var rightX = bounds.width - trailing
        if let chevron = style.chevronImage {
            let cs = chevron.size
            rightX -= cs.width
            chevronLayer.frame = CGRect(x: rightX, y: floor(midY - cs.height / 2), width: cs.width, height: cs.height)
            rightX -= 10
        }

        let textW = max(rightX - leading, 0)
        let titleH = ceil(style.title.lineHeight)
        let subH = ceil(style.counts.lineHeight)
        let totalH = titleH + 1 + subH
        let topY = floor(midY - totalH / 2)
        titleLabel.frame = CGRect(x: leading, y: topY, width: textW, height: titleH)
        subtitleLabel.frame = CGRect(x: leading, y: topY + titleH + 1, width: textW, height: subH)

        CATransaction.commit()
    }
}
