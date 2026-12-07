import SheprdRemoteCore
import SwiftUI
import UIKit

/// Everything a Home row shows and offers, worked out once when its agent
/// changes rather than each time the row scrolls into view: its words,
/// colors, and pictures (`face`), what a tap, swipe, or long press acts on,
/// and, once asked, its layout at a width.
///
/// `ChatRowLabel` and `AgentTerminalRowLabel` say the same in SwiftUI;
/// both read `RowText`, so the two lists cannot drift apart.
@MainActor
final class HomeRowContent {
    /// What the row looks like. Two rows with equal faces draw the same,
    /// so an update that leaves a face as it was touches no cell.
    struct Face: Equatable {
        var title: String
        var unread: Bool
        /// The agent's logo (`AgentMark`).
        var mark: String
        /// The badge on the tile, none while idle.
        var badge: Home.AgentStatus?
        var drafted = false
        var trailing = Trailing.none
        /// The symbol starting the detail line.
        var symbol: String?
        /// The detail line's parts, joined by " · ".
        var parts: [Part]
        /// The detail is in the text's own color, not dimmed.
        var detailPrimary = false
        var pill: Pill?
        var tags: [String] = []
        /// What VoiceOver reads for the whole row.
        var accessibility: String
    }

    enum Trailing: Equatable {
        case none
        /// The turn running since then, counting up; `long` once past an
        /// hour, which needs room for hours.
        case timer(Date, long: Bool)
        /// How long ago it last answered (`LastAnswer.label`).
        case time(String, unread: Bool)
    }

    struct Part: Equatable {
        var text: String
        /// A workspace whose pull request merged, in that state's color.
        var merged = false
    }

    enum Pill: Equatable {
        case pullRequest(UInt64, Home.PullRequest.Tone)
        case unopened

        var text: String {
            switch self {
            case let .pullRequest(number, _): "#\(number)"
            case .unopened: "+PR"
            }
        }

        var color: UIColor {
            switch self {
            case let .pullRequest(_, tone): UIColor(tone.color)
            case .unopened: .systemYellow
            }
        }
    }

    let id: String
    let face: Face
    /// The status the edge index colors it by.
    let status: Home.AgentStatus
    /// What a tap opens.
    let route: Route?
    let read: ReadTarget?
    let favorite: FavoriteTarget?
    let close: CloseTarget?
    /// A chat, which a swipe can ask to summarize.
    let summarize: PaneKey?
    /// A chat waiting on a question, drawn as `AnswerCard` instead.
    let card: ChatItem?

    private var strings: (style: ObjectIdentifier, title: NSAttributedString, detail: NSAttributedString)?
    private var measured: (key: LayoutKey, layout: HomeRowLayout)?
    private var measuredCard: (key: LayoutKey, problem: String?, layout: HomeCardLayout)?

    init(
        id: String, face: Face, status: Home.AgentStatus, route: Route?, read: ReadTarget?, favorite: FavoriteTarget?,
        close: CloseTarget?, summarize: PaneKey?, card: ChatItem?
    ) {
        self.id = id
        self.face = face
        self.status = status
        self.route = route
        self.read = read
        self.favorite = favorite
        self.close = close
        self.summarize = summarize
        self.card = card
    }

    /// Whether `other` draws as this does and offers the same.
    func looks(like other: HomeRowContent) -> Bool {
        face == other.face && status == other.status && route == other.route && read == other.read && favorite == other.favorite
            && close == other.close && card == other.card
    }

    // MARK: Building

    /// `row` as Home lists it: `grouped` under its workspace's section,
    /// which names it, with `pullRequest` the badge GitHub gave its
    /// workspace, at `now`.
    static func make(_ row: HomeRow, grouped: Bool, pullRequest: Home.PullRequest?, now: Date) -> HomeRowContent {
        let pill: Pill? = pullRequest.map { .pullRequest($0.number, $0.tone) }
        switch row {
        case let .chat(item):
            return chat(item, id: row.id, grouped: grouped, pill: pill ?? unopened(item.workspace), row: row, now: now)
        case let .agent(item):
            return agent(item, id: row.id, grouped: grouped, pill: pill ?? unopened(item.workspace), row: row, now: now)
        }
    }

    private static func unopened(_ workspace: Home.Workspace) -> Pill? {
        workspace.unopenedCommits != nil ? .unopened : nil
    }

