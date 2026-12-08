import SheprdRemoteCore
import SwiftUI

/// Observable state and actions for installing and signing into ACP coding
/// agents on one paired computer (`GET /api/v2/agents`). Held by
/// `ComputerScreen` so the sign-in sheet can attach to the outer `List`
/// (SwiftUI ignores `.sheet` attached directly to a `Section`).
@Observable
@MainActor
final class ComputerAgentsController {
    var status: ManagedAgentsStatus?
    var loading = false
    var unsupported = false
    var problem: String?
    /// Optimistic set of agent IDs whose install button was just tapped.
    var startingInstalls: Set<String> = []
    /// Agent currently opened in the sign-in sheet.
    var authAgentID: String?
    /// Tracks whether an auth flow started inside the sheet so we can confirm once signed in.
    var authInFlight = false
    var authCompletedName: String?

    var currentAuthAgent: ManagedAgent? {
        guard let id = authAgentID else { return nil }
        return status?.agents.first { $0.id == id }
    }

    func openAuth(for agent: ManagedAgent) {
        problem = nil
        authCompletedName = nil
        authInFlight = agent.auth != nil
        authAgentID = agent.id
    }

    func dismissAuthSheet() {
        authAgentID = nil
        authInFlight = false
        authCompletedName = nil
    }

