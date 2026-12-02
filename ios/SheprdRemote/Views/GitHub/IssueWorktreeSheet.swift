import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// Lists existing worktrees for an issue or jumps straight into creating a new
/// worktree from the issue on a paired computer that holds its repository.
/// Mirrors `PullRequestCheckoutsSheet` and `PullRequestCheckOutForm`.
struct IssueWorktreeSheet: View {
    @Environment(\.dismiss) private var dismiss
    let worktrees: IssueWorktrees
    let computers: [ComputerWorkspaces]
    let title: String?
    let issueBody: String?
    let issueURL: URL?
    var startsInForm = false
    let open: (WorkspaceKey) -> Void
    @State private var creating = false

    var body: some View {
        let places = worktrees.places(in: computers)
        NavigationStack {
            if startsInForm || places.isEmpty {
                IssueWorktreeForm(
                    worktrees: worktrees,
                    computers: computers,
                    title: title,
                    issueBody: issueBody,
                    issueURL: issueURL,
                    showsCancel: true
                ) { dismiss() }
            } else {
                List {
                    Section {
                        Text(summary(places))
                            .font(.subheadline).foregroundStyle(.secondary)
                            .listRowBackground(Color.clear)
                            .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
                    }
                    ForEach(places) { place in
                        Section {
                            ForEach(place.workspaces) { workspace in
                                Button {
                                    dismiss()
                                    open(WorkspaceKey(device: place.device, workspace: workspace.id))
                                } label: {
                                    HStack(spacing: 8) {
                                        WorkspaceRow(workspace: workspace, repositoryLabel: workspace.repositoryName)
                                        Image(systemName: "chevron.forward")
                                            .font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                                            .accessibilityHidden(true)
                                    }
                                }
                                .foregroundStyle(.primary)
                            }
                        } header: {
                            ComputerHeader(device: place.device)
                        }
                    }
                    Section {
                        Button {
                            creating = true
                        } label: {
                            Label("Create Another Worktree", systemImage: "arrow.triangle.branch")
                                .font(.body.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 6)
                        }
                        .buttonStyle(.glassProminent)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets())
                    }
                }
                .listSectionSpacing(12)
                .navigationTitle(Text(verbatim: "Worktrees for #\(worktrees.target.number)"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Close", systemImage: "xmark") { dismiss() }
                    }
                }
                .navigationDestination(isPresented: $creating) {
                    IssueWorktreeForm(
                        worktrees: worktrees,
                        computers: computers,
                        title: title,
                        issueBody: issueBody,
                        issueURL: issueURL,
                        showsCancel: false
                    ) { dismiss() }
                }
            }
        }
    }

    private func summary(_ places: [ComputerCheckouts]) -> String {
        let count = places.reduce(0) { $0 + $1.workspaces.count }
        let number = String(worktrees.target.number)
        return count == 1
            ? String(localized: "1 workspace is working on #\(number).")
            : String(localized: "\(count) workspaces are working on #\(number).")
    }
}

/// Creates a new worktree & branch named for a GitHub issue on a computer that
/// holds a checkout of its repository, opening a chat (optionally seeded with
/// the issue) or a terminal.
struct IssueWorktreeForm: View {
    @Environment(AppModel.self) private var model
    let worktrees: IssueWorktrees
    let computers: [ComputerWorkspaces]
    let title: String?
    let issueBody: String?
    let issueURL: URL?
    var showsCancel = false
    let done: () -> Void

    @State private var branch: String
    @State private var device: String?
    @State private var options: NewOptions?
    /// Whether the chosen computer supports `opens: .shell` (checked via `newSources`).
    @State private var supportsShell = false
    @State private var loadedFrom: String?
    @State private var opens = NewWorkspaceRequest.Opens.chat
    @State private var agent = "claude"
    /// Opt-in so untrusted issue text is never sent to an agent without review.
    @State private var includeIssue = false
    @State private var prompt = ""
    @State private var seededPrompt: String
    @State private var problem: String?
    @State private var creating = false

