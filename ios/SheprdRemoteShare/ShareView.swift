import SheprdRemoteCore
import SwiftUI

/// WhatsApp-style iOS Share Sheet form: prominent screenshot preview at the top,
/// quick Host / Project / Provider / LLM / Thinking / Mode / Branch selectors,
/// and a pinned bottom prompt composer bar with an accent Send button.
struct ShareView: View {
    @Bindable var model: ShareModel
    @FocusState private var promptFocused: Bool

    var body: some View {
        NavigationStack {
            Form {
                if !model.unlocked {
                    Section { ProgressView().frame(maxWidth: .infinity) }
                } else {
                    if !model.pictures.isEmpty {
                        screenshotSection
                    }
                    Section {
                        Picker("Destination", selection: $model.destination.animation()) {
                            ForEach(ShareDestination.allCases, id: \.self) { destination in
                                Text(destination.title).tag(destination)
                            }
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                    }
                    if model.destination == .newWorktree {
                        newWorktreeSections
                    } else {
                        existingChatSection
                    }
                    if let problem = model.problem {
                        Section {
                            Text(problem).foregroundStyle(.red).font(.footnote)
                        }
                    }
                }
            }
            .disabled(model.sending)
            .safeAreaInset(edge: .bottom) {
                if model.unlocked {
                    composerBar
                }
            }
            .navigationTitle("Send to Sheprd")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { model.cancel() }
                        .disabled(model.sending)
                }
            }
        }
    }

    private var screenshotSection: some View {
        Section {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(model.pictures) { item in
                        ZStack(alignment: .topTrailing) {
                            Image(uiImage: item.image)
                                .resizable()
                                .scaledToFill()
                                .frame(width: model.pictures.count == 1 ? 220 : 108, height: 112)
                                .clipShape(.rect(cornerRadius: 12))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 12)
                                        .strokeBorder(.separator, lineWidth: 0.5)
                                )
                            Button {
                                model.removePicture(item.id)
                            } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.title3)
                                    .symbolRenderingMode(.palette)
                                    .foregroundStyle(.white, .black.opacity(0.65))
                            }
                            .buttonStyle(.plain)
                            .padding(6)
                            .accessibilityLabel("Remove screenshot")
                        }
                    }
                }
                .padding(.vertical, 2)
            }
        } header: {
            Text(model.pictures.count == 1 ? "Screenshot" : "\(model.pictures.count) Screenshots")
        }
    }

    @ViewBuilder
    private var newWorktreeSections: some View {
        if model.computers.isEmpty {
            Section {
                Text("Pair a computer in Sheprd first so its projects and agents appear here.")
                    .foregroundStyle(.secondary)
            }
        } else {
            Section("Host & Project") {
                Picker("Host", selection: Binding(
                    get: { model.selectedComputerId },
                    set: { model.selectComputer($0) }
                )) {
                    ForEach(model.computers, id: \.fingerprint.hex) { computer in
                        Text(computer.name).tag(computer.fingerprint.hex)
                    }
                }

                if let options = model.currentOptions, !options.folders.isEmpty {
                    NavigationLink {
                        ShareProjectPicker(options: options, selection: Binding(
                            get: { model.selectedProjectPath },
                            set: { model.selectProject($0) }
                        ))
                    } label: {
                        HStack {
                            Text("Project")
                            Spacer()
                            VStack(alignment: .trailing, spacing: 2) {
                                Text(folderTitle(model.effectiveProjectPath))
                                    .foregroundStyle(model.effectiveProjectPath.isEmpty ? .secondary : .primary)
                                if !model.effectiveProjectPath.isEmpty {
                                    Text(model.effectiveProjectPath)
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                        .truncationMode(.head)
                                }
                            }
                        }
                    }
                } else if model.loadingOptions {
                    HStack {
                        Text("Loading projects & agents…")
                            .foregroundStyle(.secondary)
                        Spacer()
                        ProgressView()
                    }
                } else {
                    TextField("Project folder path", text: $model.customProjectPath)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                }
            }

            Section("Provider & LLM") {
                if model.agents.isEmpty {
                    TextField("Agent (e.g. claude, codex)", text: $model.selectedAgentId)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } else {
                    Picker("Provider", selection: Binding(
                        get: { model.selectedAgentId },
                        set: { model.selectAgent($0) }
                    )) {
                        ForEach(model.agents) { agent in
                            Text(agent.name).tag(agent.id)
                        }
                    }
                }

                if let agent = model.selectedAgent, !agent.models.isEmpty {
                    Picker("LLM", selection: Binding(
                        get: { model.selectedModelId },
                        set: { model.selectModel($0) }
                    )) {
                        Text("Agent Default").tag("")
                        ForEach(agent.models) { choice in
                            Text(choice.name).tag(choice.id)
                        }
                    }
                }

                if let agent = model.selectedAgent, !agent.thoughtLevels.isEmpty {
                    Picker("Thinking", selection: Binding(
                        get: { model.selectedThoughtId },
                        set: { model.selectThought($0) }
                    )) {
                        Text("Default").tag("")
                        ForEach(agent.thoughtLevels) { choice in
                            Text(choice.name).tag(choice.id)
                        }
                    }
                }

                if let agent = model.selectedAgent, !agent.modes.isEmpty {
                    Picker("Mode", selection: Binding(
                        get: { model.selectedModeId },
                        set: { model.selectMode($0) }
                    )) {
                        Text("Agent Default").tag("")
                        ForEach(agent.modes) { choice in
                            Text(choice.name).tag(choice.id)
                        }
                    }
                }

                Toggle("Auto-accept tool calls", isOn: $model.autoAccept)
            }

            Section("Worktree") {
                HStack {
                    Text("Branch")
                        .foregroundStyle(.secondary)
                    TextField("worktree/fix", text: $model.branch)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                        .multilineTextAlignment(.trailing)
                }
                TextField("Title (optional)", text: $model.title)
            }
        }
    }

    private var existingChatSection: some View {
        Section("Chat") {
            if model.chats.isEmpty {
                Text("Open Sheprd once with a computer connected so its chats are listed here.")
                    .foregroundStyle(.secondary)
            } else {
                Picker("Chat", selection: $model.chat) {
                    ForEach(model.chats) { chat in
                        VStack(alignment: .leading) {
                            Text(chat.title)
                            Text("\(chat.computer) · \(chat.workspace)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .tag(Optional(chat))
                    }
                }
                .pickerStyle(.navigationLink)
            }
        }
    }

    private var composerBar: some View {
        VStack(spacing: 6) {
            if let status = model.statusText, model.sending {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(status).font(.caption).foregroundStyle(.secondary)
                    Spacer()
                }
                .padding(.horizontal, 16)
                .padding(.top, 6)
            }
            HStack(alignment: .bottom, spacing: 10) {
                TextField(
                    "What should the agent fix?",
                    text: $model.text,
                    axis: .vertical
                )
                .lineLimit(1...5)
                .focused($promptFocused)
                .disabled(model.sending)
                .padding(.horizontal, 12)
                .padding(.vertical, 9)
                .background(.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 20, style: .continuous))

                Button {
                    model.send()
                } label: {
                    Group {
                        if model.sending {
                            ProgressView()
                                .tint(.white)
                        } else {
                            Image(systemName: "arrow.up")
                                .font(.system(size: 16, weight: .bold))
                                .foregroundStyle(.white)
                        }
                    }
                    .frame(width: 36, height: 36)
                    .background(model.canSend ? Color.accentColor : Color.secondary.opacity(0.4), in: Circle())
                }
                .disabled(!model.canSend)
                .accessibilityLabel(model.destination == .newWorktree ? "Create worktree and start agent" : "Send to chat")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
        }
        .background(.bar)
        .overlay(alignment: .top) { Divider() }
    }

    private func folderTitle(_ path: String) -> String {
        guard !path.isEmpty else { return "Choose" }
        return URL(filePath: path).lastPathComponent
    }
}

