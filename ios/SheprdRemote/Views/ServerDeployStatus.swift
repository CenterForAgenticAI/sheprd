import SheprdRemoteCore
import SwiftUI

/// The running deploy's steps, the server that came of it, and what went
/// wrong, at the top of the Deploy Server form.
struct ServerDeployStatus: View {
    let deploy: ServerDeployModel

    var body: some View {
        if let error = deploy.accountErrorMessage {
            banner(id: "server-deploy-account-error") {
                ServerDeployErrorBanner(title: "That Didn’t Work", message: error)
            }
        }
        if let error = deploy.deployErrorMessage {
            banner(id: "server-deploy-error") {
                ServerDeployErrorBanner(title: "Deploy Failed", message: error)
            }
        }
        if let name = deploy.completedServerName {
            banner(id: "server-deploy-completed") {
                BannerCard(
                    symbol: "checkmark.circle.fill",
                    tint: Home.AgentStatus.idle.color,
                    title: "\(name) Is Live",
                    message: deploy.completedRelayURL.map { "Paired over your private relay, \($0)." }
                        ?? "Paired with this iPhone."
                )
            }
        }
        if let step = deploy.activeStep {
            ServerDeployProgress(step: step, elapsedSeconds: deploy.elapsedSeconds) {
                deploy.cancelDeploy()
            }
        }
    }

    private func banner(id: String, @ViewBuilder _ content: () -> some View) -> some View {
        Section {
            content()
                .accessibilityIdentifier(id)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
        }
    }
}

/// What went wrong, in the blocked tone.
struct ServerDeployErrorBanner: View {
    let title: String
    let message: String

    var body: some View {
        BannerCard(
            symbol: "exclamationmark.triangle.fill",
            tint: Home.AgentStatus.blocked.color,
            title: title,
            message: message
        )
    }
}

/// The deploy's named step, how long it has run, the server's own setup
/// steps once it reports them, and a way to stop it.
private struct ServerDeployProgress: View {
    let step: ServerDeployStep
    let elapsedSeconds: Int
    let cancel: () -> Void

    @ScaledMetric(relativeTo: .subheadline) private var mark = Tokens.Icon.sm

    var body: some View {
        Section("Deploying") {
            VStack(alignment: .leading, spacing: Tokens.Space.l) {
                HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.l) {
                    Text(step.title).font(.headline)
                    Spacer(minLength: 0)
                    Text("\(elapsedSeconds)s")
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                ProgressView(value: step.progress)
                if let address {
                    Text(address).font(.footnote).foregroundStyle(.secondary)
                }
                if let steps = step.bootstrapStatus?.steps, !steps.isEmpty {
                    VStack(alignment: .leading, spacing: Tokens.Space.m) {
                        ForEach(steps) { item in
                            HStack(spacing: Tokens.Space.m) {
                                icon(item.state).frame(width: mark, height: mark)
                                Text(item.label)
                                    .font(.subheadline.weight(item.state == .running ? .semibold : .regular))
                                    .foregroundStyle(color(item.state))
                            }
                            .accessibilityElement(children: .combine)
                        }
                    }
                }
            }
            .padding(.vertical, Tokens.Space.xs)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("server-deploy-progress")
            Button("Cancel Deploy", role: .destructive, action: cancel)
        }
    }

    private var address: String? {
        switch step {
        case let .bootingAndInstalling(ip, relayURL, _), let .waitingForServer(ip, relayURL, _):
            "\(ip) · \(relayURL)"
        default:
            nil
        }
    }

    private func color(_ state: BootstrapStepState) -> Color {
        switch state {
        case .running: .primary
        case .failed: Home.AgentStatus.blocked.ink
        case .done, .pending, .unknown: .secondary
        }
    }

    @ViewBuilder
    private func icon(_ state: BootstrapStepState) -> some View {
        switch state {
        case .done:
            Image(systemName: "checkmark.circle.fill")
                .foregroundStyle(Home.AgentStatus.idle.color)
                .accessibilityLabel("Done")
        case .running:
            WorkingOrbit()
        case .failed:
            Image(systemName: "xmark.circle.fill")
                .foregroundStyle(Home.AgentStatus.blocked.color)
                .accessibilityLabel("Failed")
        case .pending, .unknown:
            Image(systemName: "circle")
                .foregroundStyle(.tertiary)
                .accessibilityLabel("Waiting")
        }
    }
}

/// The servers already on the account, each with a way to destroy it.
struct ServerDeployRunningServers: View {
    let deploy: ServerDeployModel
    @Binding var confirmingDestroy: DropletSummary?

    var body: some View {
        let droplets = deploy.catalog.droplets
        if !droplets.isEmpty {
            Section {
                ForEach(droplets) { droplet in
                    HStack(spacing: Tokens.Space.l) {
                        Label {
                            VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                                Text(droplet.name)
                                Text("\(droplet.vcpus) vCPU · \(droplet.memoryGB) GB · \(droplet.region)")
                                    .font(.footnote)
                                    .foregroundStyle(.secondary)
                                if let ip = droplet.ipv4 {
                                    Text(ip).font(.footnote.monospaced()).foregroundStyle(.secondary)
                                }
                            }
                        } icon: {
                            SettingsIcon(symbol: "server.rack", color: .gray)
                        }
                        Spacer(minLength: 0)
                        if deploy.destroyingIDs.contains(droplet.id) {
                            ProgressView().accessibilityLabel("Destroying")
                        } else {
                            Button(role: .destructive) {
                                confirmingDestroy = droplet
                            } label: {
                                Image(systemName: "trash")
                                    .frame(minWidth: Tokens.Size.tapTargetIOS, minHeight: Tokens.Size.tapTargetIOS)
                            }
                            .buttonStyle(.borderless)
                            .accessibilityLabel("Destroy \(droplet.name)")
                        }
                    }
                    .swipeActions {
                        Button("Destroy", systemImage: "trash", role: .destructive) {
                            confirmingDestroy = droplet
                        }
                    }
                }
            } header: {
                Text("Running Servers")
            } footer: {
                Text("DigitalOcean bills each one by the hour until you destroy it.")
            }
        }
    }
}

/// The DigitalOcean account: how it is signed in, Refresh, and Sign Out.
struct ServerDeployAccount: View {
    let deploy: ServerDeployModel

    var body: some View {
        Section("Account") {
            ServerDeployRow(
                title: "DigitalOcean",
                detail: deploy.loadingCatalog ? "Loading sizes and servers…"
                    : deploy.isSignedInWithOAuth ? "Signed in"
                    : "API token saved in your Keychain",
                symbol: "cloud.fill",
                color: .blue
            )
            Button {
                Task { await deploy.refreshCatalog() }
            } label: {
                if deploy.loadingCatalog {
                    HStack(spacing: Tokens.Space.m) {
                        ProgressView()
                        Text("Refreshing…")
                    }
                } else {
                    Text("Refresh")
                }
            }
            .disabled(deploy.loadingCatalog)
            Button("Sign Out", role: .destructive) { deploy.forgetToken() }
                .accessibilityIdentifier("server-deploy-sign-out")
        }
    }
}
