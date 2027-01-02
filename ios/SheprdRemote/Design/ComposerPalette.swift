import SheprdRemoteCore
import SwiftUI

struct ComposerPalette: View {
    typealias Tab = ComposerChoice.Tab
    enum Action {
        case photos, camera, paste, timer, context(DraftContext.Kind), pick(ComposerChoice)
    }

    let agent: String
    let choices: [ComposerChoice]
    let full: Bool
    let paste: Bool
    let context: Bool
    let busy: Bool
    /// Offers Suggestions, which only a chat has.
    var suggests = false
    /// Offers a time limit, which only some chats keep.
    var timer = false
    @Binding var tab: Tab
    var sendsImmediately: (ComposerChoice) -> Bool = { _ in false }
    let select: (Action) -> Void
    @State private var query = ""
    @State private var height = PresentationDetent.fraction(0.68)
    @FocusState private var searching: Bool

    /// The tab is remembered across composers, one of which has no Suggestions.
    private var shown: Tab { tab == .suggestions && !suggests ? .commands : tab }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: Tokens.Space.xl) {
                    if !searching {
                        HStack(alignment: .top, spacing: 0) {
                            quick("Photos", "photo.on.rectangle") { select(.photos) }.disabled(full)
                            if UIImagePickerController.isSourceTypeAvailable(.camera) {
                                quick("Camera", "camera") { select(.camera) }.disabled(full)
                            }
                            if context {
                                quick("Files", "folder") { select(.context(.file)) }
                                Menu {
                                    Button("Chat", systemImage: "bubble.left") { select(.context(.chat)) }
                                    Button("Pull request", systemImage: "number") { select(.context(.pr)) }
                                    Button("Terminal output", systemImage: "terminal") { select(.context(.terminal)) }
                                } label: { tile("Context", "square.3.layers.3d") }
                            }
                            if timer {
                                quick("Timer", "timer") { select(.timer) }.accessibilityHint("Stops the agent after a time you pick")
                            }
                        }
                        if paste {
                            Button("Paste Photo", systemImage: "doc.on.clipboard") { select(.paste) }.disabled(full)
                        }
                    }
                    Picker("Browse", selection: Binding { shown } set: { tab = $0 }) {
                        ForEach(Tab.allCases.filter { suggests || $0 != .suggestions }, id: \.self) { Text($0.rawValue).tag($0) }
                    }.pickerStyle(.segmented)
                    HStack {
                        Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                        TextField("Search \(shown.rawValue.lowercased())", text: $query)
                            .focused($searching).autocorrectionDisabled().textInputAutocapitalization(.never)
                        if !query.isEmpty {
                            Button("Clear", systemImage: "xmark.circle.fill") { query = "" }.labelStyle(.iconOnly)
                        }
                    }
                    .padding(.horizontal, Tokens.Space.xl)
                    .frame(minHeight: Tokens.Size.tapTargetIOS)
                    .background(.quaternary, in: .capsule)
                    results
                }
                .padding(.horizontal, Tokens.Space.xl).padding(.top, Tokens.Space.xxxl)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(Color(uiColor: .systemBackground))
            .onChange(of: searching) { if searching { height = .large } }
            .onChange(of: tab) { query = "" }
        }
        .presentationDetents([.fraction(0.68), .large], selection: $height)
        .presentationDragIndicator(.visible)
    }

    private var results: some View {
        let rows = choices.filter { $0.tab == shown && $0.matches(query, inline: false) }
        return LazyVStack(alignment: .leading, spacing: 0) {
            if shown != .suggestions || rows.isEmpty {
                HStack {
                    title(heading)
                    Spacer()
                    if shown == .shortcuts {
                        NavigationLink("Manage") { TextShortcutsView() }.frame(minHeight: Tokens.Size.tapTargetIOS)
                    }
                }
            }
            if rows.isEmpty {
                Text(!query.isEmpty ? "No results" : shown == .suggestions
                    ? "No suggestions in this chat yet" : "No \(shown.rawValue.lowercased()) available")
                    .foregroundStyle(.secondary).padding(.vertical)
            }
            if shown == .suggestions {
                group("Suggested now", rows.filter(\.current))
                group("Earlier in this chat", rows.filter { !$0.current })
            } else {
                list(rows)
            }
        }
    }

    private var heading: String {
        switch shown {
        case .commands: agent
        case .shortcuts: "Text shortcuts"
        case .skills: "Available to \(agent)"
        case .suggestions: "Suggested in this chat"
        }
    }

    private func title(_ text: String) -> some View {
        Text(text).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            .accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder
    private func group(_ name: String, _ rows: [ComposerChoice]) -> some View {
        if !rows.isEmpty {
            title(name).frame(minHeight: Tokens.Size.tapTargetIOS)
            list(rows)
        }
    }

    private func list(_ rows: [ComposerChoice]) -> some View {
        ForEach(rows) { row in
            PaletteRow(row: row, busy: busy, sends: sendsImmediately(row)) { select(.pick(row)) }
            Divider()
        }
    }

    private func quick(_ label: String, _ symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { tile(label, symbol) }.buttonStyle(.plain)
    }

    private func tile(_ label: String, _ symbol: String) -> some View {
        VStack(spacing: Tokens.Space.s) {
            Image(systemName: symbol).font(.title2)
                .frame(width: 60, height: 60).background(.quaternary, in: .circle)
            Text(label).font(.subheadline)
        }.foregroundStyle(.primary).frame(maxWidth: .infinity)
    }
}

