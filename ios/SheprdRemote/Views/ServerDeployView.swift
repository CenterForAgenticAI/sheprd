import SheprdRemoteCore
import SwiftUI

/// One-tap deployment of a full persistent Sheprd server + private relay on a
/// beefy DigitalOcean droplet (up to the biggest SKUs), ready to manage from
/// your phone within ~2 minutes.
struct ServerDeployView: View {
    private enum ScrollAnchor: Hashable {
        case accountError
        case deployProgress
        case deployCompleted
        case deployError
    }

    @Environment(AppModel.self) private var appModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private let overrideDeploy: ServerDeployModel?
    @State private var showAllSizes = false
    @State private var showOptions = false
    @State private var showTokenFallback = false
    @State private var confirmingDestroy: DropletSummary?
    @State private var scrollTask: Task<Void, Never>?

    init(deploy: ServerDeployModel? = nil) {
        self.overrideDeploy = deploy
    }

    private var deploy: ServerDeployModel {
        overrideDeploy ?? appModel.serverDeploy
    }

    var body: some View {
        NavigationStack {
            ScrollViewReader { proxy in
                Form {
                    accountSection

                    if let error = deploy.accountErrorMessage {
                        errorSection(error, anchor: .accountError, accessibilityID: "server-deploy-account-error")
                    }

                    powerSection
                    regionSection
                    optionsSection

                    deployButtonSection

                    if let step = deploy.activeStep {
                        progressSection(step)
                    }

                    if let readyName = deploy.completedServerName {
                        completedSection(readyName)
                    }

                    if let error = deploy.deployErrorMessage {
                        errorSection(error, anchor: .deployError, accessibilityID: "server-deploy-error")
                    }

                    if !deploy.catalog.droplets.isEmpty {
                        activeDropletsSection
                    }

                    if deploy.tokenSaved {
                        signOutSection
                    }
                }
                .onChange(of: deploy.isDeploying) { _, deploying in
                    if deploying { scrollTo(.deployProgress, using: proxy) }
                }
                .onChange(of: deploy.completedServerName) { _, readyName in
                    if readyName != nil { scrollTo(.deployCompleted, using: proxy) }
                }
                .onChange(of: deploy.deployErrorMessage) { _, error in
                    if error != nil { scrollTo(.deployError, using: proxy) }
                }
                .onDisappear {
                    scrollTask?.cancel()
                    scrollTask = nil
                }
            }
            .navigationTitle("Deploy Server")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(deploy.isDeploying ? "Hide" : "Close") { dismiss() }
                }
            }
            .task { await deploy.loadSavedTokenAndCatalog() }
            // However the sheet closes (Hide or a swipe), a running deploy
            // continues where Workspaces lists it.
            .onDisappear {
                if deploy.isDeploying { appModel.pendingTab = .workspaces }
            }
            .sheet(isPresented: $showAllSizes) {
                AllSizesSheet(
                    sizes: deploy.availableSizes,
                    selectedSlug: Bindable(deploy).selectedSizeSlug
                )
            }
            .alert(
                "Destroy droplet?",
                isPresented: Binding(
                    get: { confirmingDestroy != nil },
                    set: { if !$0 { confirmingDestroy = nil } }
                ),
                presenting: confirmingDestroy
            ) { droplet in
                Button("Destroy", role: .destructive) {
                    Task { await deploy.destroyDroplet(droplet) }
                }
                Button("Cancel", role: .cancel) {}
            } message: { droplet in
                Text("Permanently destroys \(droplet.name) (\(droplet.sizeSlug)) on DigitalOcean and stops billing immediately.")
            }
        }
    }

    private func scrollTo(_ anchor: ScrollAnchor, using proxy: ScrollViewProxy) {
        scrollTask?.cancel()
        scrollTask = Task { @MainActor in
            // Let SwiftUI insert the status section under the Deploy button
            // before scrolling it into view.
            try? await Task.sleep(for: .milliseconds(50))
            guard !Task.isCancelled else { return }
            withAnimation(reduceMotion ? nil : .snappy) {
                proxy.scrollTo(anchor, anchor: .bottom)
            }
        }
    }

    private var deployButtonSection: some View {
        Section {
            Button {
                deploy.deploy(into: appModel)
            } label: {
                HStack {
                    Spacer()
                    Label(
                        deploy.isDeploying ? "Deploying…" : "Deploy Sheprd Server",
                        systemImage: "bolt.horizontal.circle.fill"
                    )
                    .font(.headline)
                    Spacer()
                }
                .padding(.vertical, 4)
            }
            .accessibilityIdentifier("server-deploy-button")
            .disabled(deploy.isDeploying || !deploy.hasAccount)
            .listRowBackground(
                (deploy.isDeploying || !deploy.hasAccount)
                    ? Color.accentColor.opacity(0.35)
                    : Color.accentColor
            )
            .foregroundStyle(.white)
        } footer: {
            Text("Deploys full Sheprd (herdr-core, sheprd-acp, remote control) plus your own private QUIC + WebSocket relay with automatic HTTPS and zero-touch encrypted pairing.")
        }
    }

    private func completedSection(_ readyName: String) -> some View {
        Section {
            VStack(alignment: .leading, spacing: 8) {
                Label("\(readyName) is live!", systemImage: "checkmark.circle.fill")
                    .font(.headline)
                    .foregroundStyle(.green)
                if let relay = deploy.completedRelayURL {
                    Text("Paired over your private relay (\(relay)). Ready for chats and terminals.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                Button("Done — Open Workspaces") {
                    appModel.pendingTab = .workspaces
                    dismiss()
                }
                    .buttonStyle(.borderedProminent)
            }
            .padding(.vertical, 4)
            .id(ScrollAnchor.deployCompleted)
            .accessibilityIdentifier("server-deploy-completed")
        }
    }

    private func errorSection(_ error: String, anchor: ScrollAnchor, accessibilityID: String) -> some View {
        Section {
            Label(error, systemImage: "exclamationmark.triangle.fill")
                .font(.footnote)
                .foregroundStyle(.red)
                .id(anchor)
                .accessibilityIdentifier(accessibilityID)
        }
    }

    private func progressSection(_ step: ServerDeployStep) -> some View {
        Section("Deploying") {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(step.title).font(.subheadline.weight(.semibold))
                    Spacer()
                    Text("\(deploy.elapsedSeconds)s")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                ProgressView(value: step.progress)
                if case let .bootingAndInstalling(ip, relayURL, _) = step {
                    Text("IP \(ip) · \(relayURL)").font(.caption).foregroundStyle(.secondary)
                } else if case let .waitingForServer(ip, relayURL, _) = step {
                    Text("IP \(ip) · \(relayURL)").font(.caption).foregroundStyle(.secondary)
                }
                if let status = step.bootstrapStatus, !status.steps.isEmpty {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(status.steps, id: \.id) { (item: BootstrapStep) in
                            HStack(spacing: 8) {
                                bootstrapStepIcon(item.state)
                                Text(item.label)
                                    .font(.caption)
                                    .foregroundStyle(bootstrapStepColor(item.state))
                            }
                        }
                    }
                    .padding(.top, 2)
                }
                Button("Cancel Deploy", role: .destructive) {
                    deploy.cancelDeploy()
                }
                .font(.footnote)
            }
            .padding(.vertical, 4)
            .id(ScrollAnchor.deployProgress)
            .accessibilityIdentifier("server-deploy-progress")
        }
    }

    private func bootstrapStepColor(_ state: BootstrapStepState) -> Color {
        switch state {
        case .running: .primary
        case .failed: .red
        case .done, .pending, .unknown: .secondary
        }
    }

    @ViewBuilder
    private func bootstrapStepIcon(_ state: BootstrapStepState) -> some View {
        switch state {
        case .done:
            Image(systemName: "checkmark.circle.fill")
                .font(.caption)
                .foregroundStyle(.green)
        case .running:
            ProgressView()
                .controlSize(.mini)
                .frame(width: 14, height: 14)
        case .failed:
            Image(systemName: "xmark.circle.fill")
                .font(.caption)
                .foregroundStyle(.red)
        case .pending, .unknown:
            Image(systemName: "circle")
                .font(.caption)
                .foregroundStyle(.tertiary)
        }
    }

    private var accountSection: some View {
        Section {
            if deploy.tokenSaved {
                HStack(spacing: 10) {
                    Image(systemName: "checkmark.seal.fill")
                        .foregroundStyle(.green)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(deploy.isSignedInWithOAuth ? "Signed in to DigitalOcean" : "API Token Saved")
                            .font(.subheadline.weight(.semibold))
                        Text("Saved in your iPhone Keychain.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if deploy.loadingCatalog {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("Refresh") {
                            Task { await deploy.refreshCatalog() }
                        }
                        .font(.subheadline)
                        .disabled(deploy.isDeploying)
                    }
                }
            } else {
                Button {
                    Task { await deploy.signInWithDigitalOcean() }
                } label: {
                    HStack {
                        Spacer()
                        if deploy.signingIn {
                            ProgressView().controlSize(.small)
                            Text("Signing in…").font(.headline)
                        } else {
                            Image(systemName: "person.badge.key.fill")
                            Text("Sign in with DigitalOcean").font(.headline)
                        }
                        Spacer()
                    }
                    .padding(.vertical, 2)
                }
                .disabled(deploy.signingIn || deploy.isDeploying)
            }

            DisclosureGroup("Or use an API token", isExpanded: $showTokenFallback) {
                SecureField("dop_v1_…", text: Bindable(deploy).token)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .disabled(deploy.isDeploying)
                HStack {
                    Button {
                        Task { await deploy.saveTokenAndRefresh() }
                    } label: {
                        if deploy.loadingCatalog {
                            HStack(spacing: 6) {
                                ProgressView().controlSize(.small)
                                Text("Loading sizes…")
                            }
                        } else {
                            Text("Save & Load Sizes")
                        }
                    }
                    .disabled(deploy.loadingCatalog || deploy.isDeploying || deploy.token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                    Spacer()

                    Button("Get Token") { openURL(DigitalOceanConstants.tokensURL) }
                }
            }
            .disabled(deploy.isDeploying)
        } header: {
            Text("DigitalOcean Account")
        } footer: {
            Text(deploy.tokenSaved
                 ? "Ready to deploy with 1 tap. OAuth tokens refresh automatically."
                 : "Signs in right inside Sheprd — no API tokens to copy or paste.")
        }
    }

    private var powerSection: some View {
        Section {
            LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 8) {
                ForEach(ServerPreset.allCases) { preset in
                    let isSelected = deploy.selectedSizeSlug == preset.slug
                    Button {
                        deploy.selectPreset(preset)
                    } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(preset.title).font(.subheadline.weight(.semibold))
                            Text("\(preset.vcpus) vCPU · \(preset.memoryGB) GB")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            Text("~$\(preset.estMonthlyUSD)/mo")
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(10)
                        .background(
                            RoundedRectangle(cornerRadius: 10)
                                .fill(isSelected ? Color.accentColor.opacity(0.14) : Color(.secondarySystemGroupedBackground))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 10)
                                .stroke(isSelected ? Color.accentColor : Color.secondary.opacity(0.25), lineWidth: isSelected ? 1.5 : 1)
                        )
                    }
                    .buttonStyle(.plain)
                    .disabled(deploy.isDeploying)
                }
            }
            .listRowInsets(EdgeInsets(top: 8, leading: 12, bottom: 8, trailing: 12))

            VStack(alignment: .leading, spacing: 2) {
                Text("Selected: \(deploy.selectedSizeSlug)")
                    .font(.subheadline.weight(.medium))
                if let size = deploy.selectedSize {
                    Text(size.displayLabel)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            Button {
                showAllSizes = true
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: "square.grid.2x2")
                        .font(.subheadline.weight(.semibold))
                    Text("Browse All Sizes (\(deploy.availableSizes.count))")
                        .font(.subheadline.weight(.semibold))
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .opacity(0.8)
                }
                .foregroundStyle(Color.accentColor)
                .padding(.vertical, 4)
            }
            .accessibilityIdentifier("server-deploy-all-sizes")
            .listRowBackground(Color.accentColor.opacity(0.14))
            .disabled(deploy.isDeploying)
        } header: {
            Text("Server Size (up to biggest droplets)")
        }
    }

    private var regionSection: some View {
        Section("Region") {
            Picker("Datacenter", selection: Binding(
                get: { deploy.region },
                set: { deploy.selectRegion($0) }
            )) {
                ForEach(deploy.catalog.regions) { region in
                    Text("\(region.name) (\(region.slug))").tag(region.slug)
                }
            }
            .disabled(deploy.isDeploying)
        }
    }

    private var optionsSection: some View {
        Section {
            DisclosureGroup("Options (name, coding agents, domain)", isExpanded: $showOptions) {
                TextField("Server name", text: Bindable(deploy).serverName)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .disabled(deploy.isDeploying)
                TextField("Custom domain (optional)", text: Bindable(deploy).customDomain, prompt: Text(verbatim: "box.example.org"))
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .disabled(deploy.isDeploying)
                Toggle("Add server's relay to Saved Relays", isOn: Bindable(deploy).addRelayToPhone)
                    .disabled(deploy.isDeploying)
                ForEach(CodingAgentChoice.allCases) { agent in
                    Toggle("Install \(agent.label)", isOn: Binding(
                        get: { deploy.selectedAgents.contains(agent) },
                        set: { on in
                            if on { deploy.selectedAgents.insert(agent) }
                            else { deploy.selectedAgents.remove(agent) }
                        }
                    ))
                    .disabled(deploy.isDeploying)
                }
            }
        }
    }

    private var activeDropletsSection: some View {
        Section {
            ForEach(deploy.catalog.droplets) { droplet in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(droplet.name).font(.subheadline.weight(.medium))
                        Text("\(droplet.sizeSlug) · \(droplet.vcpus) vCPU · \(droplet.memoryGB) GB · \(droplet.region)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        if let ip = droplet.ipv4 {
                            Text(ip).font(.caption2.monospaced()).foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    if deploy.destroyingIDs.contains(droplet.id) {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("Destroy", role: .destructive) {
                            confirmingDestroy = droplet
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }
            }
        } header: {
            Text("Running Sheprd Servers")
        } footer: {
            Text("Destroy a server when you land to stop DigitalOcean hourly billing immediately.")
        }
    }

    private var signOutSection: some View {
        Section {
            Button(role: .destructive) {
                deploy.forgetToken()
            } label: {
                HStack {
                    Spacer()
                    Label("Sign Out", systemImage: "rectangle.portrait.and.arrow.right")
                        .font(.headline)
                    Spacer()
                }
                .foregroundStyle(.white)
                .padding(.vertical, 4)
            }
            .accessibilityIdentifier("server-deploy-sign-out")
            .disabled(deploy.isDeploying)
            .listRowBackground(
                deploy.isDeploying
                    ? Color.red.opacity(0.35)
                    : Color.red
            )
            .tint(.white)
        }
    }
}

private struct AllSizesSheet: View {
    @Environment(\.dismiss) private var dismiss
    let sizes: [DropletSize]
    @Binding var selectedSlug: String
    @State private var query = ""

    private var filtered: [DropletSize] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return sizes }
        return sizes.filter {
            $0.slug.lowercased().contains(q)
                || $0.tier.lowercased().contains(q)
                || "\($0.vcpus) vcpu".contains(q)
                || "\($0.memoryGB) gb".contains(q)
        }
    }

    var body: some View {
        NavigationStack {
            List(filtered) { size in
                Button {
                    selectedSlug = size.slug
                    dismiss()
                } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(spacing: 6) {
                                Text(size.slug).font(.subheadline.weight(.semibold))
                                Text(size.tier)
                                    .font(.caption2)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Color.secondary.opacity(0.15), in: Capsule())
                            }
                            Text(size.displayLabel)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                        if selectedSlug == size.slug {
                            Image(systemName: "checkmark").foregroundStyle(Color.accentColor)
                        }
                    }
                }
                .foregroundStyle(.primary)
            }
            .searchable(text: $query, prompt: "Search vCPU, RAM, or slug")
            .navigationTitle("All Droplet Sizes")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}
