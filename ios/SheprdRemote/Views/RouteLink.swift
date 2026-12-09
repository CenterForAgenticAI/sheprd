import SwiftUI

/// Where a list's chats, terminals, and changes open when they do not push
/// onto its own stack: in the iPad's sidebar, the detail column beside it.
struct RouteOpener: Sendable {
    /// What the detail column shows, so its row reads as selected.
    let current: Route?
    let open: @MainActor @Sendable (Route) -> Void
}

extension EnvironmentValues {
    /// Set by the iPad's sidebar; `nil` pushes as on a phone.
    @Entry var routeOpener: RouteOpener?
}

/// A row that opens a route: pushed onto the stack, or, in the iPad's
/// sidebar, beside it, highlighted while it is the one shown.
struct RouteLink<Label: View>: View {
    @Environment(\.routeOpener) private var opener
    @Environment(\.openWindow) private var openWindow
    @Environment(\.supportsMultipleWindows) private var multipleWindows
    let route: Route
    let label: Label

    init(_ route: Route, @ViewBuilder label: () -> Label) {
        self.route = route
        self.label = label()
    }

    var body: some View {
        link.contextMenu {
            // As the sidebar's own rows offer, for a tab found by search.
            if multipleWindows, opener != nil {
                Button("Open in New Window", systemImage: "macwindow.badge.plus") { openWindow(value: route) }
            }
        }
    }

    @ViewBuilder
    private var link: some View {
        if let opener {
            Button { opener.open(route) } label: {
                HStack(spacing: 0) {
                    label
                    Spacer(minLength: 0)
                }
                .contentShape(.rect)
            }
            .tint(.primary)
            .listRowBackground(opener.current.map(route.opensSameTab) == true ? Color.accentColor.opacity(0.25) : nil)
        } else {
            NavigationLink(value: route) { label }
        }
    }
}

/// A row that pushes a screen onto the stack it is in, wherever that is.
/// On a phone or in a window of its own, the screen goes on the stack's
/// path as a route, so the chats and terminals it opens in turn, which push
/// routes too, stack above it: a screen pushed off the path would be
/// dropped by the next route pushed. In the iPad's sidebar, whose stack
/// holds workspaces alone and whose tabs open beside it, it is pushed as a
/// view.
struct StackLink<Label: View>: View {
    @Environment(\.routeOpener) private var opener
    let route: Route
    let label: Label

    init(_ route: Route, @ViewBuilder label: () -> Label) {
        self.route = route
        self.label = label()
    }

    var body: some View {
        if opener == nil {
            NavigationLink(value: route) { label }
        } else {
            NavigationLink { route.screen.makesRoomForConnectionToast() } label: { label }
        }
    }
}

/// Pushes a route onto the path of the stack a view is in, for what a UIKit
/// table or a button opens rather than a `NavigationLink`. A screen shown
/// with `navigationDestination(item:)` sits off the path, so the next route
/// pushed by value, a `RouteLink` on that very screen, would go on the path
/// beneath it and never show.
struct StackPush: Sendable {
    let push: @MainActor @Sendable (Route) -> Void
}

extension EnvironmentValues {
    /// Set by a tab's stack that keeps its path; `nil` where a screen
    /// still opens its own destination, as in the iPad's sidebar, whose
    /// tabs open beside it.
    @Entry var stackPush: StackPush?
}

extension View {
    /// Sets `stackPush` for the `NavigationStack` this is called on, onto
    /// its `path`: a route already on it is gone back to rather than
    /// pushed again, as `Route.navigate` does.
    func pushesRoutes(onto path: Binding<[Route]>) -> some View {
        environment(\.stackPush, StackPush { Route.navigate($0, in: &path.wrappedValue) })
    }
}
