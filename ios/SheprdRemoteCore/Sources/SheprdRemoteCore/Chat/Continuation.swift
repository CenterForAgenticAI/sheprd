import Foundation

/// Response actions belong to the summary that closed the turn. Steers can
/// add another user message while the same turn is still active.
public enum ResponsePoint: Identifiable, Equatable, Sendable {
    case userPrompt(id: EntryId)
    case response(id: EntryId, ended: UInt64)

    public var id: EntryId {
        switch self {
        case let .userPrompt(id), let .response(id, _): return id
        }
    }

    public var isPrompt: Bool {
        if case .userPrompt = self { return true }
        return false
    }

    public static func prompt(_ entry: Entry) -> Self? {
        guard case .user = entry.kind, entry.guest == nil else { return nil }
        return .userPrompt(id: entry.id)
    }

    public static func points(_ entries: [Entry]) -> [EntryId: Self] {
        var result: [EntryId: Self] = [:]
        var point: Self?
        for entry in entries.reversed() {
            switch entry.kind {
            case let .turn(summary):
                point = summary.end == .done ? summary.endedMs.map { Self.response(id: entry.id, ended: $0) } : nil
                result[entry.id] = point
            case .agent: result[entry.id] = point
            default: break
            }
        }
        return result
    }
}