    private static func chat(_ item: ChatItem, id: String, grouped: Bool, pill: Pill?, row: HomeRow, now: Date) -> HomeRowContent {
        let title = RowText.title(of: item)
        let (symbol, said) = RowText.detail(of: item)
        var parts = place(item.computer, item.workspace, shows: !grouped)
        if let said { parts.append(Part(text: said)) }
        if parts.isEmpty { parts = [Part(text: RowText.emptyLine(item))] }
        let badge = badge(item.question != nil ? .blocked : item.chat.status)
        var trailing = Trailing.none
        if item.working, let started = item.chat.summary?.turnStartedMs {
            let start = Date(timeIntervalSince1970: Double(started) / 1000)
            trailing = .timer(start, long: now.timeIntervalSince(start) >= 3600)
        } else if !item.needsYou, let date = item.lastAnswer {
            trailing = .time(LastAnswer.label(date, now: now), unread: item.unread)
        }
        let tags = item.workspace.rowLabels(agent: item.chat.labels)
        let face = Face(
            title: title, unread: item.unread, mark: AgentMark.named(item.chat.agent), badge: badge,
            drafted: item.drafted, trailing: trailing, symbol: symbol, parts: parts,
            detailPrimary: item.unread, pill: pill, tags: tags,
            accessibility: spoken(
                unread: item.unread, title: title, badge: badge, drafted: item.drafted,
                lastAnswer: trailing == .none || item.working ? nil : item.lastAnswer,
                detail: parts.map(\.text).joined(separator: ", "), pill: pill, tags: tags
            )
        )
        let close = CloseTarget.chat(item.key, title: item.chat.title)
        return HomeRowContent(
            id: id, face: face, status: row.status, route: .chat(item.key, title: item.chat.title), read: row.readTarget,
            favorite: row.favoriteTarget, close: close, summarize: item.key, card: item.question == nil ? nil : item
        )
    }

    private static func agent(_ item: TerminalItem, id: String, grouped: Bool, pill: Pill?, row: HomeRow, now: Date) -> HomeRowContent {
        var parts = grouped ? [Part(text: RowText.tabName(of: item))] : place(item.computer, item.workspace, shows: true)
        if let preview = RowText.preview(of: item) { parts.append(Part(text: preview)) }
        let badge = badge(item.agent?.status ?? .unknown)
        var trailing = Trailing.none
        if !item.needsYou, !item.working, let date = item.changed {
            trailing = .time(LastAnswer.label(date, now: now), unread: item.unread)
        }
        let tags = item.workspace.rowLabels(agent: item.agent?.labels)
        let detail = parts.map(\.text).joined(separator: ", ")
        let face = Face(
            title: item.title, unread: item.unread, mark: AgentMark.named(item.agent?.name), badge: badge,
            trailing: trailing, symbol: "apple.terminal", parts: parts, pill: pill, tags: tags,
            accessibility: spoken(
                unread: item.unread, title: item.title, badge: badge, drafted: false,
                lastAnswer: trailing == .none ? nil : item.changed,
                detail: String(localized: "Terminal: \(detail)"), pill: pill, tags: tags
            )
        )
        return HomeRowContent(
            id: id, face: face, status: row.status, route: item.route, read: row.readTarget, favorite: row.favoriteTarget,
            close: item.closeTarget, summarize: nil, card: nil
        )
    }

    /// Where an agent runs: its computer and workspace, unless its section
    /// names them.
    private static func place(_ computer: Computer, _ workspace: Home.Workspace, shows: Bool) -> [Part] {
        guard shows else { return [] }
        return [Part(text: computer.name), Part(text: workspace.label, merged: workspace.merged)]
    }

    /// The badge `StatusMark` shows for `status`: none while idle.
    private static func badge(_ status: Home.AgentStatus) -> Home.AgentStatus? {
        switch status {
        case .blocked, .working, .done: status
        case .idle, .unknown: nil
        }
    }

    private static func spoken(
        unread: Bool, title: String, badge: Home.AgentStatus?, drafted: Bool, lastAnswer: Date?,
        detail: String, pill: Pill?, tags: [String]
    ) -> String {
        var words: [String] = []
        if unread { words.append(String(localized: "Unread")) }
        words.append(title)
        if let badge { words.append(badge.label) }
        if drafted { words.append(String(localized: "Draft not sent")) }
        if let lastAnswer {
            words.append(String(localized: "Last answered \(lastAnswer.formatted(.relative(presentation: .named)))"))
        }
        words.append(detail)
        switch pill {
        case let .pullRequest(number, tone)?: words.append(String(localized: "Pull request \(number), \(tone.label)"))
        case .unopened?: words.append(String(localized: "No pull request"))
        case nil: break
        }
        words += tags
        return words.joined(separator: ", ")
    }

    // MARK: Drawing