    func install(_ agent: ManagedAgent, device: String, model: AppModel) {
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

    func handleAuthCommand(_ command: ChatCommand, for agentID: String, device: String, model: AppModel) {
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

    func follow(device: String, online: Bool, model: AppModel) async {
        guard online else { return }
        while !Task.isCancelled {
            await refresh(device: device, online: online, model: model)
            let active = status?.hasActiveWork == true || authAgentID != nil || !startingInstalls.isEmpty
            try? await Task.sleep(for: .milliseconds(active ? 1500 : 8000))
        }
    }

    func refresh(device: String, online: Bool, model: AppModel) async {
        guard online else { return }
        if let demo = DemoFleet.managedAgents(for: device) {
            unsupported = false
            problem = nil
            applyStatus(demo)
            return
        }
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
        for agent in latest.agents where agent.installed || agent.install.stage != .idle {
            startingInstalls.remove(agent.id)
        }
        if authInFlight, let id = authAgentID,
           let agent = latest.agents.first(where: { $0.id == id }),
           agent.auth == nil, agent.authenticated
        {
            authInFlight = false
            authCompletedName = agent.name
        }
    }
}

/// Installed and missing ACP coding agents on one paired computer, with
/// one-tap installation and headless sign-in / API-key entry (`GET /api/v2/agents`).
struct ComputerAgentsSection: View {
    @Environment(AppModel.self) private var model
    let device: String
    let name: String
    var controller: ComputerAgentsController

    private var machine: Fleet.Machine? { model.fleet.machines.first { $0.id == device } }
    private var online: Bool { if case .online = machine?.status { true } else { false } }

    var body: some View {
        if online || controller.status != nil {
            Section {
                if controller.unsupported {
                    Text("Update Sheprd on \(name) to install or sign in to coding agents from this device.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                } else if let agents = controller.status?.agents, !agents.isEmpty {
                    ForEach(agents) { agent in
                        agentRow(agent)
                    }
                } else if controller.loading {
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

                if let problem = controller.problem {
                    Label(problem, systemImage: "exclamationmark.triangle.fill")
                        .font(.footnote)
                        .foregroundStyle(.red)
                }
            } header: {
                HStack {
                    Text("Coding Agents")
                    Spacer()
                    if online && !controller.unsupported {
                        Button {
                            Task { await controller.refresh(device: device, online: online, model: model) }
                        } label: {
                            Image(systemName: "arrow.clockwise")
                                .font(.caption.weight(.semibold))
                        }
                        .accessibilityLabel("Refresh coding agents")
                        .disabled(controller.loading)
                    }
                }
            } footer: {
                if !controller.unsupported {
                    Text("Install missing ACP coding agents or sign in to them directly on \(name).")
                }
            }
            .task(id: online) {
                await controller.follow(device: device, online: online, model: model)
            }
        }
    }

    private func agentRow(_ agent: ManagedAgent) -> some View {
        let isInstalling = agent.install.stage == .installing || controller.startingInstalls.contains(agent.id)
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(agent.name)
                        .font(.subheadline.weight(.semibold))
                    statusSubtitle(agent, isInstalling: isInstalling)
                }
                Spacer(minLength: 8)
                if isInstalling {
                    ProgressView().controlSize(.small)
                } else if agent.installed {
                    if !agent.authMethods.isEmpty {
                        Button(agent.authenticated ? "Re-auth" : "Sign In") {
                            controller.openAuth(for: agent)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .tint(agent.authenticated ? .secondary : .accentColor)
                        .disabled(!online)
                    }
                } else if agent.installable {
                    Button(agent.install.stage == .failed ? "Retry" : "Install") {
                        controller.install(agent, device: device, model: model)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(!online)
                }
            }

            if agent.install.stage == .failed, let detail = agent.install.detail, !detail.isEmpty {
                HStack(spacing: 5) {
                    Image(systemName: "exclamationmark.triangle.fill")
                    Text(detail)
                }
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
                HStack(spacing: 5) {
                    Image(systemName: "person.badge.key.fill")
                    Text("Signing in…")
                }
                .font(.caption)
                .foregroundStyle(Color.accentColor)
            } else if agent.authenticated {
                HStack(spacing: 5) {
                    Image(systemName: "checkmark.circle.fill")
                    Text("Installed · Signed in")
                }
                .font(.caption)
                .foregroundStyle(.green)
            } else {
                HStack(spacing: 5) {
                    Image(systemName: "exclamationmark.circle.fill")
                    Text("Installed · Sign in required")
                }
                .font(.caption)
                .foregroundStyle(.orange)
            }
        } else {
            Text("Not installed")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}

private struct ComputerAgentsAuthSheetModifier: ViewModifier {
    @Environment(AppModel.self) private var model
    var controller: ComputerAgentsController
    let device: String
    let name: String

    func body(content: Content) -> some View {
        content.sheet(
            isPresented: Binding(
                get: { controller.authAgentID != nil },
                set: { if !$0 { controller.dismissAuthSheet() } }
            )
        ) {
            NavigationStack {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        if let doneName = controller.authCompletedName {
                            VStack(alignment: .leading, spacing: 8) {
                                Label("Signed in to \(doneName)", systemImage: "checkmark.circle.fill")
                                    .font(.headline)
                                    .foregroundStyle(.green)
                                Text("\(doneName) is now ready to use on \(name).")
                                    .font(.footnote)
                                    .foregroundStyle(.secondary)
                                Button("Done") { controller.dismissAuthSheet() }
                                    .buttonStyle(.borderedProminent)
                            }
                            .padding(16)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
                            .padding(.horizontal, 14)
                        } else if let agent = controller.currentAuthAgent {
                            let prompt = agent.auth ?? agent.initialAuthPrompt
                            AgentAuthCard(auth: prompt) { command in
                                controller.handleAuthCommand(command, for: agent.id, device: device, model: model)
                            }
                        } else {
                            ProgressView("Loading sign-in options…")
                                .padding(.top, 40)
                        }

                        if let problem = controller.problem {
                            Label(problem, systemImage: "exclamationmark.triangle.fill")
                                .font(.footnote)
                                .foregroundStyle(.red)
                                .padding(.horizontal, 16)
                        }
                    }
                    .padding(.vertical, 16)
                }
                .navigationTitle(controller.currentAuthAgent.map { "Sign in to \($0.name)" } ?? "Agent Sign-In")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Done") { controller.dismissAuthSheet() }
                    }
                }
            }
            .presentationDetents([.medium, .large])
            .presentationDragIndicator(.visible)
        }
    }
}

extension View {
    func computerAgentsAuthSheet(
        controller: ComputerAgentsController,
        device: String,
        name: String
    ) -> some View {
        modifier(ComputerAgentsAuthSheetModifier(controller: controller, device: device, name: name))
    }
}
