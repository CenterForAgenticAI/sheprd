import Foundation

/// Which chats list under the chat whose agent runs them, by the rules of
/// Android's `AgentNesting`.
public enum AgentNesting {
    /// The pane each managed chat of `rows` lists under. The rows are one
    /// computer's, those a list shows: a chat whose caller is not among them
    /// keeps its own row, as does a starred one. A worker's own workers list
    /// beside it, under the chat that began it all.
    public static func callers(of rows: [Home.ChatRow]) -> [String: String] {
        guard rows.contains(where: isNested) else { return [:] }
        let targets = Dictionary(
            rows.compactMap { row in row.labelTarget.flatMap { $0.isEmpty ? nil : ($0, row) } }, uniquingKeysWith: { first, _ in first }
        )
        var callers: [String: String] = [:]
        for row in rows where isNested(row) {
            var top = row
            var seen: Set<String> = [row.pane]
            while isNested(top), let parent = (top.creator ?? top.coordinator).flatMap({ targets[$0] }) {
                guard seen.insert(parent.pane).inserted else {
                    // Chats that name each other have no first one.
                    top = row
                    break
                }
                top = parent
            }
            if top.pane != row.pane { callers[row.pane] = top.pane }
        }
        return callers
    }

    private static func isNested(_ row: Home.ChatRow) -> Bool { row.managed == true && row.favorite != true }

    /// The most workers listed under their caller before the rest fold
    /// into a line of their own.
    public static let shown = 3
}