    /// The title and detail as the row's labels draw them in `style`.
    func text(_ style: HomeRowStyle) -> (title: NSAttributedString, detail: NSAttributedString) {
        if let strings, strings.style == ObjectIdentifier(style) { return (strings.title, strings.detail) }
        let title = NSAttributedString(string: face.title, attributes: [
            .font: face.unread ? style.titleBold : style.title,
            .foregroundColor: UIColor.label,
        ])
        let color: UIColor = face.detailPrimary ? .label : .secondaryLabel
        let base: [NSAttributedString.Key: Any] = [.font: style.detail, .foregroundColor: color]
        let detail = NSMutableAttributedString()
        if let symbol = face.symbol, let image = style.art.symbol(symbol, font: style.detail) {
            detail.append(NSAttributedString(attachment: NSTextAttachment(image: image.withTintColor(color))))
            detail.append(NSAttributedString(string: " ", attributes: base))
        }
        let merged = UIColor(Home.PullRequest.Tone.merged.color)
        for (index, part) in face.parts.enumerated() {
            if index > 0 { detail.append(NSAttributedString(string: " · ", attributes: base)) }
            var attributes = base
            if part.merged { attributes[.foregroundColor] = merged }
            detail.append(NSAttributedString(string: part.text, attributes: attributes))
        }
        detail.addAttributes([.font: style.detail], range: NSRange(location: 0, length: detail.length))
        strings = (ObjectIdentifier(style), title, detail)
        return (title, detail)
    }

    /// The text of the trailing time at `now`.
    func trailingText(now: Date) -> String? {
        switch face.trailing {
        case .none: nil
        case let .timer(start, _): Self.elapsed(now.timeIntervalSince(start))
        case let .time(text, _): text
        }
    }

    /// A running turn's time as `Text(timerInterval:)` shows it: "0:42",
    /// "12:05", "1:02:03".
    static func elapsed(_ seconds: TimeInterval) -> String {
        let total = max(Int(seconds), 0)
        let hours = total / 3600, minutes = total / 60 % 60, rest = total % 60
        return hours > 0
            ? String(format: "%d:%02d:%02d", hours, minutes, rest)
            : String(format: "%d:%02d", minutes, rest)
    }

    /// Where everything sits in a row `width` wide whose content starts
    /// `leading` from its edge and ends `trailing` before the other, kept
    /// until the style or size changes, so a row scrolling back into view,
    /// and the table asking its height, cost nothing.
    func layout(_ style: HomeRowStyle, width: CGFloat, leading: CGFloat, trailing: CGFloat) -> HomeRowLayout {
        let key = LayoutKey(style: ObjectIdentifier(style), width: width, leading: leading, trailing: trailing)
        if let measured, measured.key == key { return measured.layout }
        let layout = HomeRowLayout(self, style: style, width: width, leading: leading, trailing: trailing)
        measured = (key, layout)
        return layout
    }

    /// The card's layout from `make`, kept while the style, width, and
    /// problem hold.
    func cachedCard(_ style: HomeRowStyle, width: CGFloat, problem: String?, make: () -> HomeCardLayout) -> HomeCardLayout {
        let key = LayoutKey(style: ObjectIdentifier(style), width: width, leading: 0, trailing: 0)
        if let measuredCard, measuredCard.key == key, measuredCard.problem == problem { return measuredCard.layout }
        let layout = make()
        measuredCard = (key, problem, layout)
        return layout
    }

    private struct LayoutKey: Equatable {
        let style: ObjectIdentifier
        let width: CGFloat
        let leading: CGFloat
        let trailing: CGFloat
    }
}

/// The frames of a Home row's parts, in its content view.
struct HomeRowLayout {
    var height: CGFloat = HomeRowStyle.minimumHeight
    var dot = CGRect.zero
    var tile = CGRect.zero
    var disc = CGRect.zero
    var title = CGRect.zero
    var draft = CGRect.zero
    var time = CGRect.zero
    var detail = CGRect.zero
    var pill = CGRect.zero
    var tags: [CGRect] = []
    var chevron = CGRect.zero
    /// Where the separator under the row starts: under the text.
    var separator: CGFloat = 0

