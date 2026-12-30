import SheprdRemoteCore
import SwiftUI

/// The tags in use and the computers, as a filter in the Workspaces
/// toolbar: a menu showing only the computers with a tag, or only one
/// computer, and all of them again. Computers appear once two could be
/// chosen. While one is chosen the button names it, a tag in its color, so
/// the list says why it is shorter without a row of its own above it. The
/// agent lists offer the same choices in their filter menu
/// (`AgentFilterMenu`).
///
/// It reads the computers here and hands the menu only their names: they
/// change with their status, and a menu drawn again while open jumps back
/// to its top.
struct TagFilterMenu: View {
    let showAttention: () -> Void
    @Environment(AppModel.self) private var model

    var body: some View {
        let computers = model.shownComputers
        let tag = ComputerTags.active(model.tagFilter.tag, among: computers)
        let device = ComputerTags.active(device: model.tagFilter.device, tag: tag, among: computers)
        TagFilterMenuContent(choices: TagFilterChoices(
            tags: ComputerTags.all(in: computers),
            tag: tag,
            hosts: computers.filter { $0.matches(tag: tag) }.map { .init(device: $0.device, name: model.displayName($0)) },
            device: device,
            chosen: computers.first { $0.device == device }.map { model.displayName($0) }
        ), showAttention: showAttention)
        .equatable()
    }
}

/// What the computer filter offers and has chosen, by name.
private struct TagFilterChoices: Equatable {
    struct Host: Equatable {
        var device: String
        var name: String
    }

    var tags: [String]
    var tag: String?
    var hosts: [Host]
    var device: String?
    /// The name of the computer chosen.
    var chosen: String?
}

/// The computer filter's menu, drawn again only when its choices change. It
/// reads the model only when one is picked.
private struct TagFilterMenuContent: View, Equatable {
    @Environment(AppModel.self) private var model
    let choices: TagFilterChoices
    let showAttention: () -> Void

    nonisolated static func == (a: Self, b: Self) -> Bool { a.choices == b.choices }

    var body: some View {
        let active = choices.tag
        let chosen = choices.chosen
        Menu {
            Button("Needs you", systemImage: "bell.badge", action: showAttention)
            Divider()
            Picker("Show", selection: Binding(
                get: { active },
                set: { tag in withAnimation(.snappy) { model.tagFilter.choose(tag: tag, among: model.shownComputers) } }
            )) {
                Label("All Computers", systemImage: "desktopcomputer").tag(String?.none)
                ForEach(choices.tags, id: \.self) { tag in
                    Label(tag, systemImage: "tag").tag(Optional(tag))
                }
            }
            .pickerStyle(.inline)
            if choices.hosts.count > 1 {
                Section("Computers") {
                    ForEach(choices.hosts, id: \.device) { host in
                        Toggle(host.name, isOn: Binding(
                            get: { host.device == choices.device },
                            set: { on in withAnimation(.snappy) { model.tagFilter.device = on ? host.device : nil } }
                        ))
                    }
                }
            }
        } label: {
            if let name = chosen ?? active {
                // Plain views, as a toolbar shows a `Label` as its icon alone.
                let color = chosen == nil ? RepositoryAvatar.tint(name.lowercased()) : Color.accentColor
                HStack(spacing: 5) {
                    Image(systemName: "line.3.horizontal.decrease")
                    Text(name).lineLimit(1)
                }
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(color)
                .padding(.horizontal, 4)
            } else {
                Label("Filter Workspaces", systemImage: "line.3.horizontal.decrease")
            }
        }
        .accessibilityLabel(chosen.map { "Showing only \($0)" } ?? active.map { "Showing \($0) computers" } ?? "Filter Workspaces")
    }
}

/// A computer's tags on its page: a tap on one removes it, and a new one is
/// typed or picked from those in use.
struct ComputerTagsSection: View {
    @Environment(AppModel.self) private var model
    var computer: Computer
    @State private var draft = ""

    var body: some View {
        let suggestions = ComputerTags.suggestions(for: computer, among: model.computers)
        let full = computer.tags.count >= ComputerTags.maxPerComputer
        Section {
            if !computer.tags.isEmpty {
                PillFlow {
                    ForEach(computer.tags, id: \.self) { tag in
                        Button {
                            withAnimation(.snappy) { model.setTags(computer.tags.filter { $0 != tag }, for: computer) }
                        } label: {
                            TagPill(tag: tag, symbol: "xmark")
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove tag \(tag)")
                    }
                }
            }
            if !full {
                TextField("Add a tag", text: $draft)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .onChange(of: draft) { draft = String(draft.prefix(ComputerTags.maxLength)) }
                    .onSubmit {
                        add(draft)
                        draft = ""
                    }
                if !suggestions.isEmpty {
                    PillFlow {
                        ForEach(suggestions, id: \.self) { tag in
                            Button {
                                add(tag)
                            } label: {
                                TagPill(tag: tag, symbol: "plus")
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Add tag \(tag)")
                        }
                    }
                }
            }
        } header: {
            Text("Tags")
        } footer: {
            Text("Tags sync through this computer to the phones and desktops paired with it. Filter by them at the top of Workspaces.")
        }
    }

    private func add(_ tag: String) {
        let known = ComputerTags.all(in: model.computers)
        withAnimation(.snappy) {
            model.setTags(ComputerTags.adding(tag, to: computer.tags, known: known), for: computer)
        }
    }
}
