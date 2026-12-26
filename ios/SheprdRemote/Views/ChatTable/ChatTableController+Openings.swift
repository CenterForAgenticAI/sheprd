import SheprdFleetLog
import SwiftUI

extension ChatTableController {
    /// The update the prompt in row `id` is; a guest's words are never one.
    func automaticUpdate(_ id: String, _ text: String) -> AutomaticUpdate? {
        guestPromptRows.contains(id) ? nil : AutomaticUpdate.of(text)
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
