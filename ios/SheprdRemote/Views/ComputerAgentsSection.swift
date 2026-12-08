import SheprdRemoteCore
import SwiftUI

/// Installed and missing ACP coding agents on one paired computer, with
/// one-tap installation and headless sign-in / API-key entry (`GET /api/v2/agents`).
struct ComputerAgentsSection: View {
    @Environment(AppModel.self) private var model
    let device: String
    let name: String

    @State private var status: ManagedAgentsStatus?
    @State private var loading = false
    @State private var unsupported = false
    @State private var problem: String?
    /// Optimistic set of agent IDs whose install button was just tapped.
    @State private var startingInstalls: Set<String> = []
    /// Agent currently opened in the sign-in sheet.
    @State private var authAgentID: String?
    /// Tracks whether an auth flow started inside the sheet so we can show confirmation once signed in.
    @State private var authInFlight = false
    @State private var authCompletedName: String?

    private var machine: Fleet.Machine? { model.fleet.machines.first { $0.id == device } }
    private var online: Bool { if case .online = machine?.status { true } else { false } }

    var body: some View {
        if online || status != nil {
            Section {
                if unsupported {
                    Text("Update Sheprd on \(name) to install or sign in to coding agents from this device.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                } else if let agents = status?.agents, !agents.isEmpty {
                    ForEach(agents) { agent in
                        agentRow(agent)
                    }
                } else if loading {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text("Checking coding agents…")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                } else if !online {
                    Text("\(name) is offline. Connect to manage its coding agents.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }

                if let problem {
                    Label(problem, systemImage: "exclamationmark.triangle.fill")
                        .font(.footnote)
                        .foregroundStyle(.red)
                }
            } header: {
                HStack {
                    Text("Coding Agents")
                    Spacer()
                    if online && !unsupported {
                        Button {
                            Task { await refresh() }
                        } label: {
                            Image(systemName: "arrow.clockwise")
                                .font(.caption.weight(.semibold))
                        }
                        .accessibilityLabel("Refresh coding agents")
                        .disabled(loading)
                    }
                }
            } footer: {
                if !unsupported {
                    Text("Install missing ACP coding agents or sign in to them directly on \(name).")
                }
            }
            .task(id: online) { await follow() }
            .sheet(
                isPresented: Binding(
                    get: { authAgentID != nil },
                    set: { if !$0 { dismissAuthSheet() } }
                )
            ) {
                authSheet
            }
        }
    }

    private func agentRow(_ agent: ManagedAgent) -> some View {
        let isInstalling = agent.install.stage == .installing || startingInstalls.contains(agent.id)
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(agent.name)
                        .font(.subheadline.weight(.semibold))
                    statusSubtitle(agent, isInstalling: isInstalling)
                }
                Spacer()
                if isInstalling {
                    ProgressView().controlSize(.small)
                } else if agent.installed {
                    if !agent.authMethods.isEmpty {
                        Button(agent.authenticated ? "Re-auth" : "Sign In") {
                            openAuth(for: agent)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .tint(agent.authenticated ? .secondary : .accentColor)
                        .disabled(!online)
                    }
                } else if agent.installable {
                    Button(agent.install.stage == .failed ? "Retry" : "Install") {
                        install(agent)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(!online)
                }
            }

            if agent.install.stage == .failed, let detail = agent.install.detail, !detail.isEmpty {
                Label(detail, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
        .padding(.vertical, 2)
    }

    @ViewBuilder
    private func statusSubtitle(_ agent: ManagedAgent, isInstalling: Bool) -> some View {
        if isInstalling {
            Text(agent.install.detail ?? "Installing \(agent.name)…")
                .font(.caption)
                .foregroundStyle(.secondary)
        } else if agent.installed {
            if case .inProgress = agent.auth?.state {
                Label("Signing in…", systemImage: "person.badge.key.fill")
                    .font(.caption)
                    .foregroundStyle(Color.accentColor)
            } else if agent.authenticated {
                Label("Installed · Signed in", systemImage: "checkmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(.green)
            } else {
                Label("Installed · Sign in required", systemImage: "exclamationmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(.orange)
            }
        } else {
            Text("Not installed")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var authSheet: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if let doneName = authCompletedName {
                        VStack(alignment: .leading, spacing: 8) {
                            Label("Signed in to \(doneName)", systemImage: "checkmark.circle.fill")
                                .font(.headline)
                                .foregroundStyle(.green)
                            Text("\(doneName) is now ready to use on \(name).")
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                            Button("Done") { dismissAuthSheet() }
                                .buttonStyle(.borderedProminent)
                        }
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
                        .padding(.horizontal, 14)
                    } else if let agent = currentAuthAgent {
                        let prompt = agent.auth ?? agent.initialAuthPrompt
                        AgentAuthCard(auth: prompt) { command in
                            handleAuthCommand(command, for: agent.id)
                        }
                    } else {
                        ProgressView("Loading sign-in options…")
                            .padding(.top, 40)
                    }

                    if let problem {
                        Label(problem, systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote)
                            .foregroundStyle(.red)
                            .padding(.horizontal, 16)
                    }
                }
                .padding(.vertical, 16)
            }
            .navigationTitle(currentAuthAgent.map { "Sign in to \($0.name)" } ?? "Agent Sign-In")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismissAuthSheet() }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }

    private var currentAuthAgent: ManagedAgent? {
        guard let id = authAgentID else { return nil }
        return status?.agents.first { $0.id == id }
    }

    private func openAuth(for agent: ManagedAgent) {
        problem = nil
        authCompletedName = nil
        authInFlight = agent.auth != nil
        authAgentID = agent.id
    }

    private func dismissAuthSheet() {
        authAgentID = nil
        authInFlight = false
        authCompletedName = nil
    }

    private func install(_ agent: ManagedAgent) {
        problem = nil
        startingInstalls.insert(agent.id)
        Task {
            do {
                let updated = try await model.fleet.call(device) { client, token in
                    try await client.installComputerAgent(agent.id, bearer: token)
                }
                status = updated
            } catch {
                problem = error.localizedDescription
            }
            startingInstalls.remove(agent.id)
        }
    }

    private func handleAuthCommand(_ command: ChatCommand, for agentID: String) {
        problem = nil
        Task {
            do {
                let updated: ManagedAgentsStatus
                switch command {
                case let .startAuth(methodID):
                    authInFlight = true
                    updated = try await model.fleet.call(device) { client, token in
                        try await client.startComputerAgentAuth(agentID, methodID: methodID, bearer: token)
                    }
                case let .submitAuthCode(value):
                    authInFlight = true
                    updated = try await model.fleet.call(device) { client, token in
                        try await client.submitComputerAgentAuth(agentID, code: value, bearer: token)
                    }
                case .cancelAuth:
                    authInFlight = false
                    updated = try await model.fleet.call(device) { client, token in
                        try await client.cancelComputerAgentAuth(agentID, bearer: token)
                    }
                default:
                    return
                }
                applyStatus(updated)
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    private func follow() async {
        guard online else { return }
        while !Task.isCancelled {
            await refresh()
            let active = status?.hasActiveWork == true || authAgentID != nil || !startingInstalls.isEmpty
            try? await Task.sleep(for: .milliseconds(active ? 1500 : 8000))
        }
    }

    private func refresh() async {
        guard online else { return }
        if status == nil { loading = true }
        defer { loading = false }
        do {
            let latest = try await model.fleet.call(device) { client, token in
                try await client.computerAgents(bearer: token)
            }
            unsupported = false
            problem = nil
            applyStatus(latest)
        } catch RemoteError.status(404, _) {
            unsupported = true
            status = nil
        } catch {
            // Transient disconnect while polling: keep last snapshot.
        }
    }

    private func applyStatus(_ latest: ManagedAgentsStatus) {
        status = latest
        // Clear optimistic markers once server reports non-idle or installed.
        for agent in latest.agents where agent.installed || agent.install.stage != .idle {
            startingInstalls.remove(agent.id)
        }
        // If an auth flow started in the sheet just finished cleanly, celebrate.
        if authInFlight, let id = authAgentID,
           let agent = latest.agents.first(where: { $0.id == id }),
           agent.auth == nil, agent.authenticated
        {
            authInFlight = false
            authCompletedName = agent.name
        }
    }
}