private struct PaletteRow: View {
    let row: ComposerChoice
    let busy: Bool
    var sends = false
    let pick: () -> Void

    var body: some View {
        let waiting = busy && row.tab == .commands && !row.opensSession
        Button(action: pick) {
            HStack(spacing: Tokens.Space.l) {
                Image(systemName: symbol).foregroundStyle(Color.accentColor).frame(width: Tokens.Space.xxxl)
                VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                    Text(row.title).font(row.tab == .commands ? .body.monospaced().weight(.semibold) : .body.weight(.semibold))
                    if waiting || !row.detail.isEmpty {
                        Text(waiting ? row.queuedDetail : row.detail)
                            .font(.footnote).foregroundStyle(.secondary).lineLimit(2)
                    }
                }
                Spacer()
                Image(systemName: sends ? (row.runs ? "terminal" : "arrow.up") : row.opensSession ? "chevron.right" : "arrow.up.left")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            .padding(.vertical, Tokens.Space.m).frame(minHeight: Tokens.Size.tapTargetIOS)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint(!sends ? "" : row.runs ? "Runs this command immediately" : row.suggestion == nil
            ? "Sends this shortcut immediately" : "Sends this suggestion immediately")
        .accessibilityIdentifier("composerChoice." + row.id)
    }

    private var symbol: String {
        switch row.tab {
        case .skills: "puzzlepiece.extension"
        case .suggestions: "lightbulb"
        case .shortcuts: row.shortcut?.pinned == true ? "pin" : "bolt"
        case .commands:
            switch row.title {
            case "/review": "magnifyingglass"
            case "/compact": "arrow.down.right.and.arrow.up.left"
            case "/model": "cube"
            case "/status": "chart.bar.fill"
            default: "command"
            }
        }
    }
}

struct SlashResults: View {
    let choices: [ComposerChoice]
    let query: String
    let busy: Bool
    @State private var contentHeight: CGFloat = 240
    let browse: (ComposerChoice.Tab) -> Void
    let pick: (ComposerChoice) -> Void

    var body: some View {
        let matches = choices.filter { $0.matches(query, inline: true) }
        if !matches.isEmpty {
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(ComposerChoice.Tab.allCases, id: \.self) { tab in
                        let rows = matches.filter { $0.tab == tab }
                        if !rows.isEmpty {
                            HStack {
                                Text(tab.rawValue).foregroundStyle(.secondary)
                                Spacer()
                                Button("See All") { browse(tab) }
                            }.font(.subheadline.weight(.semibold)).frame(minHeight: Tokens.Size.tapTargetIOS)
                            ForEach(rows.prefix(2)) { row in
                                PaletteRow(row: row, busy: busy) { pick(row) }
                            }
                        }
                    }
                }
                .padding(.horizontal, Tokens.Space.xl)
                .onGeometryChange(for: CGFloat.self, of: { $0.size.height }) { contentHeight = $0 }
            }
            .frame(height: min(contentHeight, 240))
            .scrollBounceBehavior(.basedOnSize)
            .glassEffect(.regular, in: .rect(cornerRadius: Tokens.Radius.lg))
        }
    }
}
