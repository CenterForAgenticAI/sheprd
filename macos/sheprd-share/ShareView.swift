import AppKit
import SwiftUI

/// WhatsApp-style compact macOS Share Sheet form: prominent screenshot preview
/// at the top, quick target pickers (Host, Project, Provider, LLM, Thinking/Mode,
/// Branch) in the middle, and a pinned prompt + Send composer bar at the bottom.
struct MacShareView: View {
    @Bindable var model: MacShareModel
    @FocusState private var promptFocused: Bool

    var body: some View {
        VStack(spacing: 0) {
            headerBar
            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if !model.screenshots.isEmpty {
                        screenshotStrip
                    }
                    modePicker
                    if model.mode == .worktree {
                        worktreeCard
                    } else {
                        existingChatCard
                    }
                    if let problem = model.problem {
                        Text(problem)
                            .font(.caption)
                            .foregroundStyle(.red)
                            .padding(.horizontal, 4)
                    }
                }
                .padding(14)
            }

            Divider()
            composerBar
        }
        .frame(minWidth: 440, minHeight: 520)
        .background(.windowBackground)
        .onAppear { promptFocused = true }
    }

    private var headerBar: some View {
        HStack(spacing: 10) {
            Image(systemName: "sparkles.rectangle.stack.fill")
                .font(.title3)
                .foregroundStyle(.tint)
            VStack(alignment: .leading, spacing: 1) {
                Text("Send to Sheprd")
                    .font(.headline)
                Text(headerSubtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button("Cancel") { model.cancel() }
                .keyboardShortcut(.escape, modifiers: [])
                .disabled(model.sending)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private var headerSubtitle: String {
        if model.sending, let status = model.statusText {
            return status
        }
        if model.loadingCatalog && model.catalog.hosts.isEmpty {
            return "Loading hosts and projects…"
        }
        if model.liveConnected {
            return "Connected to Sheprd"
        }
        return model.catalog.hosts.isEmpty ? "Open Sheprd once to sync hosts" : "Will launch Sheprd on send"
    }

    private var screenshotStrip: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Label(
                    model.screenshots.count == 1 ? "1 Screenshot Attached" : "\(model.screenshots.count) Screenshots Attached",
                    systemImage: "photo.on.rectangle.angled"
                )
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                Spacer()
            }
            if model.screenshots.count == 1, let item = model.screenshots.first {
                HStack(spacing: 0) {
                    Spacer(minLength: 0)
                    screenshotTile(item, maxWidth: nil, maxHeight: 220)
                        .layoutPriority(1)
                    Spacer(minLength: 0)
                }
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 10) {
                        ForEach(model.screenshots) { item in
                            screenshotTile(item, maxWidth: 260, maxHeight: 148)
                        }
                    }
                }
            }
        }
    }

    private func screenshotTile(_ item: SharedScreenshot, maxWidth: CGFloat?, maxHeight: CGFloat) -> some View {
        ZStack(alignment: .topTrailing) {
            Image(nsImage: item.image)
                .resizable()
                .scaledToFit()
                .frame(maxWidth: maxWidth, maxHeight: maxHeight)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(.separator, lineWidth: 1)
                )
            Button {
                model.removeScreenshot(item.id)
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.system(size: 16))
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(.white, .black.opacity(0.65))
            }
            .buttonStyle(.plain)
            .disabled(model.sending)
            .padding(5)
            .help("Remove screenshot")
        }
    }

    private var modePicker: some View {
        Picker("Destination", selection: $model.mode) {
            ForEach(ShareDestinationMode.allCases, id: \.self) { mode in
                Text(mode.title).tag(mode)
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .disabled(model.sending)
    }

    private var worktreeCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            if model.catalog.hosts.isEmpty {
                Text("No Sheprd hosts found yet. Open Sheprd once so your hosts, projects, and agents appear here.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
            } else {
                // Host & Project row
                formRow("Host", icon: "desktopcomputer") {
                    Picker("Host", selection: Binding(
                        get: { model.selectedHostId },
                        set: { model.selectHost($0) }
                    )) {
                        ForEach(model.catalog.hosts) { host in
                            Text(host.online ? host.label : "\(host.label) (offline)")
                                .tag(host.id)
                        }
                    }
                    .labelsHidden()
                }

                if model.liveConnected, let host = model.selectedHost, !host.online {
                    Label("\(host.label) is offline; reconnect it in Sheprd before sending.", systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.orange)
                }

                Picker("Worktree Mode", selection: Binding(
                    get: { model.worktreeMode },
                    set: { model.selectWorktreeMode($0) }
                )) {
                    ForEach(WorktreeChoiceMode.allCases, id: \.self) { choice in
                        Text(choice.title).tag(choice)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .disabled(model.sending)

                if model.worktreeMode == .createNew {
                    formRow("Project", icon: "folder") {
                        if model.projects.isEmpty {
                            TextField("/path/to/repository", text: $model.customProjectPath)
                                .textFieldStyle(.roundedBorder)
                                .font(.callout.monospaced())
                        } else {
                            Picker("Project", selection: Binding(
                                get: { model.projectPickerSelection },
                                set: { model.selectProject($0) }
                            )) {
                                ForEach(model.projects) { project in
                                    Text(project.recent ? "\(project.name) · \(shortPath(project.path))" : project.name)
                                        .tag(project.path)
                                }
                                Divider()
                                Text("Custom path…").tag(MacShareModel.customProjectTag)
                            }
                            .labelsHidden()
                        }
                    }

                    if model.usingCustomProject && !model.projects.isEmpty {
                        formRow("Path", icon: "folder.badge.plus") {
                            TextField("/path/to/repository", text: $model.customProjectPath)
                                .textFieldStyle(.roundedBorder)
                                .font(.callout.monospaced())
                        }
                    }
                } else {
                    existingWorktreePicker
                }

                Divider()

                // Provider & LLM row
                formRow("Provider", icon: "cpu") {
                    Picker("Provider", selection: Binding(
                        get: { model.selectedAgentId },
                        set: { model.selectAgent($0) }
                    )) {
                        ForEach(model.agents) { agent in
                            Text(agent.name).tag(agent.id)
                        }
                    }
                    .labelsHidden()
                }

                if let agent = model.selectedAgent, !agent.models.isEmpty {
                    formRow("LLM", icon: "sparkles") {
                        Picker("LLM", selection: Binding(
                            get: { model.selectedModelId },
                            set: { model.selectModel($0) }
                        )) {
                            Text("Agent Default").tag("")
                            ForEach(agent.models) { choice in
                                Text(choice.name).tag(choice.id)
                            }
                        }
                        .labelsHidden()
                    }
                }

                if let agent = model.selectedAgent, !agent.thoughtLevels.isEmpty {
                    formRow("Thinking", icon: "brain") {
                        Picker("Thinking", selection: Binding(
                            get: { model.selectedThoughtId },
                            set: { model.selectThought($0) }
                        )) {
                            Text("Default").tag("")
                            ForEach(agent.thoughtLevels) { choice in
                                Text(choice.name).tag(choice.id)
                            }
                        }
                        .labelsHidden()
                    }
                }

                if let agent = model.selectedAgent, !agent.modes.isEmpty {
                    formRow("Mode", icon: "shield") {
                        Picker("Mode", selection: Binding(
                            get: { model.selectedModeId },
                            set: { model.selectMode($0) }
                        )) {
                            Text("Agent Default").tag("")
                            ForEach(agent.modes) { choice in
                                Text(choice.name).tag(choice.id)
                            }
                        }
                        .labelsHidden()
                    }
                }

                Divider()

                DisclosureGroup(
                    model.worktreeMode == .createNew ? "Worktree & permissions" : "Permissions",
                    isExpanded: $model.showAdvanced
                ) {
                    VStack(alignment: .leading, spacing: 8) {
                        if model.worktreeMode == .createNew {
                            formRow("Branch", icon: "arrow.triangle.branch") {
                                TextField("worktree/fix-issue", text: $model.branch)
                                    .textFieldStyle(.roundedBorder)
                                    .font(.callout.monospaced())
                            }
                            formRow("Title", icon: "tag") {
                                TextField("Optional workspace title", text: $model.title)
                                    .textFieldStyle(.roundedBorder)
                            }
                        }
                        Toggle("Auto-accept tool calls", isOn: $model.autoAccept)
                            .font(.callout)
                    }
                    .padding(.top, 6)
                }
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .disabled(model.sending)
    }

    private var existingChatCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            if model.catalog.chats.isEmpty {
                Text("No active ACP chats found. Switch to New Worktree to start a fresh agent.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                formRow("Chat", icon: "bubble.left.and.bubble.right") {
                    Picker("Chat", selection: $model.selectedChatId) {
                        ForEach(model.catalog.chats) { chat in
                            Text("\(chat.title) · \(chat.workspace) (\(chat.hostLabel))")
                                .tag(chat.id)
                        }
                    }
                    .labelsHidden()
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .disabled(model.sending)
    }

    private var composerBar: some View {
        HStack(alignment: .bottom, spacing: 10) {
            TextField(
                "Describe what the agent should fix…",
                text: $model.prompt,
                axis: .vertical
            )
            .textFieldStyle(.plain)
            .font(.body)
            .lineLimit(2...5)
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .focused($promptFocused)
            .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(.separator, lineWidth: 1)
            )
            .disabled(model.sending)

            Button {
                model.send()
            } label: {
                Group {
                    if model.sending {
                        ProgressView()
                            .controlSize(.small)
                            .frame(width: 22, height: 22)
                    } else {
                        Image(systemName: "arrow.up.circle.fill")
                            .font(.system(size: 28))
                    }
                }
            }
            .buttonStyle(.plain)
            .foregroundStyle(model.canSend ? Color.accentColor : Color.secondary)
            .disabled(!model.canSend)
            .keyboardShortcut(.return, modifiers: .command)
            .help(
                model.mode == .worktree
                    ? (model.worktreeMode == .createNew ? "Create worktree & start agent (⌘↩)" : "Start agent in worktree (⌘↩)")
                    : "Send to chat (⌘↩)"
            )
        }
        .padding(12)
        .background(.bar)
    }

    private var existingWorktreePicker: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                    .font(.caption)
                TextField("Search worktrees, branches, or PR #", text: $model.worktreeQuery)
                    .textFieldStyle(.plain)
                    .font(.callout)
                if !model.worktreeQuery.isEmpty {
                    Button {
                        model.worktreeQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(.background, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(.separator, lineWidth: 1)
            )

            if model.worktrees.isEmpty {
                Text("No open worktrees found on this host.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 6)
            } else if model.filteredWorktrees.isEmpty {
                Text("No matching worktrees or PRs.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 6)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 4) {
                        ForEach(model.filteredWorktrees) { wt in
                            let selected = model.selectedWorktreeId == wt.id
                            Button {
                                model.selectWorktree(wt.id)
                            } label: {
                                HStack(spacing: 8) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        HStack(spacing: 6) {
                                            Text(wt.label)
                                                .font(.callout.weight(selected ? .semibold : .regular))
                                                .foregroundStyle(.primary)
                                                .lineLimit(1)
                                            if let pr = wt.prNumber {
                                                Text(verbatim: "#\(pr)")
                                                    .font(.caption2.monospaced().weight(.semibold))
                                                    .foregroundStyle(prColor(wt.prState))
                                                    .padding(.horizontal, 5)
                                                    .padding(.vertical, 1)
                                                    .background(prColor(wt.prState).opacity(0.14), in: Capsule())
                                            }
                                        }
                                        let meta = [wt.repoLabel, wt.branch]
                                            .compactMap { $0 }
                                            .filter { !$0.isEmpty }
                                            .joined(separator: " · ")
                                        if !meta.isEmpty {
                                            Text(meta)
                                                .font(.caption2.monospaced())
                                                .foregroundStyle(.secondary)
                                                .lineLimit(1)
                                        }
                                    }
                                    Spacer()
                                    if selected {
                                        Image(systemName: "checkmark.circle.fill")
                                            .foregroundStyle(Color.accentColor)
                                    }
                                }
                                .padding(.horizontal, 8)
                                .padding(.vertical, 6)
                                .background(
                                    selected ? Color.accentColor.opacity(0.12) : Color.clear,
                                    in: RoundedRectangle(cornerRadius: 7, style: .continuous)
                                )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                .frame(maxHeight: 150)
            }
        }
    }

    private func prColor(_ state: String?) -> Color {
        switch state {
        case "merged": .purple
        case "open": .green
        case "closed": .red
        default: .secondary
        }
    }

    private func formRow<Content: View>(
        _ label: String,
        icon: String,
        @ViewBuilder content: () -> Content
    ) -> some View {
        HStack(spacing: 8) {
            Label(label, systemImage: icon)
                .font(.callout)
                .foregroundStyle(.secondary)
                .frame(width: 90, alignment: .leading)
            content()
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }

    private func shortPath(_ path: String) -> String {
        let components = path.split(separator: "/")
        if components.count <= 2 { return path }
        return "…/" + components.suffix(2).joined(separator: "/")
    }
}