    init(
        worktrees: IssueWorktrees,
        computers: [ComputerWorkspaces],
        title: String?,
        issueBody: String?,
        issueURL: URL?,
        showsCancel: Bool = false,
        done: @escaping () -> Void
    ) {
        self.worktrees = worktrees
        self.computers = computers
        self.title = title
        self.issueBody = issueBody
        self.issueURL = issueURL
        self.showsCancel = showsCancel
        self.done = done
        let seed = IssueWorktrees.seedPrompt(
            number: worktrees.target.number,
            repository: worktrees.target.repository,
            title: title,
            body: issueBody,
            url: issueURL
        )
        _branch = State(initialValue: worktrees.defaultBranch)
        _seededPrompt = State(initialValue: seed)
    }

    private struct Choice: Identifiable {
        var machine: Fleet.Machine
        var checkout: Home.Workspace?
        var blocked: String?
        var id: String { machine.id }
    }

    private var choices: [Choice] {
        let target = worktrees.target
        return model.fleet.machines.map { machine in
            let workspaces = computers.first { $0.device == machine.id }
                ?? ComputerWorkspaces(device: machine.id, computer: machine.computer.name, workspaces: [])
            let checkout = worktrees.checkout(on: workspaces)
            let blocked: String? = if case .online = machine.status {
                checkout == nil ? String(localized: "No checkout of \(target.owner)/\(target.repo)") : nil
            } else {
                String(localized: "Not connected")
            }
            return Choice(machine: machine, checkout: checkout, blocked: blocked)
        }
        .sorted { ($0.blocked == nil ? 0 : 1) < ($1.blocked == nil ? 0 : 1) }
    }

    private var chosen: Choice? {
        let open = choices.filter { $0.blocked == nil }
        return open.first { $0.id == device } ?? open.first { $0.id == model.recentDevice } ?? open.first
    }

