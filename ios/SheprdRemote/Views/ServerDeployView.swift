import SheprdRemoteCore
import SwiftUI

/// A page the Deploy Server form's rows push.
enum ServerDeployPage: Hashable {
    case size
    case region
    case details
    case agents
    case token
}

/// Deploys Sheprd and a private relay on a DigitalOcean droplet: a short
/// form whose rows each open a page, and the one next step (sign in, deploy,
/// or open the server) always at the bottom with what it costs.
struct ServerDeployView: View {
    @Environment(AppModel.self) private var appModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private let overrideDeploy: ServerDeployModel?
    @State private var path: [ServerDeployPage] = []
    @State private var confirmingDestroy: DropletSummary?

    init(deploy: ServerDeployModel? = nil) {
        self.overrideDeploy = deploy
    }

    private var deploy: ServerDeployModel {
        overrideDeploy ?? appModel.serverDeploy
    }

    var body: some View {
        NavigationStack(path: $path) {
            ScrollViewReader { proxy in
                ServerDeployForm(deploy: deploy, confirmingDestroy: $confirmingDestroy)
                    // Progress, success, and errors all show at the top.
                    .onChange(of: deploy.isDeploying) { _, deploying in
                        if deploying { scrollToTop(proxy) }
                    }
                    .onChange(of: deploy.completedServerName) { _, name in
                        if name != nil { scrollToTop(proxy) }
                    }
                    .onChange(of: deploy.deployErrorMessage) { _, error in
                        if error != nil { scrollToTop(proxy) }
                    }
            }
            .safeAreaBar(edge: .bottom) {
                ServerDeployActionBar(
                    deploy: deploy,
                    useToken: { path.append(.token) },
                    deployServer: { deploy.deploy(into: appModel) },
                    openWorkspaces: {
                        appModel.pendingTab = .workspaces
                        dismiss()
                    }
                )
            }
            .navigationTitle("Deploy Server")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(deploy.isDeploying ? "Hide" : "Close") { dismiss() }
                }
            }
            .navigationDestination(for: ServerDeployPage.self) { page in
                destination(page)
            }
        }
        .task { await deploy.loadSavedTokenAndCatalog() }
        // A saved token is done with its page.
        .onChange(of: deploy.tokenSaved) { _, saved in
            if saved, path.last == .token { path.removeLast() }
        }
        // However the sheet closes (Hide or a swipe), a running deploy
        // continues where Workspaces lists it.
        .onDisappear {
            if deploy.isDeploying { appModel.pendingTab = .workspaces }
        }
        .alert(
            confirmingDestroy.map { "Destroy \($0.name)?" } ?? "",
            isPresented: Binding(
                get: { confirmingDestroy != nil },
                set: { if !$0 { confirmingDestroy = nil } }
            ),
            presenting: confirmingDestroy
        ) { droplet in
            Button("Destroy \(droplet.name)", role: .destructive) {
                Task { await deploy.destroyDroplet(droplet) }
            }
            Button("Cancel", role: .cancel) {}
        } message: { droplet in
            Text("Permanently destroys \(droplet.sizeSlug) in \(droplet.region) on DigitalOcean and stops its billing.")
        }
    }

    @ViewBuilder
    private func destination(_ page: ServerDeployPage) -> some View {
        switch page {
        case .size: ServerDeploySizePage(deploy: deploy, done: pop)
        case .region: ServerDeployRegionPage(deploy: deploy, done: pop)
        case .details: ServerDeployDetailsPage(deploy: deploy)
        case .agents: ServerDeployAgentsPage(deploy: deploy)
        case .token: ServerDeployTokenPage(deploy: deploy)
        }
    }

    private func pop() {
        if !path.isEmpty { path.removeLast() }
    }

    private func scrollToTop(_ proxy: ScrollViewProxy) {
        withAnimation(reduceMotion ? nil : .snappy) {
            proxy.scrollTo(ServerDeployForm.top, anchor: .top)
        }
    }
}

/// What is deploying or went wrong, the choices, the servers already
/// running, and the account.
private struct ServerDeployForm: View {
    static let top = "top"

    let deploy: ServerDeployModel
    @Binding var confirmingDestroy: DropletSummary?

    var body: some View {
        List {
            Text("Sheprd and a private relay on DigitalOcean, ready in about 2 minutes.")
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 0, leading: Tokens.Space.xl, bottom: 0, trailing: Tokens.Space.xl))
                .id(Self.top)

            ServerDeployStatus(deploy: deploy)

            if !deploy.isDeploying {
                serverSection
                setupSection
            }

            ServerDeployRunningServers(deploy: deploy, confirmingDestroy: $confirmingDestroy)

