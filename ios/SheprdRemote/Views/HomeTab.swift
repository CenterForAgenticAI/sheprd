import SheprdRemoteCore
import SwiftUI

/// Home B: every agent in the order the person chose, a question answered
/// in place, with the Workspaces tab's search above it.
struct HomeTab: View {
    @Environment(AppModel.self) private var model
    @Environment(WindowState.self) private var window: WindowState?
    @AppStorage(HomeRow.sortKey) private var sort = AgentSort.priority
    @Binding var pairing: Bool
    @State private var query = ""
    /// The search field is in use, with or without words in it.
    @State private var searching = false
    /// Lists only agents with a reply no one read.
    @AppStorage("homeUnreadOnly") private var unreadOnly = false
    /// What the list shows, as the toolbar needs it, changed only when it
    /// does: reading the model here would update this view, and every view
    /// in the window with it, on each of the computers' reports.
    @State private var summary = HomeSummary()

    var body: some View {
        let unread = summary.unread
        Group {
            // With no search field, a search left from before the last
            // computer went must not hide the offer to pair.
            if query.isEmpty, searching, model.hasComputers {
                LibraryFind()
            } else if query.isEmpty || !model.hasComputers {
                chats
            } else {
                SearchResults(query: query, workspacesAsRoutes: true)
            }
        }
        .searchable($query, presented: $searching, when: model.hasComputers)
        .onChange(of: model.hasComputers) { _, has in
            if !has {
                query = ""
                searching = false
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { window?.home = true }
        .onDisappear { window?.home = false }
        #if DEBUG
        .task {
            if let text = UserDefaults.standard.string(forKey: "homeSearch") { query = text }
            if UserDefaults.standard.bool(forKey: "homeSearching") { searching = true }
        }
        #endif
        .toolbar { if model.hasComputers { toolbar(summary.sectionKeys, unread: unread) } }
    }

    @ToolbarContentBuilder
    private func toolbar(_ shown: [String], unread: [PaneKey]) -> some ToolbarContent {
        // Folding every section is in the sort menu, so the bar keeps room
        // for the avatar even at large text sizes.
        ToolbarItem(placement: .topBarLeading) {
            AgentSortMenu(sort: $sort, folding: query.isEmpty && shown.count > 1 ? AgentSortMenu.Folding(
                folded: model.collapsed.home.allCollapsed(shown),
                toggle: { withAnimation(.snappy) { model.collapsed.home.toggleAll(shown) } }
            ) : nil)
        }
        ToolbarItem(placement: .topBarLeading) { AgentFilterMenu() }
        if query.isEmpty, !unread.isEmpty || unreadOnly {
            ToolbarItem(placement: .topBarLeading) {
                UnreadMenu(unread: unread, only: $unreadOnly)
            }
        }
        ToolbarItem(placement: .topBarTrailing) {
            Button("Talk to Sheprd", systemImage: "waveform") { model.talk() }
                .disabled(!summary.hasMachines)
        }
        // New Workspace comes from `RootView`.
        AccountToolbarItem()
    }

    /// Home's sections in `sort`'s order, with the unread agents' panes
    /// among them, which the toolbar counts.
    static func sections(_ model: AppModel, sort: AgentSort, unreadOnly: Bool) -> ([AgentSort.Section<HomeRow>], [PaneKey]) {
        let listed = model.agentListFilter()
        let chats = model.fleet.chatItems.filter { listed($0.computer, $0.workspace) }
        let agents = model.fleet.agentTerminals.filter { listed($0.computer, $0.workspace) }
        let unread = (chats.map(HomeRow.chat) + agents.map(HomeRow.agent))
            .compactMap(\.readTarget).filter(\.unread).map(\.key)
        let sections = HomeRow.sections(
            sort,
            chats: unreadOnly ? chats.filter(\.unread) : chats,
            agents: unreadOnly ? agents.filter(\.unread) : agents
        )
        return (sections, unread)
    }

    private var chats: some View {
        let model = model
        let sort = sort
        let unreadOnly = unreadOnly
        // The list reads the sections itself as the model changes, not
        // through this view (`HomeListController`).
        return ChatList(
            feed: HomeListFeed(sort: sort, summary: summary) { Self.sections(model, sort: sort, unreadOnly: unreadOnly) },
            shows: "\(sort.rawValue)/\(unreadOnly)"
        )
        .equatable()
            .nearbyBanner()
            .fleetOffer()
            .demoOffer(pairing: $pairing)
            .overlay {
                // Unpaired computers' cards fill Home instead.
                if !model.shownComputers.isEmpty, summary.listsNothing {
                    ContentUnavailableView("No chats", systemImage: "bubble.left.and.text.bubble.right",
                                           description: Text("Chats and agents running in Sheprd on your computers appear here."))
                }
            }
    }
}
