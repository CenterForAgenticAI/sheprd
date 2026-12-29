import SheprdRemoteCore
import SwiftUI

/// The agents a chat's agent runs, as lines under its row: they are its
/// caller's to look after, so each says only what it does and how it goes.
/// One with a question is the exception, and shows it as any chat does.
extension HomeRowContent {
    /// The lines under `caller`, the ones past `AgentNesting.shown` folded
    /// into a last line unless `expanded`, then the workers with a question.
    static func workers(
        of caller: ChatItem, expanded: Bool, pullRequest: (Home.Workspace) -> Home.PullRequest?, now: Date, offline: Bool
    ) -> [HomeRowContent] {
        guard !caller.workers.isEmpty else { return [] }
        let lines = caller.workers.filter { $0.question == nil }
        let asking = caller.workers.filter { $0.question != nil }
        let folds = lines.count > AgentNesting.shown
        let shown = folds && !expanded ? Array(lines.prefix(AgentNesting.shown)) : lines
        var rows = shown.enumerated().map { index, item in
            worker(item, of: caller, continues: folds || index + 1 < shown.count, offline: offline)
        }
        if folds { rows.append(fold(caller, hidden: lines.count - shown.count)) }
        return rows + asking.map { make(.chat($0), grouped: false, pullRequest: pullRequest($0.workspace), now: now, offline: offline) }
    }

    private static func worker(_ item: ChatItem, of caller: ChatItem, continues: Bool, offline: Bool) -> HomeRowContent {
        let row = HomeRow.chat(item)
        let line = item.statusLine.worker
        var face = Face(title: RowText.title(of: item), unread: false, line: line, detail: "", offline: offline, markdown: true)
        face.nested = Nested(continues: continues)
        face.accessibility = [
            RowMarkdown.plain(face.title), line.spoken, String(localized: "Managed by \(RowMarkdown.plain(RowText.title(of: caller)))"),
        ].joined(separator: ", ")
        return HomeRowContent(
            id: row.id, face: face, status: row.status, route: .chat(item.key, title: item.chat.title), read: row.readTarget,
            favorite: row.favoriteTarget, close: .chat(item.key, title: item.chat.title), summarize: item.key, card: nil
        )
    }

    /// The line that shows the folded workers, or hides them again.
    private static func fold(_ caller: ChatItem, hidden: Int) -> HomeRowContent {
        let title = hidden > 0 ? String(localized: "\(hidden) more") : String(localized: "Show fewer")
        var face = Face(title: title, unread: false, detail: "")
        face.nested = Nested(continues: false)
        face.accessibility = hidden > 0 ? String(localized: "Show \(hidden) more agents") : String(localized: "Show fewer agents")
        return HomeRowContent(
            id: "workers/\(caller.id)", face: face, status: .unknown, route: nil, read: nil, favorite: nil, close: nil,
            summarize: nil, card: nil, folds: HomeRow.chat(caller).id
        )
    }
}
