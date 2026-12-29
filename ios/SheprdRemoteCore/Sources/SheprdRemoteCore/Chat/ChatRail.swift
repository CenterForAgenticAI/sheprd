import Foundation

/// The desktop chat's right pane as the computer sends it (`chat_rail`):
/// the panels agents and automations put there. It is never part of the
/// transcript, nor cached; each message replaces the one before.
///
/// `sheprd_chat_protocol::rail` writes it. A newer computer may add parts:
/// what this app cannot read is left out, never the whole pane.
public struct ChatRail: Decodable, Hashable, Sendable {
    public var panels: [RailPanel] = []
    public var worktreePanels: [WorktreeRailPanel] = []

    public init(panels: [RailPanel] = [], worktreePanels: [WorktreeRailPanel] = []) {
        self.panels = panels
        self.worktreePanels = worktreePanels
    }

    enum CodingKeys: String, CodingKey { case panels, worktreePanels = "worktree_panels" }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        panels = try c.readable([RailPanel].self, .panels)
        worktreePanels = try c.readable([WorktreeRailPanel].self, .worktreePanels)
    }

    /// A panel with an id of its own here: a chat's and its worktree's may
    /// share one.
    public struct Listed: Identifiable, Hashable, Sendable {
        public let id: String
        public let panel: RailPanel
        /// The automation or agent that shares it with the worktree.
        public let owner: String?
    }

    /// Every panel, pinned ones first, the chat's own before the worktree's.
    public var listed: [Listed] {
        let all = panels.map { Listed(id: "chat/\($0.id)", panel: $0, owner: nil) }
            + worktreePanels.map { Listed(id: "worktree/\($0.panel.id)", panel: $0.panel, owner: $0.owner) }
        return all.filter(\.panel.pinned) + all.filter { !$0.panel.pinned }
    }
}

public struct WorktreeRailPanel: Decodable, Hashable, Sendable {
    public var panel: RailPanel
    public var owner: String?
}

public enum RailTone: String, Decodable, Hashable, Sendable {
    case normal, muted, accent, success, warning, danger, purple

    public init(from decoder: Decoder) throws {
        self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .normal
    }
}

public struct RailBadge: Decodable, Hashable, Sendable {
    public var text: String
    public var tone: RailTone = .normal

    enum CodingKeys: String, CodingKey { case text, tone }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        text = try c.decode(String.self, forKey: .text)
        tone = try c.tone()
    }
}

public struct RailProgress: Decodable, Hashable, Sendable {
    public struct Segment: Decodable, Hashable, Sendable {
        public var label: String
        public var value: UInt64
        public var tone: RailTone?
    }

    public var label: String?
    public var value: UInt64?
    public var max: UInt64 = 100
    public var caption: String?
    public var tone: RailTone = .normal
    public var segments: [Segment] = []
    public var indeterminate = false

    enum CodingKeys: String, CodingKey { case label, value, max, caption, tone, segments, indeterminate }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        label = try c.decodeIfPresent(String.self, forKey: .label)
        value = try c.decodeIfPresent(UInt64.self, forKey: .value)
        max = try c.decodeIfPresent(UInt64.self, forKey: .max) ?? 100
        caption = try c.decodeIfPresent(String.self, forKey: .caption)
        tone = try c.tone()
        segments = try c.readable([Segment].self, .segments)
        indeterminate = try c.decodeIfPresent(Bool.self, forKey: .indeterminate) ?? false
    }

    /// How much is done, 0 to 1; nil when it cannot say.
    public var fraction: Double? {
        guard !indeterminate, max > 0 else { return nil }
        return value.map { Swift.min(Double($0) / Double(max), 1) }
    }

    /// How much of the bar each segment takes, 0 to 1. Together they fill
    /// it, whatever `max` says, as on the desktop.
    public var shares: [Double] {
        let total = segments.reduce(0) { $0 + Double($1.value) }
        return segments.map { total > 0 ? Double($0.value) / total : 0 }
    }
}