private struct ShareProjectPicker: View {
    let options: NewOptions
    @Binding var selection: String
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""

    private var filteredRecent: [String] {
        filter(options.recent)
    }

    private var filteredRoots: [NewOptions.Root] {
        options.roots.compactMap { root in
            let matches = filter(root.folders)
            return matches.isEmpty ? nil : NewOptions.Root(path: root.path, folders: matches)
        }
    }

    private var trimmedQuery: String {
        query.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var offersCustomPath: Bool {
        (trimmedQuery.hasPrefix("/") || trimmedQuery.hasPrefix("~/"))
            && !options.folders.contains(trimmedQuery)
    }

    var body: some View {
        List {
            if offersCustomPath {
                Section("Custom Path") {
                    row(trimmedQuery)
                }
            }
            if !filteredRecent.isEmpty {
                Section("Recent") {
                    ForEach(filteredRecent, id: \.self) { row($0) }
                }
            }
            ForEach(filteredRoots) { root in
                Section(URL(filePath: root.path).lastPathComponent) {
                    ForEach(root.folders, id: \.self) { row($0) }
                }
            }
        }
        .searchable(text: $query, prompt: "Filter or type /path/to/repo")
        .navigationTitle("Project")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func row(_ path: String) -> some View {
        Button {
            selection = path
            dismiss()
        } label: {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(URL(filePath: path).lastPathComponent)
                        .foregroundStyle(.primary)
                    Text(path)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.head)
                }
                Spacer()
                if selection == path {
                    Image(systemName: "checkmark")
                        .foregroundStyle(.tint)
                }
            }
        }
    }

    private func filter(_ paths: [String]) -> [String] {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return paths }
        return paths.filter { $0.localizedCaseInsensitiveContains(trimmed) }
    }
}