            if deploy.tokenSaved, !deploy.isDeploying {
                ServerDeployAccount(deploy: deploy)
            }
        }
        .listStyle(.insetGrouped)
    }

    private var serverSection: some View {
        Section("Server") {
            NavigationLink(value: ServerDeployPage.size) {
                ServerDeployRow(
                    title: deploy.selectedSize?.preset?.title ?? deploy.selectedSizeSlug,
                    detail: deploy.selectedSize?.specs ?? "Not offered in \(deploy.regionName)",
                    symbol: "cpu.fill",
                    color: .indigo
                )
            }
            .accessibilityIdentifier("server-deploy-all-sizes")
            NavigationLink(value: ServerDeployPage.region) {
                ServerDeployRow(
                    title: deploy.regionName,
                    detail: "Region \(deploy.region)",
                    symbol: "globe.americas.fill",
                    color: .blue
                )
            }
            .accessibilityIdentifier("server-deploy-region")
        }
    }

    private var setupSection: some View {
        Section("Setup") {
            NavigationLink(value: ServerDeployPage.details) {
                ServerDeployRow(
                    title: "Name and Domain",
                    detail: [deploy.serverName, deploy.customDomain]
                        .map { $0.trimmingCharacters(in: .whitespaces) }
                        .filter { !$0.isEmpty }
                        .joined(separator: " · ")
                        .nonEmpty ?? "Named for you",
                    symbol: "person.text.rectangle.fill",
                    color: .orange
                )
            }
            .accessibilityIdentifier("server-deploy-details")
            NavigationLink(value: ServerDeployPage.agents) {
                ServerDeployRow(
                    title: "Coding Agents",
                    detail: CodingAgentChoice.allCases
                        .filter { deploy.selectedAgents.contains($0) }
                        .map(\.label)
                        .joined(separator: ", ")
                        .nonEmpty ?? "None",
                    symbol: "terminal.fill",
                    color: .gray
                )
            }
            .accessibilityIdentifier("server-deploy-agents")
            Toggle(isOn: Bindable(deploy).addRelayToPhone) {
                ServerDeployRow(
                    title: "Save Its Relay",
                    detail: "Adds it to your saved relays",
                    symbol: "antenna.radiowaves.left.and.right",
                    color: .teal
                )
            }
        }
    }
}

/// A settings row that states its value: an icon tile, a title, and a
/// footnote under it.
struct ServerDeployRow: View {
    let title: String
    let detail: String
    let symbol: String
    let color: Color

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                Text(title)
                Text(detail).font(.footnote).foregroundStyle(.secondary)
            }
        } icon: {
            SettingsIcon(symbol: symbol, color: color)
        }
    }
}

/// The one thing to do next, always in reach: sign in, deploy, or open the
/// server that is ready, under what it costs. Hidden while deploying, when
/// the steps say what is happening and the toolbar hides the sheet.
private struct ServerDeployActionBar: View {
    let deploy: ServerDeployModel
    let useToken: () -> Void
    let deployServer: () -> Void
    let openWorkspaces: () -> Void

    var body: some View {
        if !deploy.isDeploying {
            VStack(spacing: Tokens.Space.m) {
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.l) {
                        billing
                        Spacer(minLength: 0)
                        price
                    }
                    VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                        price
                        billing
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.horizontal, Tokens.Space.xs)
                buttons
            }
            .padding(.horizontal, Tokens.Space.xl)
            .padding(.vertical, Tokens.Space.m)
            // Pinned over the list, so at the largest text it would cover
            // most of it: it stops growing at the first accessibility size.
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        }
    }

    private var billing: some View {
        Text("Billed by DigitalOcean until you destroy it")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder
    private var price: some View {
        if let size = deploy.selectedSize {
            Text(deploy.price(of: size))
                .font(.headline.monospacedDigit())
        }
    }

    @ViewBuilder
    private var buttons: some View {
        if !deploy.tokenSaved, deploy.signingIn {
            wide {
                Button {} label: {
                    HStack(spacing: Tokens.Space.m) {
                        ProgressView()
                        Text("Signing In…")
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonKind(.prominent)
                .disabled(true)
                Button("Cancel") { deploy.cancelSignIn() }
                    .buttonKind(.quiet)
                    .accessibilityIdentifier("server-deploy-cancel-sign-in")
            }
        } else if !deploy.tokenSaved {
            wide {
                Button {
                    Task { await deploy.signInWithDigitalOcean() }
                } label: {
                    Text("Sign In with DigitalOcean").frame(maxWidth: .infinity)
                }
                .buttonKind(.prominent)
                .accessibilityIdentifier("server-deploy-sign-in")
                Button("Use an API Token", action: useToken)
                    .buttonKind(.quiet)
                    .accessibilityIdentifier("server-deploy-use-token")
            }
        } else if deploy.completedServerName != nil {
            wide {
                Button(action: openWorkspaces) {
                    Text("Open Workspaces").frame(maxWidth: .infinity)
                }
                .buttonKind(.prominent)
                .accessibilityIdentifier("server-deploy-open-workspaces")
                Button("Deploy Another Server") { deploy.startAnother() }.buttonKind(.quiet)
            }
        } else {
            wide {
                Button(action: deployServer) {
                    Label("Deploy Server", systemImage: "bolt.fill").frame(maxWidth: .infinity)
                }
                .buttonKind(.prominent)
                .disabled(!deploy.canDeploy || deploy.selectedSize == nil)
                .accessibilityIdentifier("server-deploy-button")
            }
        }
    }

    private func wide<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(spacing: Tokens.Space.xs) { content() }
            .controlSize(.large)
    }
}

private extension String {
    var nonEmpty: String? { isEmpty ? nil : self }
}