public struct RailCheckItem: Decodable, Hashable, Sendable {
    public var id: String
    public var label: String
    public var detail: String?
    public var checked = false
    /// The person may tick it, on this phone only.
    public var interactive = false
    public var badge: RailBadge?

    enum CodingKeys: String, CodingKey { case id, label, detail, checked, interactive, badge }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        label = try c.decode(String.self, forKey: .label)
        detail = try c.decodeIfPresent(String.self, forKey: .detail)
        checked = try c.decodeIfPresent(Bool.self, forKey: .checked) ?? false
        interactive = try c.decodeIfPresent(Bool.self, forKey: .interactive) ?? false
        badge = try c.decodeIfPresent(RailBadge.self, forKey: .badge)
    }
}

/// What a tap may do. The words are the agent's, so none acts unseen.
public enum RailAction: Decodable, Hashable, Sendable {
    /// Puts the text in the message box.
    case draft(String)
    /// Sends the text, once the person confirms it.
    case send(String)
    case open(URL)
    case copy(String)
    /// Opens the pull request, where the person merges it.
    case merge(ChatPullRequest)

    enum CodingKeys: String, CodingKey { case kind, prompt, url, text }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        func unreadable() -> DecodingError {
            .dataCorruptedError(forKey: .kind, in: c, debugDescription: "an action this app cannot read")
        }
        switch try c.decode(String.self, forKey: .kind) {
        case "draft": self = .draft(try c.decode(String.self, forKey: .prompt))
        case "send": self = .send(try c.decode(String.self, forKey: .prompt))
        case "copy": self = .copy(try c.decode(String.self, forKey: .text))
        case "open_url":
            guard let url = URL(string: try c.decode(String.self, forKey: .url)),
                  url.scheme?.lowercased() == "https", url.host() != nil else { throw unreadable() }
            self = .open(url)
        case "merge_pull_request":
            guard let pull = ChatPullRequest(page: try c.decode(String.self, forKey: .url)) else { throw unreadable() }
            self = .merge(pull)
        default: throw unreadable()
        }
    }
}

public struct RailListItem: Decodable, Hashable, Sendable {
    public var title: String
    public var subtitle: String?
    public var dot: RailTone = .normal
    public var value: String?
    /// A bar behind the value, 0 to 100.
    public var spark: UInt8?
    public var badge: RailBadge?
    public var action: RailAction?
    public var mono = false

    enum CodingKeys: String, CodingKey { case title, subtitle, dot, value, spark, badge, action, mono }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        title = try c.decode(String.self, forKey: .title)
        subtitle = try c.decodeIfPresent(String.self, forKey: .subtitle)
        dot = try c.tone(.dot)
        value = try c.decodeIfPresent(String.self, forKey: .value)
        spark = try c.decodeIfPresent(UInt8.self, forKey: .spark)
        badge = try c.decodeIfPresent(RailBadge.self, forKey: .badge)
        action = try? c.decodeIfPresent(RailAction.self, forKey: .action)
        mono = try c.decodeIfPresent(Bool.self, forKey: .mono) ?? false
    }
}

public struct RailMetric: Decodable, Hashable, Sendable {
    public var label: String
    public var value: String
    public var delta: String?
    public var tone: RailTone?
}

public struct RailKeyValue: Decodable, Hashable, Sendable {
    public var key: String
    public var value: String
    public var mono: Bool?
    public var copy: Bool?
    public var url: String?
    public var badge: RailBadge?

    /// Where a tap leads; only a web page over HTTPS.
    public var link: URL? {
        url.flatMap(URL.init(string:)).flatMap { $0.scheme?.lowercased() == "https" && $0.host() != nil ? $0 : nil }
    }
}

public struct RailButton: Decodable, Hashable, Sendable {
    public var label: String
    public var tone: RailTone = .normal
    public var action: RailAction
    /// It shows only while a condition holds that the computer checks and
    /// this app does not, so it stays hidden here.
    public var conditional = false

