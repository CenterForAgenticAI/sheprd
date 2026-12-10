import SwiftUI

/// Where a phone's tabs put New Workspace. Floating is the default; the
/// others stay for comparing them in the simulator (`-plusPlacement`).
enum NewWorkspacePlacement: String {
    /// A round glass button above the tab bar's trailing end.
    case floating
    /// The tab bar's detached slot, where a search tab would go.
    case tabBar
    /// The top bar's trailing end, as before.
    case toolbar

    static let key = "plusPlacement"
}

extension EnvironmentValues {
    /// Whether a tab's own bar offers New Workspace; a phone's tabs place
    /// it themselves.
    @Entry var newWorkspaceInBar = true
    /// A phone's tabs end their bar with the avatar (`AccountToolbarItem`).
    @Entry var accountInBar = false
}
