import SwiftUI

extension EnvironmentValues {
    /// Whether a tab's own bar offers New Workspace; a phone's tabs float
    /// it above the tab bar instead (`NewWorkspaceButton`).
    @Entry var newWorkspaceInBar = true
    /// A phone's tabs end their bar with the avatar (`AccountToolbarItem`).
    @Entry var accountInBar = false
}
