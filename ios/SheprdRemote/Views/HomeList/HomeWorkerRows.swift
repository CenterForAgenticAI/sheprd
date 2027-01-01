import SheprdRemoteCore
import SwiftUI

/// The agents a chat's agent runs, as lines under its row: they are its
/// caller's to look after, so each says only what it does and how it goes.
/// One with a question is the exception, and shows it as any chat does.
extension HomeRowContent {
    /// Keep live work visible. Only reports fold, with the latest report's time on the disclosure.
    static func workers(
        of caller: ChatItem, expanded: Bool, pullRequest: (Home.Workspace) -> Home.PullRequest?, now: Date, offline: Bool
    ) -> [HomeRowContent] {
        guard !caller.workers.isEmpty else { return [] }
        var live: [ChatItem] = []
        var reported: [ChatItem] = []
        var asking: [ChatItem] = []
        for item in caller.workers {
            if item.question != nil {
                asking.append(item)
            } else if item.statusLine.worker.glyph == .reported {
                reported.append(item)
            } else {
                live.append(item)
            }
        }
        var rows: [HomeRowContent] = []
        func appendLines(_ items: [ChatItem]) {
            for (index, item) in items.enumerated() {
                let nested = Nested(first: index == 0, continues: index + 1 < items.count)
                rows.append(worker(item, of: caller, nested: nested, offline: offline))
            }
        }
        appendLines(live)
        if let latest = reported.max(by: { ($0.lastAnswer ?? .distantPast) < ($1.lastAnswer ?? .distantPast) }) {
            rows.append(fold(caller, count: reported.count, latest: latest.statusLine.worker, expanded: expanded))
            if expanded { appendLines(reported) }
        }
        return rows + asking.map { make(.chat($0), grouped: false, pullRequest: pullRequest($0.workspace), now: now, offline: offline) }
    }

    private static func worker(_ item: ChatItem, of caller: ChatItem, nested: Nested, offline: Bool) -> HomeRowContent {
        let row = HomeRow.chat(item)
        let line = item.statusLine.worker
        var face = Face(title: RowText.title(of: item), unread: false, line: line, detail: "", offline: offline, markdown: true)
        face.nested = nested
        face.accessibility = [
            RowMarkdown.plain(face.title), line.spoken, String(localized: "Managed by \(RowMarkdown.plain(RowText.title(of: caller)))"),
        ].joined(separator: ", ")
        return HomeRowContent(
            id: row.id, face: face, status: row.status, route: .chat(item.key, title: item.chat.title), read: row.readTarget,
            favorite: row.favoriteTarget, close: .chat(item.key, title: item.chat.title), chatSelection: item.linkSelection, card: nil
        )
    }

    private static func fold(_ caller: ChatItem, count: Int, latest: ChatStatusLine, expanded: Bool) -> HomeRowContent {
        let title = count == 1 ? String(localized: "1 subagent") : String(localized: "\(count) subagents")
        var face = Face(title: title, unread: false, line: latest, detail: "")
        face.nested = Nested(first: true, continues: false, expanded: expanded)
        let state = expanded ? String(localized: "Expanded") : String(localized: "Collapsed")
        face.accessibility = [title, latest.spoken, state].joined(separator: ", ")
        return HomeRowContent(
            id: "workers/\(caller.id)", face: face, status: .unknown, route: nil, read: nil, favorite: nil, close: nil,
            chatSelection: nil, card: nil, folds: HomeRow.chat(caller).id
        )
    }
}
