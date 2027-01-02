import SheprdRemoteCore
import SwiftUI

struct ContinuationRequest: Encodable, Sendable {
    let action: String
    var workspace: String?
    var pane: String?
    var session: String?
    var through: EntryId?
    var ended: UInt64?
    var id: String?
    var ticket: String?
    var mode: String?
    var agent: String?
    var query: String?
    var closed: Bool?
}

struct ContinuationReply: Decodable, Sendable {
    struct Previous: Decodable, Identifiable, Sendable {
        let id, title, agent, folder: String
        let branch, open, snippet: String?
        let missing: Bool
        let messages: Int
        let updated: Int64?
        let closed_ms: Int64?
    }
    struct Relation: Decodable, Identifiable, Sendable {
        let pane, title: String
        let through: EntryId
        let parent: Bool
        var id: String { pane }
        var jump: ChatJumps.Target? { parent ? .saved(through) : nil }
    }
    let ticket, text, latest, agent, folder, state, error, pane: String?
    let agents: [String]?
    let searched: Bool?
    let closed: Bool?
    let sessions: [Previous]?
    let links: [Relation]?
    let omitted: Int?
    let has_parent, native, latest_truncated, worktrees: Bool?
}

extension Fleet {
    func continuation(_ request: ContinuationRequest, on device: String) async throws -> ContinuationReply {
        try await call(device) { client, token in
            try await client.send("POST", "/api/v2/continuations", body: request, bearer: token, timeout: 20)
        }
    }
}

struct ConversationDestination: Identifiable {
    let id = UUID()
    var prompt: EntryId?
    var point: ResponsePoint?
    var session: String?

    /// A late completion can only dismiss and navigate from its own sheet.
    func finish(ifPresented current: inout Self?) -> Bool {
        guard current?.id == id else { return false }
        current = nil
        return true
    }
}

