import SheprdFleetLog
import SheprdRemoteCore
import SwiftUI

extension ChatTableController {
    /// The update `entry` is, on one line; a guest's words are never one.
    static func updateDigest(_ entry: Entry) -> UpdateDigest? {
        guard entry.guest == nil, case let .user(text, _) = entry.kind else { return nil }
        return AutomaticUpdate.of(text)?.digest
    }

    /// Whether the run of updates whose line is `line`, of the turn
    /// `turnId` starts, shows each of them.
    func openedRun(_ turnId: EntryId, _ line: UpdateLine) -> Binding<Bool> {
        Binding(
            get: { line.isOpen },
            set: { [weak self] value in
                guard let self else { return }
                if value {
                    openedRuns.insert(turnId)
                } else {
                    // It may have been opened by a turn that led it before.
                    openedRuns.removeAll()
                }
                follower.refresh()
            }
        )
    }

    /// How far row `id` is opened, resizing it as that changes.
    func opening(_ id: String) -> Binding<MessageOpening> {
        Binding(
            get: { [weak self] in self?.openings[id] ?? .closed },
            set: { [weak self] value in
                guard let self else { return }
                openings[id] = value
                cachedHeights.removeValue(forKey: id)
                hostedHeights.removeValue(forKey: id)
                follower.refresh()
            }
        )
    }
}
