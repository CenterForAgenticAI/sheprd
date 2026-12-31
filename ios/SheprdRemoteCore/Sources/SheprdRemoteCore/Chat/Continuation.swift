import Foundation

/// Response actions belong to the summary that closed the turn. Steers can
/// add another user message while the same turn is still active.
public struct ResponsePoint: Identifiable, Equatable, Sendable {
    public let id: EntryId
    /// Only completed responses carry an end timestamp. A prompt points
    /// directly to its own entry, even if the turn has no response yet.
    public let ended: UInt64?
    public var isPrompt: Bool { ended == nil }

    public static func prompt(_ entry: Entry) -> Self? {
        guard case .user = entry.kind, entry.guest == nil else { return nil }
        return Self(id: entry.id, ended: nil)
    }

    public static func points(_ entries: [Entry]) -> [EntryId: Self] {
        var result: [EntryId: Self] = [:]
        var point: Self?
        for entry in entries.reversed() {
            switch entry.kind {
            case let .turn(summary):
                point = summary.end == .done ? summary.endedMs.map { Self(id: entry.id, ended: $0) } : nil
                result[entry.id] = point
            case .agent: result[entry.id] = point
            default: break
            }
        }
        return result
    }
}