struct ChatContinuations: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let workspace: WorkspaceKey
    var pane: String?
    var selection = ConversationDestination()
    let open: (PaneKey, String, ChatJumps.Target?) -> Void
    @State private var query = ""
    @State private var closed = false
    @State private var searching = false
    @State private var searchError: String?
    @State private var retry = 0
    @State private var rows: [ContinuationReply.Previous] = []
    @State private var sourceUnavailable = false
    @State private var expired = false
    @State private var links: [ContinuationReply.Relation] = []
    @State private var previous: ContinuationReply.Previous?
    @State private var prepared: ContinuationReply?
    @State private var agent = ""
    @State private var name = ""
    @State private var mode = "context"
    @State private var busy: String?
    @State private var problem: String?
    @State private var uncertain = false
    @State private var resuming = false
    @State private var launched: PaneKey?

    private var fromPrompt: Bool { selection.point?.isPrompt == true }

    private var title: String {
        if selection.prompt != nil { return "Edit and rewind" }
        if fromPrompt { return "Fork from prompt" }
        if selection.point != nil { return "Fork from response" }
        return previous != nil ? "Continue session" : "Agent history"
    }

    var body: some View {
        NavigationStack {
            Form {
                if let busy {
                    Section { ProgressView(busy) }
                }
                if let problem {
                    Section {
                        Text(problem).foregroundStyle(.secondary)
                        if let launched {
                            Button("Open chat") { open(launched, name, nil) }
                        } else if uncertain && !expired {
                            Button("Check request status") { launch(check: true) }
                        } else if prepared == nil {
                            Button("Try again") { Task { await load(previous) } }
                        }
                    }
                }
                if let prepared {
                    setup(prepared)
                } else if selection.prompt == nil && selection.point == nil && previous == nil {
                    history
                }
            }
            .disabled(busy != nil)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if previous != nil && !uncertain && launched == nil {
                        Button("Back") { previous = nil; prepared = nil; problem = nil }
                            .disabled(busy != nil)
                    } else {
                        Button("Cancel") { dismiss() }
                            .disabled(uncertain && busy != nil)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy != nil)
        .task { await load(nil) }
    }

    private func search(_ text: String) async {
        searching = true
        searchError = nil
        rows = []
        defer { if !Task.isCancelled { searching = false } }
        do {
            if !text.isEmpty { try await Task.sleep(for: .milliseconds(250)) }
            let request = ContinuationRequest(
                action: "history", workspace: workspace.workspace, query: text, closed: closed ? true : nil
            )
            let reply = try await model.fleet.continuation(request, on: workspace.device)
            try Task.checkCancellation()
            if closed && reply.closed != true {
                searchError = String(localized: "Update Sheprd on the computer to see recently closed chats.")
                return
            }
            // Older hosts ignore the query and send their recent page.
            rows = (reply.sessions ?? []).filter { row in
                reply.searched == true || text.isEmpty ||
                    [row.title, row.agent, row.branch ?? "", row.folder].contains { $0.localizedCaseInsensitiveContains(text) }
            }
        } catch {
            if !Task.isCancelled { searchError = error.localizedDescription }
        }
    }

    @ViewBuilder private var history: some View {
        if sourceUnavailable {
            Text("The original chat is closed or unavailable.").foregroundStyle(.secondary)
        }
        if !closed && !links.isEmpty {
            Section("Related chats") {
                ForEach(links) { link in
                    Button {
                        open(PaneKey(device: workspace.device, pane: link.pane), link.title, link.jump)
                    } label: {
                        Label((link.parent ? "From " : "Fork · ") + link.title, systemImage: "arrow.triangle.branch")
                    }
                }
            }
        }
        Section("This project · All worktrees") {
            Toggle("Recently Closed Chats", isOn: $closed)
            TextField("Search messages, titles or branches", text: $query)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            if searching {
                ProgressView("Searching saved chats…")
            } else if let searchError {
                Text(searchError).foregroundStyle(.secondary)
                Button("Try again") { retry += 1 }
            } else if rows.isEmpty {
                if closed && query.isEmpty {
                    Text("No recently closed chats for this project.").foregroundStyle(.secondary)
                } else {
                    Text(query.isEmpty ? "No saved chats for this project." : "No matching sessions.").foregroundStyle(.secondary)
                }
            }
            ForEach(rows) { row in
                Button {
                    if let existing = row.open {
                        open(PaneKey(device: workspace.device, pane: existing), row.title, nil)
                    } else {
                        Task { await load(row) }
                    }
                } label: {
                    HStack {
                        AgentIcon(agent: row.agent, size: 28)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(row.title).foregroundStyle(.primary)
                            if let snippet = row.snippet { Text(verbatim: snippet).lineLimit(2).foregroundStyle(.secondary) }
                            Text("\(row.agent) · \(row.branch ?? row.folder) · \(row.messages) messages")
                            if let date = row.closed_ms {
                                Text("Closed \(Date(timeIntervalSince1970: Double(date) / 1000), style: .relative) ago")
                            } else if let date = row.updated {
                                Text(Date(timeIntervalSince1970: Double(date) / 1000), style: .relative)
                            }
                        }.font(.subheadline)
                        Spacer()
                        if row.open != nil { Text("Open") }
                        else if row.missing { Text("Folder missing") }
                        else { Image(systemName: "chevron.right") }
                    }
                }
            }
        }
        .task(id: "\(retry)-\(closed)-\(query)") { await search(query.trimmingCharacters(in: .whitespacesAndNewlines)) }
    }

    @ViewBuilder private func setup(_ plan: ContinuationReply) -> some View {
        let text = mode == "status" ? plan.latest ?? "" : plan.text ?? ""
        let provider = mode == "provider"
        let editing = selection.prompt != nil
        let isolated = mode == "worktree_before" || mode == "worktree_turn" || mode == "worktree_current"
        let action: String = if editing {
            isolated ? "Open draft in new worktree" : "Open draft in new chat"
        } else if isolated {
            "Create worktree and chat"
        } else {
            provider ? "Fork Codex session" : "Create new chat"
        }
        let locked = uncertain || launched != nil
        Group {
            if let previous {
                Section(previous.title) {
                    Text("\(previous.agent) · \(previous.branch ?? previous.folder)")
                    Button("Resume session") { launch(resume: true) }.disabled(previous.missing)
                    Text("Continue in the original folder. Check for partial edits. No prompt or tool will be retried.").font(.footnote)
                }
            }
            Section(previous == nil ? "New chat" : "Hand off in a new chat") {
                TextField("Chat name", text: $name)
                Picker("Agent", selection: $agent) {
                    ForEach(plan.agents ?? [], id: \.self) { Text($0).tag($0) }
                }
                .onChange(of: agent) { _, value in
                    if value != plan.agent && provider { mode = "context" }
                }
                if editing {
                    Text("Open this prompt as an unsent draft. The original chat keeps all later messages. Reattach files before sending.")
                    if plan.worktrees == true {
                        Picker("Files", selection: $mode) {
                            Text("Current files").tag("context")
                            Text("New worktree before this prompt").tag("worktree_before")
                        }
                    } else {
                        Text("No checkpoint is available for this prompt. The new chat shares the current files.")
                    }
                } else if !fromPrompt {
                    contextPicker(plan)
                }
                if provider {
                    Text("Codex keeps provider history through this turn, including private tool data or media absent from the preview. Usage may count toward your plan. Requires a compatible Codex version.")
                }
                if fromPrompt {
                    Text("Includes this prompt and stops before its reply. The new tab waits for your next message.")
                } else if selection.point != nil {
                    Text("Through this response only. Later messages, pending sends and drafts stay in the original.")
                }
                if agent != plan.agent { Text("A different provider will receive this text. Check for private details.") }
                if editing {
                    if isolated {
                        Text("The new worktree starts at the saved checkpoint. Your current files stay in place.")
                    } else if plan.worktrees == true {
                        Text("Both chats can change the same files.")
                    }
                } else if isolated {
                    Text("New branch with the visible transcript. The original checkout stays in place.")
                    Text(mode == "worktree_turn"
                        ? "Requires a checkpoint linked to this response. If unavailable, creation stops."
                        : "Uses tracked files at creation, including later edits. Untracked files stay behind.")
                } else {
                    Text("Shared files · \(plan.folder ?? ""). The original agent may still be editing these files. Nothing rolls back.")
                }
            }
            Section(provider ? "Visible excerpt only" : "Preview · About \(text.utf8.count / 4) tokens") {
                if text.isEmpty { Text(editing ? "No earlier messages." : "No transferable text available.") }
                else { Text(verbatim: text).font(.subheadline).textSelection(.enabled) }
                if mode == "status" && plan.latest_truncated == true {
                    Text("This reply was shortened. Only the text shown will be included.")
                }
                if (mode == "context" || isolated) && (plan.omitted ?? 0) > 0 { Text("Earlier text was trimmed to fit. Only the text shown will be included.") }
                if !provider {
                    Text("Text only. No media, tools or hidden notes. Usage may count toward your plan on first send.").font(.footnote)
                }
            }
            Section {
                Button(action) { launch() }
                    .disabled((!editing && text.isEmpty) || agent.isEmpty || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }.disabled(locked)
    }

    private func contextPicker(_ plan: ContinuationReply) -> some View {
        Picker("Context", selection: $mode) {
            Text(previous == nil ? "Visible transcript" : "Indexed transcript").tag("context")
            Text("Last recorded reply").tag("status")
            if plan.worktrees == true {
                Text("New worktree · After this turn").tag("worktree_turn")
                Text("New worktree · Current tracked files").tag("worktree_current")
            }
            if plan.native == true && agent == "codex" {
                Text("Codex session fork").tag("provider")
            }
        }
    }

    private func load(_ row: ContinuationReply.Previous?) async {
        previous = row
        problem = nil
        busy = "Reading history…"
        defer { busy = nil }
        do {
            let request: ContinuationRequest
            if let prompt = selection.prompt {
                request = .init(action: "edit_prompt", pane: pane, session: selection.session, through: prompt)
            } else if let point = selection.point {
                switch point {
                case let .userPrompt(id):
                    request = .init(action: "prompt", pane: pane, session: selection.session, through: id)
                case let .response(id, ended):
                    request = .init(action: "response", pane: pane, session: selection.session, through: id, ended: ended)
                }
            } else if let row {
                request = .init(action: "session", workspace: workspace.workspace, id: row.id)
            } else {
                if let pane {
                    let related = try? await model.fleet.continuation(.init(action: "links", pane: pane), on: workspace.device)
                    links = related?.links ?? []
                    sourceUnavailable = related?.has_parent == true && !links.contains { $0.parent }
                }
                return
            }
            let plan = try await model.fleet.continuation(request, on: workspace.device)
            agent = (plan.agents ?? []).first { row == nil ? $0 == plan.agent : $0 != plan.agent } ?? plan.agents?.first ?? ""
            mode = row == nil ? "context" : "status"
            name = row.map { String($0.title.prefix(80)) + " · Handoff" } ?? "Alternative · \(plan.folder ?? "Chat")"
            prepared = plan
        } catch RemoteError.status(404, _) {
            problem = "History unavailable. Update the computer or refresh the original conversation."
        } catch { problem = error.localizedDescription }
    }

    private func launch(resume: Bool = false, check: Bool = false) {
        guard busy == nil, let ticket = prepared?.ticket else { return }
        if !check { resuming = resume }
        busy = "Opening chat…"
        problem = nil
        uncertain = true
        Task {
            defer { busy = nil }
            do {
                let status = ContinuationRequest(action: "status", ticket: ticket)
                let request = ContinuationRequest(action: "open", ticket: ticket, mode: resuming ? "resume" : mode, agent: resuming ? prepared?.agent : agent)
                var result = try await model.fleet.continuation(check ? status : request, on: workspace.device)
                for step in 1...40 where result.state == "opening" {
                    try await Task.sleep(for: .milliseconds(500))
                    busy = "Opening chat… \(step / 2)s"
                    result = try await model.fleet.continuation(status, on: workspace.device)
                }
                guard let pane = result.pane else {
                    uncertain = result.state == "opening"
                    problem = result.error ?? (uncertain ? "Check the existing request before starting another." : "The request has not started.")
                    if result.state == "failed" { prepared = nil }
                    return
                }
                let key = PaneKey(device: workspace.device, pane: pane)
                launched = key
                if !resuming { try await model.fleet.rename(key, to: name) }
                open(key, resuming ? previous?.title ?? "Chat" : name, nil)
            } catch RemoteError.status(404, _) where launched == nil {
                expired = true
                problem = "Request unavailable. Check the workspace for an open chat before starting again."
            } catch { problem = launched == nil ? "Opening unconfirmed. Check status after reconnecting." : "Chat opened, but its name could not be saved." }
        }
    }
}

struct ConversationSheets: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(ChatJumps.self) private var jumps: ChatJumps?
    @Environment(\.windowRoutes) private var window
    @Environment(\.routeOpener) private var opener
    @Environment(\.stackPush) private var stack
    let key: PaneKey
    let workspace: String?
    @Binding var selection: ConversationDestination?
    @State private var route: Route?

    func body(content: Content) -> some View {
        content.sheet(item: $selection, onDismiss: {
            if let route {
                self.route = nil
                LibraryNavigation.open(route, window: window, opener: opener, stack: stack, model: model)
            }
        }) { request in
            if let workspace {
                ChatContinuations(workspace: WorkspaceKey(device: key.device, workspace: workspace),
                                  pane: key.pane, selection: request) { target, title, jump in
                    guard request.finish(ifPresented: &selection) else { return }
                    if let jump { jumps?.request(jump, in: target) }
                    if target != key { route = .chat(target, title: title) }
                }
            } else {
                ContentUnavailableView("Workspace unavailable", systemImage: "folder.badge.questionmark")
            }
        }
    }
}
