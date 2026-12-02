import SheprdGitHub
import SwiftUI

/// An issue's conversation: the description with its reactions, then comments
/// and timeline events beside each actor's avatar on a vertical timeline.
struct IssueConversation: View {
    let detail: IssueDetail
    var pendingReactions: Set<PullRequestDetail.ReactionContent> = []
    var reactionError: String? = nil
    var onToggleReaction: ((PullRequestDetail.ReactionContent) -> Void)? = nil

    var body: some View {
        Section {
            IssueTimelineRow(
                actor: detail.author,
                title: "\(detail.author ?? "Someone") opened this",
                date: detail.createdAt,
                last: detail.timeline.isEmpty && detail.earlierItems == 0
            ) {
                VStack(alignment: .leading, spacing: 8) {
                    if detail.body.isEmpty {
                        Text("No description provided.").font(.subheadline).foregroundStyle(.secondary).italic()
                    } else {
                        MarkdownView(text: detail.body).font(.subheadline)
                    }
                    if !detail.reactions.isEmpty || (detail.canReact && onToggleReaction != nil) {
                        PullRequestReactions(
                            reactions: detail.reactions,
                            canReact: detail.canReact,
                            pending: pendingReactions,
                            error: reactionError,
                            onToggle: onToggleReaction
                        )
                    }
                }
            }
            if detail.earlierItems > 0 {
                Label(
                    detail.earlierItems == 1 ? "1 earlier item is on GitHub" : "\(detail.earlierItems) earlier items are on GitHub",
                    systemImage: "ellipsis"
                )
                .font(.footnote).foregroundStyle(.secondary)
            }
            ForEach(detail.timeline) { item in
                IssueTimelineItemRow(item: item, last: item.id == detail.timeline.last?.id)
            }
        } header: {
            Text("Conversation")
        }
    }
}

private struct IssueTimelineItemRow: View {
    let item: IssueDetail.TimelineItem
    let last: Bool

    private var who: String { item.actor ?? "Someone" }

    var body: some View {
        switch item.kind {
        case let .comment(body):
            IssueTimelineRow(actor: item.actor, title: "\(who) commented", date: item.date, last: last) {
                MarkdownView(text: body).font(.subheadline)
            }
        case let .labeled(label):
            IssueTimelineRow(actor: item.actor, title: "\(who) added label", date: item.date, last: last,
                             symbol: "tag", compact: true) {
                IssueLabelPill(label: label)
            }
        case let .assigned(login):
            event("person.badge.plus", "\(who) assigned \(login)")
        case let .crossReferenced(number, title, isPullRequest):
            let kindWord = isPullRequest ? "pull request" : "issue"
            let text = title.isEmpty ? "\(who) referenced \(kindWord) #\(number)" : "\(who) referenced #\(number) \(title)"
            event(isPullRequest ? "arrow.triangle.pull" : "smallcircle.filled.circle", text, tint: isPullRequest ? .green : .secondary)
        case let .closed(reason):
            let look = IssueLook(.closed, reason: reason)
            let suffix = reason == .notPlanned ? " as not planned" : (reason == .duplicate ? " as duplicate" : "")
            event(look.symbol, "\(who) closed this\(suffix)", tint: look.color)
        case .reopened:
            event("smallcircle.filled.circle", "\(who) reopened this", tint: .green)
        }
    }

    private func event(_ symbol: String, _ title: String, tint: Color = .secondary) -> some View {
        IssueTimelineRow(actor: item.actor, title: title, date: item.date, last: last, symbol: symbol, tint: tint, compact: true) {
            EmptyView()
        }
    }
}

private struct IssueTimelineRow<Content: View>: View {
    var actor: String?
    var title: String
    var date: Date?
    var last: Bool
    var symbol: String? = nil
    var tint: Color = .secondary
    var compact = false
    @ViewBuilder var content: Content

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            VStack(spacing: 0) {
                PullRequestAvatar(login: actor, size: compact ? 20 : 26)
                    .frame(width: 26)
                if !last { Rectangle().fill(.quaternary).frame(width: 2).frame(maxHeight: .infinity) }
            }
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 5) {
                    if let symbol {
                        Image(systemName: symbol).foregroundStyle(tint).font(.caption).accessibilityHidden(true)
                    }
                    Text(title).font(compact ? .footnote : .subheadline.weight(.semibold))
                        .foregroundStyle(compact ? .secondary : .primary).lineLimit(compact ? 2 : 1)
                    Spacer(minLength: 4)
                    Text(PullRequestLink.age(date)).font(.caption).foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
                content
            }
            .padding(.bottom, last ? 0 : 6)
        }
    }
}
