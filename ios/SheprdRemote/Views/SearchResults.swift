import SheprdRemoteCore
import SwiftUI

/// Workspaces, chats, and terminals across every computer, by name, the
/// messages in chats that contain the query, and what the Library finds, backed by UIKit `UITableView`.
struct SearchResults: View {
    @Environment(AppModel.self) private var model
    @Environment(\.routeOpener) private var opener
    @Environment(\.stackPush) private var stackPush
    let query: String
    /// Home's stack holds routes, while the Workspaces stacks hold
    /// workspace keys, so a workspace row pushes what its stack takes.
    var workspacesAsRoutes = false
    @State private var isEmpty = false
    @State private var openedRoute: Route?
    @State private var openedWorkspace: WorkspaceKey?
    @State private var openedItem: LibraryOpening?

    var body: some View {
        SearchResultsTable(
            model: model,
            query: query,
            actions: SearchResultsController.Actions(
                openWorkspace: { key in
                    if workspacesAsRoutes || stackPush != nil {
                        open(.workspace(key))
                    } else {
                        openedWorkspace = key
                    }
                },
                openRoute: open,
                openLibrary: { openedItem = $0 }
            ),
            onEmptyChanged: { isEmpty = $0 }
        )
        .equatable()
        .ignoresSafeArea()
        .opensLibrary($openedItem)
        .navigationDestination(item: $openedRoute) { $0.screen }
        .navigationDestination(item: $openedWorkspace) { WorkspaceScreen(key: $0).makesRoomForConnectionToast().offStackPath() }
        .overlay {
            if isEmpty { ContentUnavailableView.search(text: query) }
        }
    }

    private func open(_ route: Route) {
        if let opener {
            opener.open(route)
        } else if let stackPush {
            stackPush.push(route)
        } else {
            openedRoute = route
        }
    }
}

private struct SearchResultsTable: UIViewControllerRepresentable, Equatable {
    let model: AppModel
    let query: String
    let actions: SearchResultsController.Actions
    let onEmptyChanged: (Bool) -> Void

    nonisolated static func == (lhs: SearchResultsTable, rhs: SearchResultsTable) -> Bool {
        lhs.query == rhs.query
    }

    func makeUIViewController(context: Context) -> SearchResultsController {
        let controller = SearchResultsController(model: model)
        controller.actions = actions
        controller.onEmptyChanged = onEmptyChanged
        controller.setQuery(query)
        controller.loadViewIfNeeded()
        return controller
    }

    func updateUIViewController(_ controller: SearchResultsController, context: Context) {
        controller.actions = actions
        controller.onEmptyChanged = onEmptyChanged
        controller.setQuery(query)
    }
}
