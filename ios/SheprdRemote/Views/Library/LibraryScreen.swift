import SheprdRemoteCore
import SwiftUI

/// Everything sent and received in the chats of every paired computer,
/// newest first and by day: pictures and pages on a grid, files and links
/// as rows. Opened from Home's search and from a workspace's attachments.
struct LibraryScreen: View {
    @Environment(AppModel.self) private var model
    @State private var query: LibraryQuery
    @State private var feed = LibraryFeed()
    @State private var searching = false
    @State private var opened: LibraryOpening?
    @State private var purging = false

    init(query: LibraryQuery) {
        _query = State(initialValue: query)
    }

    /// What a read depends on; a change in it reads again.
    private struct Load: Equatable {
        var query: LibraryQuery
        var computers: LibraryFeed.Computers
    }

    var body: some View {
        content
            .safeAreaBar(edge: .top) { kinds }
            .navigationTitle("Library")
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $query.words, isPresented: $searching, placement: .navigationBarDrawer(displayMode: .automatic),
                        prompt: "Search the Library")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Search", systemImage: "magnifyingglass") { searching = true }
                }
                ToolbarItem(placement: .topBarTrailing) { menu }
            }
            .background(Color(.systemGroupedBackground))
            .opensLibrary($opened)
            .task(id: Load(query: query, computers: LibraryFeed.Computers(model.fleet))) { await load() }
            .sheet(isPresented: $purging) {
                LibraryPurgeSheet {
                    Task { await feed.load(query, fleet: model.fleet, restart: true) }
                }
                .environment(model)
            }
    }

    private func load() async {
        // While words are typed, the next letter cancels this one's read.
        if feed.shows(query), feed.query.words != query.words {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
        }
        await feed.load(query, fleet: model.fleet)
    }

    /// What was read, while it answers what is now chosen: pictures of the
    /// kind left behind never show under the next one's name.
    private var entries: [LibraryEntry] { feed.shows(query) ? feed.entries : [] }

    private var onGrid: Bool { query.kind == .media || query.kind == .mockup }

    @ViewBuilder
    private var content: some View {
        let entries = entries
        if entries.isEmpty {
            empty.frame(maxWidth: .infinity, maxHeight: .infinity)
                .safeAreaInset(edge: .bottom) {
                    if feed.answered { LibraryNotes(feed: feed).padding(Tokens.Space.xl) }
                }
        } else if onGrid {
            grid(LibraryDay.group(entries), entries)
        } else {
            rows(LibraryDay.group(entries), entries)
        }
    }

    private var kinds: some View {
        Picker("Kind", selection: $query.kind) {
            Text("All").tag(LibraryKind?.none)
            ForEach(LibraryKind.allCases) { Text($0.title).tag(LibraryKind?.some($0)) }
        }
        .pickerStyle(.segmented)
        .padding(.horizontal, Tokens.Space.xl)
        .padding(.vertical, Tokens.Space.m)
    }

    // MARK: Lists

    private func grid(_ days: [LibraryDay], _ entries: [LibraryEntry]) -> some View {
        ScrollView {
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: 150, maximum: 260), spacing: Tokens.Space.l, alignment: .top)],
                alignment: .leading, spacing: Tokens.Space.xl
            ) {
                ForEach(days) { day in
                    Section {
                        ForEach(day.entries) { entry in
                            Button { opened = LibraryOpening(entry: entry, among: entries) } label: { LibraryCard(entry: entry) }
                                .buttonStyle(.plain)
                                .libraryMenu(entry, opened: $opened)
                        }
                    } header: {
                        Text(day.title()).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityAddTraits(.isHeader)
                    }
                }
            }
            .padding(.horizontal, Tokens.Space.xl)
            .padding(.top, Tokens.Space.m)
            LazyVStack(spacing: Tokens.Space.l) {
                tail
                LibraryNotes(feed: feed)
            }
            .padding(Tokens.Space.xl)
        }
        .refreshable { await feed.load(query, fleet: model.fleet) }
    }

    private func rows(_ days: [LibraryDay], _ entries: [LibraryEntry]) -> some View {
        List {
            ForEach(days) { day in
                Section {
                    ForEach(day.entries) { entry in
                        LibraryRowButton(entry: entry, among: entries, opened: $opened)
                    }
                } header: {
                    Text(day.title()).textCase(nil)
                }
            }
            Section {
                tail
                LibraryNotes(feed: feed)
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
        }
        .listStyle(.insetGrouped)
        .refreshable { await feed.load(query, fleet: model.fleet) }
    }

    /// Reads the next page when scrolled to.
    @ViewBuilder
    private var tail: some View {
        if let page = feed.nextPage {
            ProgressView().frame(maxWidth: .infinity)
                .id(page)
                .task(id: page) { await feed.loadMore(fleet: model.fleet) }
        }
    }

    @ViewBuilder
    private var empty: some View {
        if !feed.shows(query) || feed.reading {
            ProgressView("Reading the Library…")
        } else if let page = feed.nextPage {
            // The pages read held only kinds this version cannot show: the
            // ones it can may lie further back.
            ProgressView("Reading the Library…")
                .id(page)
                .task(id: page) { await feed.loadMore(fleet: model.fleet) }
        } else if feed.outdated {
            EmptyState(symbol: "arrow.down.circle", title: String(localized: "Update Sheprd"),
                       message: String(localized: "Your computers need a newer Sheprd to show their Library here."))
        } else if !feed.answered {
            EmptyState(
                symbol: "wifi.slash", title: String(localized: "Not Connected"),
                message: String(localized: "None of your computers can be reached. The Library shows once one is."),
                primary: SurfaceAction(label: String(localized: "Try Again")) {
                    model.fleet.networkChanged()
                    Task { await feed.load(query, fleet: model.fleet) }
                }
            )
        } else if !query.trimmedWords.isEmpty {
            ContentUnavailableView.search(text: query.trimmedWords)
        } else if query.isFiltered {
            EmptyState(
                symbol: "line.3.horizontal.decrease.circle", title: String(localized: "Nothing Matches"),
                message: String(localized: "Nothing in the Library matches the filter."),
                primary: SurfaceAction(label: String(localized: "Show Everything")) { clearFilters() }
            )
        } else {
            EmptyState(symbol: "photo.on.rectangle.angled", title: String(localized: "Nothing Here Yet"),
                       message: String(localized: "Pictures, pages, files, and links from your chats appear here."))
        }
    }

    // MARK: Menu

    private func clearFilters() {
        query.author = nil
        query.host = nil
        query.repository = nil
    }

    private var menu: some View {
        StableMenu(
            systemImage: query.isFiltered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle",
            accessibilityLabel: query.isFiltered ? String(localized: "Library options, filtered") : String(localized: "Library options"),
            entries: menuEntries
        )
    }

    private var menuEntries: [MenuEntry] {
        let query = $query
        var entries: [MenuEntry] = [
            .button(String(localized: "Show Everything"), systemImage: "xmark.circle", isDisabled: !self.query.isFiltered) { clearFilters() },
            .section(String(localized: "Sent By"), [
                .toggle(String(localized: "Me"), isOn: self.query.author == .user) { query.wrappedValue.author = $0 ? Author.user : nil },
                .toggle(String(localized: "Agents"), isOn: self.query.author == .agent) { query.wrappedValue.author = $0 ? Author.agent : nil },
            ]),
        ]
        if feed.hosts.count > 1 || self.query.host != nil {
            entries.append(.section(String(localized: "Computers"), feed.hosts.map { host in
                MenuEntry.toggle(host.label, isOn: self.query.host == host.id) { query.wrappedValue.host = $0 ? host.id : nil }
            }))
        }
        if !feed.repositories.isEmpty {
            entries.append(.submenu(String(localized: "Repositories"), systemImage: "folder", feed.repositories.map { name in
                MenuEntry.toggle(name, isOn: self.query.repository == name) { query.wrappedValue.repository = $0 ? name : nil }
            }))
        }
        entries.append(.section(nil, [
            .button(String(localized: "Purge Old Files…"), systemImage: "trash") { purging = true },
        ]))
        return entries
    }
}

