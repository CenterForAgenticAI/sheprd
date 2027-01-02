import Foundation
import SheprdRemoteCore

/// Only the workspace snapshots are needed for the first frame. Draft
/// markers and transcripts for background watches can follow independently.
struct FleetCache: Sendable {
    var drafted = Set<PaneKey>()
    var chats: [PaneKey: Cache.CachedChat] = [:]

    typealias ReadDetails = @Sendable (Cache, [PaneKey], Set<PaneKey>) async -> FleetCache

    @concurrent
    static func details(_ cache: Cache, _ unchecked: [PaneKey], _ missing: Set<PaneKey>) async -> Self {
        var result = Self()
        for key in unchecked {
            guard !Task.isCancelled else { return result }
            if cache.hasDraft(key.device, pane: key.pane) { result.drafted.insert(key) }
        }
        for key in missing {
            guard !Task.isCancelled else { return result }
            result.chats[key] = cache.chat(key.device, pane: key.pane)
        }
        return result
    }

    @concurrent
    static func homes(_ missing: [Fleet.Machine], in cache: Cache) async -> [UUID: Fleet.Machine] {
        var snapshots: [UUID: Fleet.Machine] = [:]
        for machine in missing {
            guard !Task.isCancelled else { break }
            snapshots[machine.pairingID] = .cached(machine.computer, in: cache)
        }
        return snapshots
    }
}
