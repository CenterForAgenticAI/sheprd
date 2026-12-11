import SwiftUI

extension View {
    /// Tells the fleet this view shows `key` while it is on screen in a
    /// window in front, so alerts for it stay quiet (`AppModel.shows`).
    func readsPane(_ key: PaneKey) -> some View {
        modifier(ReadsPane(key: key))
    }
}

/// Each window has its own scene phase: a chat left open in a background
/// iPad window is not being read, and its alerts still show.
private struct ReadsPane: ViewModifier {
    let key: PaneKey
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var id = UUID()
    @State private var appeared = false

    func body(content: Content) -> some View {
        content
            .onAppear {
                appeared = true
                update()
            }
            .onDisappear {
                appeared = false
                update()
            }
            .onChange(of: scenePhase) { update() }
            // A view kept across a change of pane lets go of the old one.
            .onChange(of: key) { old, _ in
                model.fleet.reading(old, by: id, false)
                update()
            }
    }

    private func update() {
        model.fleet.reading(key, by: id, appeared && scenePhase == .active)
    }
}