/// Which computers the list leaves out, or shows only as last kept here.
struct LibraryNotes: View {
    @Environment(AppModel.self) private var model
    let feed: LibraryFeed

    var body: some View {
        let away = names { reach in
            switch reach {
            case .offline, .failed: true
            case .reading, .answered, .outdated: false
            }
        }
        let outdated = names { $0 == .outdated }
        if !away.isEmpty {
            note("wifi.slash", away.count == 1
                ? String(localized: "\(away[0]) can’t be reached. Only what this phone kept from it shows.")
                : String(localized: "\(away.formatted(.list(type: .and))) can’t be reached. Only what this phone kept from them shows."))
        }
        if !outdated.isEmpty {
            note("arrow.down.circle", outdated.count == 1
                ? String(localized: "\(outdated[0]) needs a newer Sheprd to show its Library.")
                : String(localized: "\(outdated.formatted(.list(type: .and))) need a newer Sheprd to show their Library."))
        }
    }

    private func names(_ matches: (LibraryFeed.Reach) -> Bool) -> [String] {
        model.shownComputers.filter { feed.reach[$0.device].map(matches) ?? false }.map { model.displayName($0) }
    }

    private func note(_ symbol: String, _ text: String) -> some View {
        Label(text, systemImage: symbol).font(.footnote).foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}
