import Foundation

/// The text shortcuts, ordered automatically with the most used first, and
/// when they were last edited: what this phone keeps, and the body and answer
/// of `GET`/`PUT /api/v2/shortcuts`. The latest edit wins, whole.
public struct TextShortcuts: Codable, Hashable, Sendable {
    /// The most shortcuts a computer keeps.
    public static let maxCount = 64

    public var shortcuts: [TextShortcut]
    /// Milliseconds since the Unix epoch; 0 for a list never edited.
    public var updatedMs: UInt64

    /// `shortcuts` within a computer's bounds: each tidied, none it would
    /// drop or whose id repeats, at most `maxCount` of them, stably ordered
    /// with the most used first.
    public init(bounding shortcuts: some Sequence<TextShortcut>, updatedMs: UInt64) {
        var kept: [TextShortcut] = []
        var ids: Set<String> = []
        for shortcut in shortcuts {
            guard kept.count < Self.maxCount else { break }
            guard let shortcut = shortcut.bounded, ids.insert(shortcut.id).inserted else { continue }
            kept.append(shortcut)
        }
        kept.sort { $0.uses > $1.uses }
        self.shortcuts = kept
        self.updatedMs = updatedMs
    }

    /// `shortcuts` after recording one use of the shortcut whose id is `id`:
    /// its use count rises by one and it moves ahead of shortcuts used no more
    /// often, so most-used shortcuts stay at the top and recent use breaks ties.
    /// Returns `nil` when no shortcut has `id`.
    public static func recordingUse(of id: String, in shortcuts: [TextShortcut]) -> [TextShortcut]? {
        guard let index = shortcuts.firstIndex(where: { $0.id == id }) else { return nil }
        var next = shortcuts
        var used = next.remove(at: index)
        let (incremented, overflow) = used.uses.addingReportingOverflow(1)
        used.uses = overflow ? .max : incremented
        let place = next.firstIndex { $0.uses <= used.uses } ?? next.endIndex
        next.insert(used, at: place)
        next.sort { $0.uses > $1.uses }
        return next
    }

    /// Whether `remote` holds the same shortcuts as `local` (or the same
    /// entries in the same order with `uses` stripped by an older daemon that
    /// does not keep use counts yet).
    public static func sameOrStrippedUses(_ remote: [TextShortcut], _ local: [TextShortcut]) -> Bool {
        if remote == local { return true }
        return remote.count == local.count
            && remote.allSatisfy { $0.uses == 0 }
            && zip(remote, local).allSatisfy { $0.id == $1.id && $0.title == $1.title && $0.text == $1.text }
    }

    enum CodingKeys: String, CodingKey {
        case shortcuts
        case updatedMs = "updated_ms"
    }

    /// Itself within bounds, as a computer's copy is kept.
    public var bounded: TextShortcuts { TextShortcuts(bounding: shortcuts, updatedMs: updatedMs) }

    /// What a new install starts with: never edited, so a list edited
    /// anywhere replaces it.
    public static let defaults = TextShortcuts(bounding: TextShortcut.defaults, updatedMs: 0)

    /// The saved list. `legacy` is a list saved before shortcuts synced,
    /// with no edit time: a non-empty one counts as edited at `now`, so it
    /// outlasts a computer that never had shortcuts but not a later edit
    /// anywhere. Unreadable data starts from the defaults rather than
    /// empty. A saved time too far ahead of `now` (`ShortcutSync.isPlausible`)
    /// counts as edited now, so later edits still win. `migrated` says the
    /// result is new and should be saved.
    public static func load(_ data: Data?, legacy: Data?, now: UInt64) -> (shortcuts: TextShortcuts, migrated: Bool) {
        if let data, var saved = try? JSONDecoder().decode(TextShortcuts.self, from: data) {
            guard ShortcutSync.isPlausible(saved.updatedMs, now: now) else {
                saved.updatedMs = now
                return (saved.bounded, true)
            }
            return (saved.bounded, false)
        }
        guard let legacy else { return (defaults, false) }
        guard let saved = try? JSONDecoder().decode([TextShortcut].self, from: legacy) else { return (defaults, true) }
        return (TextShortcuts(bounding: saved, updatedMs: saved.isEmpty ? 0 : now), true)
    }

    public func save() throws -> Data {
        try JSONEncoder().encode(self)
    }
}