    var body: some View {
        Form {
            Section {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "#\(worktrees.target.number) \(title ?? "")")
                        .font(.subheadline.weight(.semibold)).lineLimit(2)
                    Text(verbatim: worktrees.target.repository)
                        .font(.caption.monospaced()).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle)
                }
                HStack(spacing: 8) {
                    Text("Branch").foregroundStyle(.secondary)
                    TextField("Branch", text: $branch)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                        .multilineTextAlignment(.trailing)
                }
            } footer: {
                Text("Creates a new worktree and branch from the checkout's branch.")
            }
            Section("Computer") {
                if choices.isEmpty {
                    Text("No paired computers.").foregroundStyle(.secondary)
                } else {
                    ForEach(choices) { choice in computerRow(choice) }
                }
            }
            if loadedFrom == chosen?.id, chosen != nil {
                if supportsShell {
                    Section("Opens in") {
                        Picker("Opens in", selection: $opens.animation()) {
                            Text("Chat").tag(NewWorkspaceRequest.Opens.chat)
                            Text("Terminal").tag(NewWorkspaceRequest.Opens.shell)
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                    }
                }
                if !supportsShell || opens == .chat {
                    Section("Agent") {
                        AgentGrid(agents: options?.agents ?? [], selection: $agent)
                        if let name = options?.agents.first(where: { $0.id == agent })?.name {
                            StartChoiceRow(agent: name)
                        }
                    }
                    Section {
                        Toggle("Include issue #\(String(worktrees.target.number))", isOn: $includeIssue)
                            .onChange(of: includeIssue) { _, include in
                                if include {
                                    if prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                        prompt = seededPrompt
                                    }
                                } else if prompt == seededPrompt {
                                    prompt = ""
                                }
                            }
                        FirstPromptField(prompt: $prompt)
                    } header: {
                        Text("First prompt")
                    } footer: {
                        if includeIssue {
                            Text("Review the quoted GitHub issue text before creating the worktree.")
                        }
                    }
                }
            }
            Section {
                Button(action: create) {
                    Group {
                        if creating {
                            ProgressView()
                        } else if let chosen {
                            Text("Create on \(model.displayName(chosen.machine.computer))")
                        } else {
                            Text("Create Worktree")
                        }
                    }
                    .font(.body.weight(.semibold)).frame(maxWidth: .infinity).padding(.vertical, 6)
                }
                .buttonStyle(.glassProminent)
                .disabled(!ready || creating)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            } footer: {
                if let problem { Text(problem).foregroundStyle(.red) }
            }
        }
        .followsFirstPrompt(prompt)
        .navigationTitle(Text(verbatim: "Worktree for #\(worktrees.target.number)"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if showsCancel {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { done() }
                }
            }
        }
        .interactiveDismissDisabled(creating)
        .task(id: chosen?.id) { await load() }
    }

    private func computerRow(_ choice: Choice) -> some View {
        Button {
            device = choice.id
        } label: {
            HStack(spacing: 10) {
                Image(systemName: choice.machine.computer.via == nil ? "laptopcomputer" : "server.rack")
                    .font(.system(size: 14, weight: .medium)).foregroundStyle(Color.accentColor)
                    .frame(width: 30, height: 30)
                    .background(Color.accentColor.opacity(0.14), in: .rect(cornerRadius: 8))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(model.displayName(choice.machine.computer)).foregroundStyle(.primary).lineLimit(1)
                    Text(choice.blocked ?? choice.checkout?.cwd ?? "")
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head)
                }
                Spacer(minLength: 4)
                if choice.id == chosen?.id {
                    Image(systemName: "checkmark").font(.body.weight(.semibold)).foregroundStyle(Color.accentColor)
                }
            }
        }
        .tint(.primary)
        .disabled(choice.blocked != nil)
        .accessibilityAddTraits(choice.id == chosen?.id ? .isSelected : [])
    }

    private var ready: Bool {
        chosen != nil && loadedFrom == chosen?.id
            && NewWorkspaceSheet.plausibleBranch(branch)
            && ((supportsShell && opens == .shell) || !agent.isEmpty)
    }

    private func load() async {
        guard let chosen, let checkout = chosen.checkout, chosen.id != loadedFrom else { return }
        let device = chosen.id
        loadedFrom = nil
        options = nil
        supportsShell = false
        opens = .chat
        problem = nil
        do {
            let loaded = try await model.fleet.call(device) { client, token in try await client.newOptions(bearer: token) }
            let sources = try await model.fleet.call(device) { client, token in
                try await client.newSources(cwd: checkout.cwd, bearer: token)
            }
            guard !Task.isCancelled else { return }
            options = loaded
            agent = loaded.agent(preferring: agent)?.id ?? ""
            supportsShell = sources != nil
            if !supportsShell { opens = .chat }
            loadedFrom = device
        } catch where !Task.isCancelled {
            problem = error.localizedDescription
        } catch {}
    }

    private func create() {
        guard let chosen, let checkout = chosen.checkout else { return }
        let device = chosen.id
        let trimmedBranch = branch.trimmingCharacters(in: .whitespaces)
        guard NewWorkspaceSheet.plausibleBranch(trimmedBranch) else { return }
        let opensShell = supportsShell && opens == .shell
        let chatTitle = opensShell ? "Terminal" : options?.agents.first { $0.id == agent }?.name ?? "Chat"
        let name = WorkspaceStart.Picks.bounded("#\(worktrees.target.number) \(title ?? "")".trimmingCharacters(in: .whitespaces))
        let request = NewWorkspaceRequest(
            cwd: checkout.cwd,
            branch: trimmedBranch,
            agent: agent,
            prompt: opensShell ? "" : prompt.trimmingCharacters(in: .whitespacesAndNewlines),
            start: opensShell ? nil : model.startChoice(for: chatTitle).start,
            session: checkout.session,
            title: name,
            source: nil,
            opens: opensShell ? .shell : nil
        )
        creating = true
        problem = nil
        Task {
            defer { creating = false }
            do {
                let created = try await model.fleet.call(device) { client, token in
                    try await client.createWorkspace(request, bearer: token)
                }
                done()
                if request.opens == .shell {
                    if let pane = created.pane {
                        model.pendingRoute = .term(PaneKey(device: device, pane: pane), title: name)
                    }
                    return
                }
                model.recentAgent = request.agent
                model.opened(created, prompt: request.prompt, start: request.start, device: device, title: chatTitle)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
