import Foundation
import SheprdRemoteCore

/// You summaries read from each computer, kept per computer and range so a
/// range picked again shows at once and the You page keeps what it read
/// while it reads again.
@MainActor
@Observable
final class YouSummaryStore {
    static let shared = YouSummaryStore()

    struct Key: Hashable {
        var device: String
        var range: YouSummary.Range
    }

    struct Entry {
        var summary: YouSummary?
        var error: String?
        var loading = false
        /// When the last read of it finished, successful or not.
        var readAt: Date?
    }

    /// How long a summary read stays current before the page reads it again
    /// on its own.
    static let freshFor: TimeInterval = 60

    private(set) var entries: [Key: Entry] = [:]
    /// Computers whose Sheprd has no You page yet (they answer 404).
    private(set) var tooOld: Set<String> = []

    /// Whether `key` needs reading: never read, failed, or read more than
    /// `freshFor` ago.
    func needsRead(_ key: Key, at now: Date = .now) -> Bool {
        guard let entry = entries[key] else { return true }
        if entry.loading { return false }
        guard entry.summary != nil, entry.error == nil, let readAt = entry.readAt else { return true }
        return now.timeIntervalSince(readAt) >= Self.freshFor
    }

    /// Reads `key` unless a read of it is already under way. Marks it
    /// loading at once so the page can show progress before any answer.
    func load(_ key: Key, model: AppModel) async {
        guard entries[key]?.loading != true else { return }
        entries[key, default: Entry()].loading = true
        let offsetMinutes = TimeZone.current.secondsFromGMT() / 60
        var entry = entries[key] ?? Entry()
        entry.loading = false
        if DemoFleet.owns(key.device) {
            entry.summary = DemoData.youSummary(of: key.device, range: key.range, offsetMinutes: offsetMinutes)
            entry.error = nil
        } else {
            do {
                entry.summary = try await model.fleet.call(key.device) { client, token in
                    try await client.youSummary(key.range, offsetMinutes: offsetMinutes, bearer: token)
                }
                entry.error = nil
                tooOld.remove(key.device)
            } catch RemoteError.status(404, _) {
                tooOld.insert(key.device)
            } catch is CancellationError {
                // The page moved on; what was read stands.
            } catch let error as URLError where error.code == .cancelled {
                // The same, from the URL session.
            } catch {
                entry.error = error.localizedDescription
            }
        }
        entry.readAt = .now
        entries[key] = entry
    }
}
