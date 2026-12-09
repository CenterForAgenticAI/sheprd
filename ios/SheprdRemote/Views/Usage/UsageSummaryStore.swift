import Foundation
import SheprdRemoteCore

/// Token usage summaries read from each computer, kept per computer, range,
/// and machine so a range picked again shows at once and the Usage screen
/// keeps what it read while it reads again.
@MainActor
@Observable
final class UsageSummaryStore {
    static let shared = UsageSummaryStore()

    struct Key: Hashable {
        var device: String
        var range: UsageSummary.Range
        /// One machine's host id, nil for all of them.
        var host: String?
    }

    struct Entry {
        var summary: UsageSummary?
        var error: String?
        var loading = false
        /// When the last read of it finished, successful or not.
        var readAt: Date?
    }

    /// How long a summary read stays current before the screen reads it
    /// again on its own.
    static let freshFor: TimeInterval = 60

    /// Whether `key` needs reading: never read, failed, or read more than
    /// `freshFor` ago.
    func needsRead(_ key: Key, at now: Date = .now) -> Bool {
        guard let entry = entries[key] else { return true }
        if entry.loading { return false }
        guard entry.summary != nil, entry.error == nil, let readAt = entry.readAt else { return true }
        return now.timeIntervalSince(readAt) >= Self.freshFor
    }

    private(set) var entries: [Key: Entry] = [:]
    /// Computers whose Sheprd has no usage summary yet (they answer 404).
    private(set) var tooOld: Set<String> = []
    /// Each computer's machines, from its last summary of all of them, so
    /// the machine picker keeps them while one is picked.
    private(set) var machines: [String: [UsageMachine]] = [:]

    /// Reads `key` unless a read of it is already under way. Marks it
    /// loading at once so the screen can show progress before any answer.
    func load(_ key: Key, model: AppModel) async {
        guard entries[key]?.loading != true else { return }
        entries[key, default: Entry()].loading = true
        let offsetMinutes = TimeZone.current.secondsFromGMT() / 60
        var entry = entries[key] ?? Entry()
        entry.loading = false
        if DemoFleet.owns(key.device) {
            entry.summary = DemoData.usageSummary(
                of: key.device, range: key.range, host: key.host, offsetMinutes: offsetMinutes
            )
            entry.error = nil
        } else {
            do {
                entry.summary = try await model.fleet.call(key.device) { client, token in
                    try await client.usageSummary(key.range, offsetMinutes: offsetMinutes, host: key.host, bearer: token)
                }
                entry.error = nil
                tooOld.remove(key.device)
            } catch RemoteError.status(404, _) {
                tooOld.insert(key.device)
            } catch is CancellationError {
                // The screen moved on; what was read stands.
            } catch let error as URLError where error.code == .cancelled {
                // The same, from the URL session.
            } catch {
                entry.error = error.localizedDescription
            }
        }
        if key.host == nil, let summary = entry.summary {
            machines[key.device] = summary.machines
        }
        entry.readAt = .now
        entries[key] = entry
    }
}
