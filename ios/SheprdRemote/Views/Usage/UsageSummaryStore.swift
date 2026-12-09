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

    // MARK: All computers

    /// What the all-computers view shows: the sum of what was read, and how
    /// many of the computers asked for it counts.
    struct Combined {
        var summary: UsageSummary?
        var counted: Int
    }

    /// The all-computers summary of `range` over `devices`, from what was
    /// read so far: each computer's own machines, each machine once.
    func combined(_ range: UsageSummary.Range, devices: [String]) -> Combined {
        let wholes = wholeSummaries(range, devices: devices)
        let owners = UsageCombine.owners(wholes)
        var parts: [UsageSummary] = []
        for (device, summary) in wholes {
            switch UsageCombine.part(of: device, summary: summary, owners: owners) {
            case .whole:
                parts.append(summary)
            case .hosts(let hosts):
                parts += hosts.compactMap { entries[Key(device: device, range: range, host: $0)]?.summary }
            case .none:
                break
            }
        }
        return Combined(summary: UsageCombine.merge(parts), counted: wholes.count)
    }

    /// The computer that counts machine `host` in the all-computers view:
    /// its owner by tokens, else the first that lists it.
    func owner(of host: String, range: UsageSummary.Range, devices: [String]) -> String? {
        if let owner = UsageCombine.owners(wholeSummaries(range, devices: devices))[host] { return owner }
        return devices.first { machines[$0]?.contains { $0.id == host } == true }
    }

    /// Every machine of `devices`, each once, for the machine picker.
    func allMachines(of devices: [String]) -> [UsageMachine] {
        var seen = Set<String>()
        return devices.flatMap { machines[$0] ?? [] }.filter { seen.insert($0.id).inserted }
    }

    /// Whether any read the all-computers view waits on is under way.
    func combinedLoading(_ range: UsageSummary.Range, devices: [String]) -> Bool {
        entries.contains { $0.key.range == range && devices.contains($0.key.device) && $0.value.loading }
    }

    /// Reads what the all-computers view of `range` needs from `online`:
    /// each computer's whole summary, then, where computers share synced
    /// machines, each one's own machines alone. `force` reads even what is
    /// still fresh.
    func loadCombined(_ range: UsageSummary.Range, online: [String], model: AppModel, force: Bool) async {
        let wholes = online.map { Key(device: $0, range: range, host: nil) }
        await loadAll(wholes.filter { force || needsRead($0) }, model: model)
        let read = wholeSummaries(range, devices: online)
        let owners = UsageCombine.owners(read)
        let hostKeys = read.flatMap { device, summary -> [Key] in
            guard case .hosts(let hosts) = UsageCombine.part(of: device, summary: summary, owners: owners) else { return [] }
            return hosts.map { Key(device: device, range: range, host: $0) }
        }
        await loadAll(hostKeys.filter { force || needsRead($0) }, model: model)
    }

    private func loadAll(_ keys: [Key], model: AppModel) async {
        await withTaskGroup(of: Void.self) { group in
            for key in keys {
                group.addTask { await self.load(key, model: model) }
            }
        }
    }

    private func wholeSummaries(_ range: UsageSummary.Range, devices: [String]) -> [(device: String, summary: UsageSummary)] {
        devices.compactMap { device in
            entries[Key(device: device, range: range, host: nil)]?.summary.map { (device, $0) }
        }
    }
}
