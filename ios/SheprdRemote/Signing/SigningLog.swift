import Foundation

/// What this device was asked to sign and how each ended. It is the record
/// to trust: an agent could edit the one its computer keeps.
struct SigningLog: Codable, Equatable {
    enum Outcome: String, Codable { case denied, expired, signed, unsigned }

    struct Entry: Codable, Equatable, Identifiable {
        var id: String
        var date: Date
        var outcome: Outcome
        var subject: String
        var computer: String
        /// As the computer said.
        var repository: String?
    }

    static let limit = 1000
    /// Newest first.
    private(set) var entries: [Entry] = []

    private static var file: URL { URL.applicationSupportDirectory.appending(path: "signing-log.json") }

    static func load() -> SigningLog {
        (try? JSONDecoder().decode(SigningLog.self, from: Data(contentsOf: file))) ?? SigningLog()
    }

    mutating func add(_ entry: Entry) {
        guard !entries.contains(where: { $0.id == entry.id }) else { return }
        entries.insert(entry, at: 0)
        if entries.count > Self.limit { entries.removeLast(entries.count - Self.limit) }
        try? FileManager.default.createDirectory(at: URL.applicationSupportDirectory, withIntermediateDirectories: true)
        try? JSONEncoder().encode(self).write(to: Self.file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}