    enum CodingKeys: String, CodingKey { case label, tone, action, when }
    private struct Condition: Decodable {}
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        label = try c.decode(String.self, forKey: .label)
        tone = try c.tone()
        action = try c.decode(RailAction.self, forKey: .action)
        conditional = !(try c.decodeIfPresent([Condition].self, forKey: .when) ?? []).isEmpty
    }
}

public struct RailStat: Decodable, Hashable, Sendable {
    public var label: String
    public var tone: RailTone?
}

public struct RailLogLine: Decodable, Hashable, Sendable {
    public var text: String
    public var tone: RailTone?
}

public enum RailCell: Decodable, Hashable, Sendable {
    case text(String)
    case badge(RailBadge)

    public init(from decoder: Decoder) throws {
        if let text = try? decoder.singleValueContainer().decode(String.self) { self = .text(text) }
        else { self = .badge(try RailBadge(from: decoder)) }
    }
}

/// One part of a panel.
public enum RailComponent: Decodable, Hashable, Sendable {
    case text(String, tone: RailTone, bold: Bool, mono: Bool)
    case progress(RailProgress)
    case score(label: String?, value: Int, max: Int, tone: RailTone, hint: String?)
    case stats([RailStat])
    case checklist([RailCheckItem])
    case list(id: String?, [RailListItem])
    case grid(columns: Int, [RailMetric])
    case keyValues([RailKeyValue])
    case callout(title: String?, text: String, tone: RailTone)
    /// `key` names its fold: its id, else its title, as on the desktop.
    case group(key: String, title: String, badge: RailBadge?, open: Bool, [RailCheckItem])
    case choice(id: String, options: [String], value: String?)
    case toggle(id: String, label: String, value: Bool)
    case actions([RailButton])
    case table(columns: [String], rows: [[RailCell]])
    case log([RailLogLine])
    case divider

    enum CodingKeys: String, CodingKey {
        case type, text, tone, bold, mono, id, label, value, max, hint, items, cols, rows, title, badge, open, options, buttons, columns, lines
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        func flag(_ key: CodingKeys) throws -> Bool { try c.decodeIfPresent(Bool.self, forKey: key) ?? false }
        switch try c.decode(String.self, forKey: .type) {
        case "text":
            self = .text(try c.decode(String.self, forKey: .text), tone: try c.tone(), bold: try flag(.bold), mono: try flag(.mono))
        case "progress": self = .progress(try RailProgress(from: decoder))
        case "score":
            self = .score(
                label: try c.decodeIfPresent(String.self, forKey: .label), value: Int(try c.decode(UInt8.self, forKey: .value)),
                max: Int(try c.decodeIfPresent(UInt8.self, forKey: .max) ?? 5), tone: try c.tone(),
                hint: try c.decodeIfPresent(String.self, forKey: .hint)
            )
        case "stat_strip": self = .stats(try c.readable([RailStat].self, .items))
        case "checklist": self = .checklist(try c.readable([RailCheckItem].self, .items))
        case "list": self = .list(id: try c.decodeIfPresent(String.self, forKey: .id), try c.readable([RailListItem].self, .items))
        case "grid":
            let columns = Int(try c.decodeIfPresent(UInt8.self, forKey: .cols) ?? 2)
            self = .grid(columns: Swift.min(Swift.max(columns, 1), 3), try c.readable([RailMetric].self, .items))
        case "metric": self = .grid(columns: 1, [try RailMetric(from: decoder)])
        case "kv": self = .keyValues(try c.readable([RailKeyValue].self, .rows))
        case "callout":
            self = .callout(title: try c.decodeIfPresent(String.self, forKey: .title), text: try c.decode(String.self, forKey: .text), tone: try c.tone())
        case "group":
            let title = try c.decode(String.self, forKey: .title)
            self = .group(
                key: try c.decodeIfPresent(String.self, forKey: .id) ?? title, title: title, badge: try c.decodeIfPresent(RailBadge.self, forKey: .badge),
                open: try flag(.open), try c.readable([RailCheckItem].self, .items)
            )
        case "choice":
            self = .choice(
                id: try c.decode(String.self, forKey: .id), options: try c.decode([String].self, forKey: .options),
                value: try c.decodeIfPresent(String.self, forKey: .value)
            )
        case "toggle":
            self = .toggle(id: try c.decode(String.self, forKey: .id), label: try c.decode(String.self, forKey: .label), value: try flag(.value))
        case "actions": self = .actions(try c.readable([RailButton].self, .buttons))
        case "table": self = .table(columns: try c.decode([String].self, forKey: .columns), rows: try c.decode([[RailCell]].self, forKey: .rows))
        case "log": self = .log(try c.readable([RailLogLine].self, .lines))
        case "divider": self = .divider
        case let other:
            throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "unknown component \(other)")
        }
    }
}

