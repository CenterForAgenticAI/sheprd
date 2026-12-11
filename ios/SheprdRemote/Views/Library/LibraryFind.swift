import SheprdRemoteCore
import SwiftUI

/// What Home's search shows before anything is typed: the Library's kinds,
/// then its latest pictures and links.
struct LibraryFind: View {
    @Environment(AppModel.self) private var model
    @Environment(\.windowRoutes) private var windowRoutes
    @Environment(\.routeOpener) private var opener
    @Environment(\.stackPush) private var stackPush
    @State private var media = LibraryFeed()
    @State private var links = LibraryFeed()
    @State private var opened: LibraryOpening?

    @ScaledMetric(relativeTo: .subheadline) private var cardWidth: CGFloat = 156

    private static let mediaShown = 12
    private static let linksShown = 5

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Tokens.Space.xxxl) {
                kinds
                if !media.entries.isEmpty { recentMedia }
                if !links.entries.isEmpty { recentLinks }
                if media.outdated {
                    Text("Your computers need a newer Sheprd to show their Library here.")
                        .font(.footnote).foregroundStyle(.secondary)
                } else if media.entries.isEmpty, links.entries.isEmpty, media.reading || links.reading {
                    ProgressView("Reading the Library…").frame(maxWidth: .infinity)
                } else {
                    LibraryNotes(feed: media)
                }
            }
            .padding(Tokens.Space.xl)
        }
        .background(Color(.systemGroupedBackground))
        .scrollDismissesKeyboard(.immediately)
        .opensLibrary($opened)
        .task(id: LibraryFeed.Computers(model.fleet)) {
            let (fleet, media, links) = (model.fleet, self.media, self.links)
            async let pictures: Void = media.load(LibraryQuery(kind: .media), fleet: fleet)
            async let addresses: Void = links.load(LibraryQuery(kind: .link), fleet: fleet)
            _ = await (pictures, addresses)
        }
    }

    private var kinds: some View {
        // Any page counts every kind, whichever it lists.
        let counts = media.counts ?? links.counts
        return LazyVGrid(
            columns: [GridItem(.flexible(), spacing: Tokens.Space.l), GridItem(.flexible(), spacing: Tokens.Space.l)],
            spacing: Tokens.Space.l
        ) {
            ForEach(LibraryKind.allCases) { kind in
                LibraryTile(kind: kind, count: counts?[kind]) { open(kind) }
            }
        }
    }

    private var recentMedia: some View {
        let shown = Array(media.entries.prefix(Self.mediaShown))
        return VStack(alignment: .leading, spacing: Tokens.Space.l) {
            header(String(localized: "Recent Media"), all: .media)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Tokens.Space.l) {
                    ForEach(shown) { entry in
                        Button { opened = LibraryOpening(entry: entry, among: shown) } label: {
                            LibraryCard(entry: entry, showsTime: false).frame(width: cardWidth)
                        }
                        .buttonStyle(.plain)
                        .libraryMenu(entry, opened: $opened)
                    }
                }
            }
            .scrollClipDisabled()
        }
    }

    private var recentLinks: some View {
        let shown = Array(links.entries.prefix(Self.linksShown))
        return VStack(alignment: .leading, spacing: Tokens.Space.l) {
            header(String(localized: "Recent Links"), all: .link)
            VStack(spacing: 0) {
                ForEach(shown) { entry in
                    LibraryRowButton(entry: entry, opened: $opened).padding(Tokens.Space.l)
                    if entry.id != shown.last?.id { Divider().padding(.leading, Tokens.Space.l) }
                }
            }
            .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.md))
        }
    }

    private func header(_ title: String, all kind: LibraryKind) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title).font(.title3.weight(.semibold)).accessibilityAddTraits(.isHeader)
            Spacer()
            Button("See All") { open(kind) }
                .frame(minHeight: Tokens.Size.tapTargetIOS)
                .accessibilityLabel("See all \(kind.title)")
        }
    }

    private func open(_ kind: LibraryKind) {
        LibraryNavigation.open(
            .library(LibraryQuery(kind: kind)), window: windowRoutes, opener: opener, stack: stackPush, model: model
        )
    }
}
