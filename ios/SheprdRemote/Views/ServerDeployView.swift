import SheprdRemoteCore
import SwiftUI

/// One-tap deployment of a full persistent Sheprd server + private relay on a
/// beefy DigitalOcean droplet (up to the biggest SKUs), ready to manage from
/// your phone within ~2 minutes.
struct ServerDeployView: View {
    @Environment(AppModel.self) private var appModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var deploy = ServerDeployModel()
    @State private var showAllSizes = false
    @State private var showOptions = false
    @State private var showTokenFallback = false
    @State private var confirmingDestroy: DropletSummary?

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

                if !deploy.catalog.droplets.isEmpty {
                    activeDropletsSection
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
                    sizes: deploy.availableSizes,
                    selectedSlug: $deploy.selectedSizeSlug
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
                Button("Sign Out", role: .destructive) {
                    deploy.forgetToken()
                }
                .disabled(deploy.isDeploying)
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
                SecureField("dop_v1_…", text: $deploy.token)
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
