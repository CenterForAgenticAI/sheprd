import SheprdGitHub
import SwiftUI

/// What an issue header and detail screen know before GitHub answers.
struct IssueSummary: Hashable {
    var number: UInt64
    var title: String?
    var url: URL?
    var look: IssueLook
    var author: String?
    var labels: [GitHubIssueLabel]
    var assignees: [String]

    init(
        number: UInt64, title: String? = nil, url: URL? = nil,
        look: IssueLook = .unknown, author: String? = nil,
        labels: [GitHubIssueLabel] = [], assignees: [String] = []
    ) {
        self.number = number
        self.title = title
        self.url = url
        self.look = look
        self.author = author
        self.labels = labels
        self.assignees = assignees
    }

    init(_ issue: GitHubSearchIssue) {
        self.init(
            number: issue.number, title: issue.title, url: issue.url,
            look: IssueLook(issue.state, reason: issue.stateReason),
            author: issue.author, labels: issue.labels, assignees: issue.assignees
        )
    }
}

/// An issue's lifecycle as icon, word, and color.
enum IssueLook: Hashable {
    case open
    case closedCompleted
    case closedNotPlanned
    case unknown

    init(_ state: GitHubIssueState, reason: GitHubIssueStateReason = .none) {
        switch state {
        case .open:
            self = .open
        case .closed:
            switch reason {
            case .notPlanned, .duplicate: self = .closedNotPlanned
            default: self = .closedCompleted
            }
        case .unknown:
            self = .unknown
        }
    }

    init(_ state: IssueFilter.State) {
        switch state {
        case .open: self = .open
        case .closed: self = .closedCompleted
        }
    }

    var label: String {
        switch self {
        case .open: "Open"
        case .closedCompleted: "Closed"
        case .closedNotPlanned: "Not planned"
        case .unknown: "Issue"
        }
    }

    var symbol: String {
        switch self {
        case .open, .unknown: "smallcircle.filled.circle"
        case .closedCompleted: "checkmark.circle"
        case .closedNotPlanned: "slash.circle"
        }
    }

    var color: Color {
        switch self {
        case .open: .green
        case .closedCompleted: .purple
        case .closedNotPlanned, .unknown: .secondary
        }
    }
}

/// A capsule with the issue state's icon and word, mirroring `PullRequestStatePill`.
struct IssueStatePill: View {
    var look: IssueLook

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: look.symbol)
            Text(look.label)
        }
        .font(.caption.weight(.semibold))
        .foregroundStyle(look == .open ? .white : look.color)
        .padding(.horizontal, 9).padding(.vertical, 4)
        .background(look == .open ? AnyShapeStyle(Color.green.gradient) : AnyShapeStyle(.fill.tertiary), in: .capsule)
    }
}

/// A compact GitHub label pill tinted with the label's validated hex color.
struct IssueLabelPill: View {
    var label: GitHubIssueLabel

    var body: some View {
        let tint = Self.color(from: label.color)
        Text(verbatim: label.name)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(tint ?? .secondary)
            .lineLimit(1)
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background((tint ?? .secondary).opacity(0.16), in: .capsule)
    }

    static func color(from hex: String?) -> Color? {
        guard let hex, hex.count == 6, let value = UInt32(hex, radix: 16) else { return nil }
        let r = Double((value >> 16) & 0xFF) / 255.0
        let g = Double((value >> 8) & 0xFF) / 255.0
        let b = Double(value & 0xFF) / 255.0
        return Color(red: r, green: g, blue: b)
    }
}
