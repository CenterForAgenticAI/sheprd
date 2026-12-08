import Foundation
import SheprdRemoteCore

/// Caches per-computer `NewOptions` (projects, installed agents, models,
/// thinking levels, modes) and last share-sheet picks inside the App Group so
/// the iOS Share Sheet opens instantly before live network refresh completes.
struct ShareOptionsCache: Codable, Sendable {
    struct Picks: Codable, Hashable, Sendable {
        var computerId: String = ""
        var projectPath: String = ""
        var agentId: String = "claude"
        var modelId: String = ""
        var thoughtId: String = ""
        var modeId: String = ""
        var autoAccept: Bool = false
    }

    /// Keyed by computer CA fingerprint string (`computer.fingerprint.rawValue`).
    var byComputer: [String: NewOptions] = [:]
    var picks: Picks = Picks()

    #if os(iOS)
    private static let suiteName = "group.so.pen.herdr.remote"

    private static var file: URL? {
        FileManager.default
            .containerURL(forSecurityApplicationGroupIdentifier: suiteName)?
            .appending(path: "share-options.json")
    }

    static func load() -> ShareOptionsCache {
        guard let file,
              let data = try? Data(contentsOf: file),
              let cache = try? JSONDecoder().decode(ShareOptionsCache.self, from: data)
        else { return ShareOptionsCache() }
        return cache
    }

    func save() {
        guard let file = Self.file,
              let data = try? JSONEncoder().encode(self)
        else { return }
        try? data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    static func recordOptions(_ options: NewOptions, forComputer fingerprint: String) {
        var cache = load()
        cache.byComputer[fingerprint] = options
        cache.save()
    }

    static func savePicks(_ picks: Picks) {
        var cache = load()
        cache.picks = picks
        cache.save()
    }
    #endif
}
