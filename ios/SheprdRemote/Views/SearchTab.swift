import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// A phone's Search tab, apart at the bottom right as iOS puts it: one
/// search across every computer's workspaces, chats, messages, and
/// terminals, the Library, then the pull requests and issues the GitHub
/// tab reads. Before anything is typed it shows the Library. Its field
/// sits at the bottom, under the thumb.
struct SearchTab: View {
    @Environment(AppModel.self) private var model
    @Binding var path: NavigationPath
    @State private var query = ""

    var body: some View {
        let direct = GitHubDirect.shared
        Group {
            if query.isEmpty, model.hasComputers {
                // What the Library holds, by kind and newest first, until
                // there are words to find.
                LibraryFind()
            } else if query.isEmpty {
                ContentUnavailableView(
                    "Search", systemImage: "magnifyingglass",
                    description: Text("Workspaces, chats, messages, and terminals on your computers, then pull requests and issues.")
                )
            } else {
                SearchResults(
                    query: query,
                    workspacesAsRoutes: true,
                    gitHub: .init(openPullRequest: { path.append($0) }, openIssue: { path.append($0) })
                )
            }
        }
        .searchable(text: $query, prompt: "Chats, workspaces, pull requests, issues")
        .navigationTitle("Search")
        .navigationBarTitleDisplayMode(.inline)
        // Keeps the GitHub lists the results draw from fresh while in front.
        .gitHubRefresh(showsLists: true)
        .gitHubIssueRefresh()
        .navigationDestination(for: PullRequestRoute.self) { route in
            PullRequestDetailScreen(route: route, title: direct.title(for: route)).makesRoomForConnectionToast()
        }
        .navigationDestination(for: IssueRoute.self) { route in
            IssueDetailScreen(route: route, listed: direct.listedIssue(route)).makesRoomForConnectionToast()
        }
        .toolbar { AccountToolbarItem() }
        #if DEBUG
        // `-search TEXT` types into it, with `-tab search`.
        .task { if let text = UserDefaults.standard.string(forKey: "search") { query = text } }
        #endif
    }
}