    @MainActor
    init(_ content: HomeRowContent, style: HomeRowStyle, width: CGFloat, leading: CGFloat, trailing: CGFloat) {
        let face = content.face
        let text = content.text(style)
        let tileSide = HomeRowArt.tileSide
        let textX = leading + tileSide + HomeRowStyle.tileGap
        let chevronSize = style.chevron?.size ?? .zero
        let chevronX = width - trailing - chevronSize.width
        let right = chevronX - HomeRowStyle.chevronGap
        let available = max(right - textX, 0)
        separator = textX

        // The title's line: the title, then a draft's pencil and the time.
        var used: CGFloat = 0
        var timeWidth: CGFloat = 0
        let timeFont = Self.timeFont(face, style)
        switch face.trailing {
        case .none: break
        case let .timer(_, long): timeWidth = TextMeasure.width(long ? "00:00:00" : "00:00", font: timeFont)
        case let .time(text, _): timeWidth = TextMeasure.width(text, font: timeFont)
        }
        if timeWidth > 0 { used += timeWidth + HomeRowStyle.itemGap }
        let draftSize = face.drafted ? (style.art.symbol("pencil.circle.fill", font: style.title)?.size ?? .zero) : .zero
        if face.drafted { used += draftSize.width + HomeRowStyle.itemGap }
        let titleWidth = max(available - used, 0)
        let titleHeight = TextMeasure.height(text.title, width: titleWidth, lines: style.titleLines)

        // The detail's line, with the pull request's pill after it.
        let pillSize = face.pill.map { Self.pill($0, style).size } ?? .zero
        let detailWidth = max(available - (face.pill == nil ? 0 : pillSize.width + HomeRowStyle.itemGap), 0)
        let detailHeight = TextMeasure.height(text.detail, width: detailWidth, lines: style.detailLines)

        // Tags wrap under it.
        var tagFrames: [CGRect] = []
        var origin = CGPoint.zero
        var lineHeight: CGFloat = 0
        for tag in face.tags {
            var size = Self.tag(tag, style).size
            size.width = min(size.width, available)
            if origin.x > 0, origin.x + size.width > available {
                origin = CGPoint(x: 0, y: origin.y + lineHeight + HomeRowStyle.tagGap)
                lineHeight = 0
            }
            tagFrames.append(CGRect(origin: origin, size: size))
            origin.x += size.width + HomeRowStyle.tagGap
            lineHeight = max(lineHeight, size.height)
        }
        let tagsHeight = tagFrames.isEmpty ? 0 : origin.y + lineHeight

        var column = titleHeight + HomeRowStyle.lineGap + detailHeight
        if tagsHeight > 0 { column += HomeRowStyle.lineGap + tagsHeight }
        height = ceil(max(HomeRowStyle.minimumHeight, column + HomeRowStyle.verticalPadding * 2))
        let top = floor((height - column) / 2)

        tile = CGRect(x: leading, y: floor((height - tileSide) / 2), width: tileSide, height: tileSide)
        let discSide = HomeRowArt.discSide
        disc = CGRect(x: tile.maxX - discSide + 6, y: tile.maxY - discSide + 6, width: discSide, height: discSide)
        dot = CGRect(x: leading - 15, y: floor(height / 2 - 5), width: 10, height: 10)
        title = CGRect(x: textX, y: top, width: titleWidth, height: titleHeight)
        var x = right
        if timeWidth > 0 {
            x -= timeWidth
            // On the title's first baseline.
            let y = top + style.title.ascender - timeFont.ascender
            time = CGRect(x: x, y: round(y), width: timeWidth, height: ceil(timeFont.lineHeight))
            x -= HomeRowStyle.itemGap
        }
        if face.drafted {
            x -= draftSize.width
            draft = CGRect(x: x, y: round(top + (style.title.lineHeight - draftSize.height) / 2), width: draftSize.width, height: draftSize.height)
        }
        let detailY = top + titleHeight + HomeRowStyle.lineGap
        detail = CGRect(x: textX, y: detailY, width: detailWidth, height: detailHeight)
        if face.pill != nil {
            let y = detailY + style.detail.ascender - (Self.pillVertical + style.pill.ascender)
            pill = CGRect(x: right - pillSize.width, y: round(y), width: pillSize.width, height: pillSize.height)
        }
        let tagsY = detailY + detailHeight + HomeRowStyle.lineGap
        tags = tagFrames.map { $0.offsetBy(dx: textX, dy: tagsY) }
        chevron = CGRect(
            x: chevronX, y: floor((height - chevronSize.height) / 2), width: chevronSize.width, height: chevronSize.height
        )
    }

    static let pillVertical: CGFloat = 2

    @MainActor
    static func timeFont(_ face: HomeRowContent.Face, _ style: HomeRowStyle) -> UIFont {
        if case .time(_, unread: true) = face.trailing { return style.timeBold }
        return style.time
    }

    @MainActor
    static func pill(_ pill: HomeRowContent.Pill, _ style: HomeRowStyle) -> UIImage {
        style.art.pill(pill.text, font: style.pill, color: pill.color, horizontal: 7, vertical: pillVertical)
    }

    @MainActor
    static func tag(_ tag: String, _ style: HomeRowStyle) -> UIImage {
        style.art.pill(tag, font: style.tag, color: UIColor(RepositoryAvatar.tint(tag.lowercased())), horizontal: 8, vertical: 3)
    }
}
