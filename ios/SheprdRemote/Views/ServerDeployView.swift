import SheprdRemoteCore
import SwiftUI

/// One-tap deployment of a full persistent Sheprd server + private relay on
/// DigitalOcean, Hetzner Cloud (ARM64 & x86), Linode (Akamai), or Vultr.
struct ServerDeployView: View {
    @Environment(AppModel.self) private var appModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var deploy = ServerDeployModel()
    @State private var showAllSizes = false
    @State private var showOptions = false
    @State private var showTokenFallback = false
    @State private var confirmingDestroy: ServerSummary?

    var body: some View {
        NavigationStack {
            Form {
                if let step = deploy.activeStep {
                    progressSection(step)
                }

                if let readyName = deploy.completedServerName {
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
                            Button("Done — Open Home") { dismiss() }
                                .buttonStyle(.borderedProminent)
                        }
                        .padding(.vertical, 4)
                    }
                }

                if let error = deploy.errorMessage {
                    Section {
                        Label(error, systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }

                providerSection
                accountSection
                powerSection
                regionSection
                optionsSection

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

                if !deploy.catalog.servers.isEmpty {
                    activeServersSection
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
            .sheet(isPresented: $showAllSizes) {
                AllSizesSheet(
                    provider: deploy.provider,
                    sizes: deploy.availableSizes,
                    selectedSlug: $deploy.selectedSizeSlug
                )
            }
            .alert(
                "Destroy \(confirmingDestroy?.provider.instanceNoun ?? "server")?",
                isPresented: Binding(
                    get: { confirmingDestroy != nil },
                    set: { if !$0 { confirmingDestroy = nil } }
                ),
                presenting: confirmingDestroy
            ) { server in
                Button("Destroy", role: .destructive) {
                    Task { await deploy.destroyServer(server) }
                }
                Button("Cancel", role: .cancel) {}
            } message: { server in
                Text("Permanently destroys \(server.name) (\(server.sizeSlug)) on \(server.provider.displayName) and stops billing immediately.")
            }
        }
    }

    private var providerSection: some View {
        Section {
            Picker("Provider", selection: Binding(
                get: { deploy.provider },
                set: { next in
                    showTokenFallback = (ServerProviderOAuth.availability(for: next) != .ready)
                    Task { await deploy.selectProvider(next) }
                }
            )) {
                ForEach(ServerProvider.allCases) { p in
                    Text(p.displayName).tag(p)
                }
            }
            .pickerStyle(.segmented)
            .disabled(deploy.isDeploying)
        } header: {
            Text("Cloud Provider")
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
        let provider = deploy.provider
        let avail = deploy.oauthAvailability
        return Section {
            if deploy.tokenSaved {
                HStack(spacing: 10) {
                    Image(systemName: "checkmark.seal.fill")
                        .foregroundStyle(.green)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(deploy.isSignedInWithOAuth ? "Signed in to \(provider.displayName)" : "API Token Saved")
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
                Button("Sign Out", role: .destructive) {
                    deploy.forgetToken()
                }
                .disabled(deploy.isDeploying)
            } else {
                switch avail {
                case .ready:
                    Button {
                        Task { await deploy.signInWithOAuth() }
                    } label: {
                        HStack {
                            Spacer()
                            if deploy.signingIn {
                                ProgressView().controlSize(.small)
                                Text("Signing in…").font(.headline)
                            } else {
                                Image(systemName: "person.badge.key.fill")
                                Text("Sign in with \(provider.displayName)").font(.headline)
                            }
                            Spacer()
                        }
                        .padding(.vertical, 2)
                    }
                    .disabled(deploy.signingIn || deploy.isDeploying)
                case let .needsClientID(appsURL, infoPlistKey, _):
                    VStack(alignment: .leading, spacing: 6) {
                        Text("OAuth ready — add \(infoPlistKey) in Info.plist to enable 1-tap \(provider.displayName) sign-in, or use an API token below.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Button("Open \(provider.displayName) OAuth Apps") { openURL(appsURL) }
                            .font(.caption)
                    }
                case .unsupported:
                    EmptyView()
                }
            }

            if avail == .ready {
                DisclosureGroup("Or use an API token", isExpanded: $showTokenFallback) {
                    tokenFields(provider: provider)
                }
                .disabled(deploy.isDeploying)
            } else if !deploy.tokenSaved {
                tokenFields(provider: provider)
            }
        } header: {
            Text("\(provider.displayName) Account")
        } footer: {
            Text(deploy.tokenSaved
                 ? "Ready to deploy with 1 tap."
                 : (avail == .ready
                    ? "Signs in right inside Sheprd — no API tokens to copy or paste."
                    : provider.tokenHint))
        }
    }

    @ViewBuilder
    private func tokenFields(provider: ServerProvider) -> some View {
        SecureField(provider.tokenPlaceholder, text: $deploy.token)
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

            Button("Get Token") { openURL(provider.tokensURL) }
        }
    }

    private var powerSection: some View {
        let provider = deploy.provider
        let arch = deploy.archFilter
        return Section {
            if provider.supportsArchChoice {
                Picker("Architecture", selection: Binding(
                    get: { deploy.archFilter },
                    set: { deploy.selectArchFilter($0) }
                )) {
                    ForEach(ArchFilter.allCases) { a in
                        Text(a.label).tag(a)
                    }
                }
                .pickerStyle(.segmented)
                .disabled(deploy.isDeploying)
            }

            LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 8) {
                ForEach(ServerPreset.allCases) { preset in
                    let slug = preset.slug(for: provider, arch: arch)
                    let fb = preset.fallbackSize(for: provider, arch: arch)
                    let isSelected = deploy.selectedSizeSlug == slug
                    Button {
                        deploy.selectPreset(preset)
                    } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                Text(preset.title).font(.subheadline.weight(.semibold))
                                if provider.supportsArchChoice {
                                    Spacer()
                                    Text(fb.architecture.label)
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            Text("\(fb.vcpus) vCPU · \(fb.memoryGB) GB")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            Text("~\(fb.currency.symbol)\(Int(fb.priceMonthly.rounded()))/mo")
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

            Button {
                showAllSizes = true
            } label: {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Selected: \(deploy.selectedSizeSlug)")
                            .font(.subheadline.weight(.medium))
                        if let size = deploy.selectedSize {
                            Text(size.displayLabel)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Text("All sizes (\(deploy.availableSizes.count))")
                        .font(.footnote)
                        .foregroundStyle(Color.accentColor)
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }
            }
            .disabled(deploy.isDeploying)
        } header: {
            Text("Server Size (\(provider.displayName))")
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
                TextField("Server name", text: $deploy.serverName)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .disabled(deploy.isDeploying)
                TextField("Custom domain (optional)", text: $deploy.customDomain, prompt: Text(verbatim: "box.example.org"))
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .disabled(deploy.isDeploying)
                Toggle("Add server's relay to Saved Relays", isOn: $deploy.addRelayToPhone)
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

    private var activeServersSection: some View {
        Section {
            ForEach(deploy.catalog.servers) { server in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(server.name).font(.subheadline.weight(.medium))
                        Text("\(server.sizeSlug) · \(server.vcpus) vCPU · \(server.memoryGB) GB · \(server.region)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        if let ip = server.ipv4 {
                            Text(ip).font(.caption2.monospaced()).foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    if deploy.destroyingIDs.contains(server.id) {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("Destroy", role: .destructive) {
                            confirmingDestroy = server
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }
            }
        } header: {
            Text("Running \(deploy.provider.displayName) Servers")
        } footer: {
            Text("Destroy a server when you land to stop \(deploy.provider.displayName) hourly billing immediately.")
        }
    }
}

private struct AllSizesSheet: View {
    @Environment(\.dismiss) private var dismiss
    let provider: ServerProvider
    let sizes: [ServerSize]
    @Binding var selectedSlug: String
    @State private var query = ""

    private var filtered: [ServerSize] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return sizes }
        return sizes.filter {
            $0.slug.lowercased().contains(q)
                || $0.tier.lowercased().contains(q)
                || $0.architecture.label.lowercased().contains(q)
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
            .searchable(text: $query, prompt: "Search vCPU, RAM, arch, or slug")
            .navigationTitle("All \(provider.displayName) Sizes")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}
