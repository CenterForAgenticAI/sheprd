import SheprdRemoteCore
import SwiftUI
import UIKit

/// One of the Library's kinds on a tile: its glyph, name, and how many
/// there are, when that is known.
struct LibraryTile: View {
    let kind: LibraryKind
    var count: Int?
    let action: () -> Void

    @ScaledMetric(relativeTo: .headline) private var glyph = Tokens.Icon.lg

    var body: some View {
        Button(action: action) {
            HStack(spacing: Tokens.Space.l) {
                Image(systemName: kind.symbol)
                    .resizable().scaledToFit().fontWeight(.medium)
                    .foregroundStyle(.tint)
                    .frame(width: glyph, height: glyph)
                VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                    Text(kind.title).font(.headline).foregroundStyle(.primary)
                    if let count {
                        Text(count, format: .number).font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(Tokens.Space.xl)
            .frame(maxWidth: .infinity, minHeight: 72, alignment: .leading)
            .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.md))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(kind.title)
        .accessibilityValue(count.map { String($0) } ?? "")
        .accessibilityAddTraits(.isButton)
    }
}

/// A picture or page in the Library's grid or a strip: its preview over its
/// caption and where it came from.
struct LibraryCard: View {
    let entry: LibraryEntry
    /// Off in a list that is not grouped by day, where a time says little.
    var showsTime = true

    var body: some View {
        let item = entry.item
        VStack(alignment: .leading, spacing: Tokens.Space.xs) {
            LibraryPreview(entry: entry, glyph: Tokens.Icon.xl)
                .aspectRatio(1.12, contentMode: .fit)
                .clipShape(.rect(cornerRadius: Tokens.Radius.sm))
            Text(item.label).font(.subheadline).foregroundStyle(.primary)
                .lineLimit(2).multilineTextAlignment(.leading)
            HStack(spacing: Tokens.Space.s) {
                AgentIcon(agent: item.agent, size: Tokens.Size.agentIconSmall)
                Group {
                    if showsTime {
                        Text("\(item.host.label) · \(item.date, format: .dateTime.hour().minute())")
                    } else {
                        Text(item.host.label)
                    }
                }
                .font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(LibraryWords.spoken(item))
    }
}

/// Anything the Library lists, as a row: its preview or tile, its name, its
/// address or details, the chat it came from, and when.
struct LibraryRow: View {
    let entry: LibraryEntry

    @ScaledMetric(relativeTo: .body) private var side: CGFloat = 44

    var body: some View {
        let item = entry.item
        HStack(spacing: Tokens.Space.l) {
            LibraryPreview(entry: entry, glyph: Tokens.Icon.md)
                .frame(width: side, height: side)
                .clipShape(.rect(cornerRadius: side * Tokens.Ratio.tileRadius))
            VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                Text(item.label).font(.body.weight(.semibold)).foregroundStyle(.primary).lineLimit(2)
                if let line = LibraryWords.detail(item) {
                    Text(line).font(.subheadline).lineLimit(1)
                        .foregroundStyle(item.kind == .link ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                }
                HStack(spacing: Tokens.Space.s) {
                    AgentIcon(agent: item.agent, size: Tokens.Size.agentIconSmall)
                    Text(LibraryWords.source(item)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Text(item.date, format: .dateTime.hour().minute())
                .font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
        }
        .contentShape(.rect)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(LibraryWords.spoken(item))
    }
}

/// An item's preview, or its glyph on a plain tile while it loads and for
/// what has none, such as a page, a file, or a link.
struct LibraryPreview: View {
    @Environment(AppModel.self) private var model
    let entry: LibraryEntry
    let glyph: CGFloat
    @State private var loaded: UIImage?

    var body: some View {
        let item = entry.item
        let image = loaded ?? LibraryPreviews.shared.known(entry.id)
        Rectangle().fill(.fill.secondary)
            .overlay {
                if image == nil {
                    if item.kind == .file, let badge = item.badge {
                        Text(badge).font(.caption2.weight(.bold)).foregroundStyle(.primary).minimumScaleFactor(0.7)
                            .padding(Tokens.Space.xxs)
                    } else {
                        Image(systemName: item.isVideo ? "play.rectangle" : item.kind.symbol)
                            .font(.system(size: glyph, weight: .medium)).foregroundStyle(.primary)
                    }
                }
            }
            .overlay(alignment: .top) {
                if let image { Image(uiImage: image).resizable().scaledToFill() }
            }
            .overlay {
                if item.isVideo, image != nil {
                    Image(systemName: "play.circle.fill").font(.system(size: glyph))
                        .symbolRenderingMode(.palette).foregroundStyle(.white, .black.opacity(0.5))
                }
            }
            .clipped()
            .task(id: entry.id) {
                loaded = LibraryPreviews.shared.known(entry.id)
                guard loaded == nil, item.hasThumb else { return }
                loaded = await LibraryPreviews.shared.image(entry, fleet: model.fleet)
            }
            .accessibilityHidden(true)
    }
}

/// What the Library's rows and viewer say of an item.
enum LibraryWords {
    /// A link's address, a purged file's state, or the caption's details.
    static func detail(_ item: LibrarySentItem) -> String? {
        if item.kind == .link {
            // Its name already says the address when nothing else names it.
            return item.address == item.label ? nil : item.address
        }
        if !item.kept { return String(localized: "File purged") }
        if let detail = item.detail, !detail.isEmpty { return detail }
        let size = item.size.map { $0.formatted(.byteCount(style: .file)) }
        guard item.kind == .mockup else { return size }
        return size.map { String(localized: "Live page, \($0)") } ?? String(localized: "Live page")
    }

    /// The chat it was sent in, and where.
    static func source(_ item: LibrarySentItem) -> String {
        [item.author == .user ? String(localized: "You") : nil, item.chat.isEmpty ? nil : item.chat, item.host.label]
            .compactMap { $0 }.joined(separator: " · ")
    }

    static func spoken(_ item: LibrarySentItem) -> String {
        [item.label, detail(item), source(item), item.date.formatted(date: .abbreviated, time: .shortened)]
            .compactMap { $0 }.joined(separator: ", ")
    }
}