public struct RailPanel: Decodable, Hashable, Sendable {
    public var id: String
    public var title: String
    public var badge: RailBadge?
    public var pinned = false
    /// Shown under the title even where the panel is one line.
    public var belowHeader: RailProgress?
    public var body: [RailComponent] = []

    enum CodingKeys: String, CodingKey { case id, title, badge, pinned, body, belowHeader = "below_header" }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        title = try c.decode(String.self, forKey: .title)
        badge = try? c.decodeIfPresent(RailBadge.self, forKey: .badge)
        pinned = try c.decodeIfPresent(Bool.self, forKey: .pinned) ?? false
        belowHeader = try? c.decodeIfPresent(RailProgress.self, forKey: .belowHeader)
        body = try c.readable([RailComponent].self, .body)
    }

    /// The rows of the `checks` list a `sheprd chat rail run` panel keeps
    /// that failed, as the computer's own suggestions read them.
    public var failedChecks: [RailListItem] {
        body.flatMap { component -> [RailListItem] in
            guard case .list(id: "checks", let items) = component else { return [] }
            return items.filter { $0.dot == .danger }
        }
    }
}

/// What needs the person, said first: the sheet's headline and the rows
/// under it.
public struct RailVerdict: Hashable, Sendable {
    public struct Row: Hashable, Sendable, Identifiable {
        public var id: String
        public var title: String
        public var detail: String
        /// The panel it came from (`ChatRail.Listed.id`), or nil for the
        /// pull request.
        public var panel: String?
    }

    public var headline: String
    public var rows: [Row]

    /// nil when nothing is known to need the person.
    public init?(rail: ChatRail, branch: Home.PullRequest? = nil) {
        var rows = rail.listed.flatMap { listed in
            listed.panel.failedChecks.enumerated().map { index, check in
                Row(id: "\(listed.id)/\(index)", title: check.title, detail: listed.panel.title, panel: listed.id)
            }
        }
        if let branch, branch.tone == .attention {
            rows.insert(Row(id: "pull", title: "Pull request #\(branch.number)", detail: "Needs attention", panel: nil), at: 0)
        }
        guard !rows.isEmpty else { return nil }
        self.rows = rows
        headline = rows.count == 1 ? "1 thing to fix" : "\(rows.count) things to fix"
    }
}

/// Reads as `Value`, or nothing when this app cannot.
private struct Readable<Value: Decodable>: Decodable {
    let value: Value?
    init(from decoder: Decoder) throws { value = try? Value(from: decoder) }
}

private extension KeyedDecodingContainer {
    /// The elements this app can read; none when the key is missing.
    func readable<Element: Decodable>(_: [Element].Type, _ key: Key) throws -> [Element] {
        try decodeIfPresent([Readable<Element>].self, forKey: key)?.compactMap(\.value) ?? []
    }
}

private extension KeyedDecodingContainer where Key: RawRepresentable, Key.RawValue == String {
    func tone(_ key: Key? = nil) throws -> RailTone {
        guard let key = key ?? Key(rawValue: "tone") else { return .normal }
        return try decodeIfPresent(RailTone.self, forKey: key) ?? .normal
    }
}
