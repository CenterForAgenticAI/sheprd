import AuthenticationServices
import Foundation
import SheprdRemoteCore
import UIKit

/// Coordinates multi-provider cloud authentication (OAuth 2.0 via in-app
/// `ASWebAuthenticationSession` for DigitalOcean, Linode, and Vultr, plus
/// Keychain-stored API tokens for all 4 including Hetzner), live server catalog
/// loading (including Hetzner ARM64 & x86), parallel server + relay deployment,
/// and zero-touch encrypted pairing into `AppModel`.
@MainActor
@Observable
final class ServerDeployModel {
    var provider: ServerProvider = .digitalOcean
    var archFilter: ArchFilter = .all

    var token = ""
    private(set) var storedAuth: DigitalOceanStoredAuth?
    private(set) var signingIn = false
    private(set) var loadingCatalog = false
    private(set) var catalog = ServerCatalog()

    var preset: ServerPreset = .fast
    var selectedSizeSlug = ServerPreset.fast.slug(for: .digitalOcean, arch: .all)
    var region = ServerProvider.digitalOcean.defaultRegion
    var serverName = ServerCloudInit.defaultServerName(region: ServerProvider.digitalOcean.defaultRegion)
    var customDomain = ""
    var selectedAgents: Set<CodingAgentChoice> = [.claude, .codex]
    var addRelayToPhone = true

    private(set) var activeStep: ServerDeployStep?
    private(set) var elapsedSeconds = 0
    private(set) var completedServerName: String?
    private(set) var completedRelayURL: String?
    private(set) var errorMessage: String?
    private(set) var destroyingIDs: Set<String> = []

    private var deployTask: Task<Void, Never>?
    private var deployGeneration: UInt64 = 0
    private var loadGeneration: UInt64 = 0
    private var timerTask: Task<Void, Never>?
    private var authAnchor: WebAuthAnchor?
    private let oauth = ServerProviderOAuth()
    private let poller = BootstrapPoller()

    var isDeploying: Bool { activeStep != nil }
    var tokenSaved: Bool { storedAuth != nil }
    var isSignedInWithOAuth: Bool { storedAuth?.isOAuth == true }
    var oauthAvailability: ProviderOAuthAvailability {
        ServerProviderOAuth.availability(for: provider)
    }
    var hasAccount: Bool {
        storedAuth != nil || !token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var availableSizes: [ServerSize] {
        let live = DropletSizing.sizes(in: region, from: catalog.sizes, arch: archFilter)
        return live.isEmpty
            ? ServerPreset.allCases.map { $0.fallbackSize(for: provider, arch: archFilter) }
            : live
    }

    var selectedSize: ServerSize? {
        availableSizes.first(where: { $0.slug == selectedSizeSlug })
    }

    func selectProvider(_ next: ServerProvider) async {
        guard next != provider, !isDeploying else { return }
        provider = next
        archFilter = .all
        storedAuth = nil
        token = ""
        errorMessage = nil
        region = next.defaultRegion
        preset = .fast
        selectedSizeSlug = ServerPreset.fast.slug(for: next, arch: .all)
        serverName = ServerCloudInit.defaultServerName(region: next.defaultRegion)
        catalog = ServerCatalog(regions: ServerRegion.defaults(for: next))
        destroyingIDs = []
        await loadSavedTokenAndCatalog()
    }

    func selectArchFilter(_ next: ArchFilter) {
        guard next != archFilter, !isDeploying else { return }
        archFilter = next
        let desired = preset.slug(for: provider, arch: next)
        selectedSizeSlug = DropletSizing.resolve(
            desiredSlug: desired,
            in: region,
            from: catalog.sizes,
            provider: provider,
            arch: next
        ) ?? desired
    }

    func loadSavedTokenAndCatalog() async {
        loadGeneration &+= 1
        let gen = loadGeneration
        let activeProvider = provider
        if let data = try? Keychain.read(activeProvider.keychainAccount, group: nil),
           let saved = String(data: data, encoding: .utf8),
           let auth = DigitalOceanStoredAuth.decodeStored(saved)
        {
            guard loadGeneration == gen, provider == activeProvider else { return }
            storedAuth = auth
            if !auth.isOAuth {
                token = auth.bearer
            }
            await refreshCatalog()
        }
    }

    /// Launches in-app OAuth 2.0 sign-in via `ASWebAuthenticationSession` for
    /// DigitalOcean, Linode, or Vultr.
    func signInWithOAuth() async {
        guard !signingIn, !isDeploying else { return }
        let activeProvider = provider
        signingIn = true
        errorMessage = nil
        do {
            let pending = try await oauth.beginAuthorization(for: activeProvider)
            let callbackURL = try await runWebAuthSession(url: pending.authorizeURL)
            let tokens = try await oauth.completeAuthorization(session: pending, callbackURL: callbackURL)
            guard provider == activeProvider else {
                signingIn = false
                return
            }
            let auth = DigitalOceanStoredAuth.oauth(tokens)
            persistAuth(auth, for: activeProvider)
            storedAuth = auth
            token = ""
            loadingCatalog = true
            let client = ServerDeployProviders.client(for: activeProvider)
            let loaded = try await client.fetchCatalog(token: tokens.accessToken)
            if provider == activeProvider {
                applyCatalog(loaded)
            }
        } catch let err as ASWebAuthenticationSessionError where err.code == .canceledLogin {
            // User dismissed the in-app auth sheet.
        } catch {
            if provider == activeProvider {
                errorMessage = error.localizedDescription
            }
        }
        loadingCatalog = false
        signingIn = false
        authAnchor = nil
    }

    func saveTokenAndRefresh() async {
        let activeProvider = provider
        errorMessage = nil
        do {
            let cleaned = try DigitalOceanClient.cleanToken(token)
            token = cleaned
            loadingCatalog = true
            let client = ServerDeployProviders.client(for: activeProvider)
            let loaded = try await client.fetchCatalog(token: cleaned)
            guard provider == activeProvider else { return }
            let auth = DigitalOceanStoredAuth.personalToken(cleaned)
            persistAuth(auth, for: activeProvider)
            storedAuth = auth
            applyCatalog(loaded)
        } catch {
            if provider == activeProvider {
                errorMessage = error.localizedDescription
            }
        }
        loadingCatalog = false
    }

    func refreshCatalog() async {
        guard hasAccount else { return }
        let activeProvider = provider
        loadingCatalog = true
        errorMessage = nil
        do {
            let bearer = try await resolveBearerToken(for: activeProvider)
            let client = ServerDeployProviders.client(for: activeProvider)
            let loaded = try await client.fetchCatalog(token: bearer)
            if provider == activeProvider {
                applyCatalog(loaded)
            }
        } catch {
            if provider == activeProvider {
                errorMessage = error.localizedDescription
            }
        }
        loadingCatalog = false
    }

    func forgetToken() {
        let activeProvider = provider
        let oldAuth = storedAuth
        try? Keychain.delete(activeProvider.keychainAccount, group: nil)
        storedAuth = nil
        token = ""
        catalog = ServerCatalog(regions: ServerRegion.defaults(for: activeProvider))
        errorMessage = nil
        if case let .oauth(tokens) = oldAuth {
            let oauthClient = oauth
            Task { await oauthClient.revoke(provider: activeProvider, token: tokens.accessToken) }
        }
    }

    private func persistAuth(_ auth: DigitalOceanStoredAuth, for provider: ServerProvider) {
        if let encoded = auth.encodeStored() {
            try? Keychain.write(Data(encoded.utf8), account: provider.keychainAccount, group: nil)
        }
    }

    private func resolveBearerToken(for activeProvider: ServerProvider) async throws -> String {
        if let current = storedAuth {
            switch current {
            case let .personalToken(pat):
                return try DigitalOceanClient.cleanToken(pat)
            case let .oauth(tokens):
                if tokens.isExpiring(), tokens.refreshToken != nil {
                    let refreshed = try await oauth.refresh(provider: activeProvider, tokens: tokens)
                    let updated = DigitalOceanStoredAuth.oauth(refreshed)
                    persistAuth(updated, for: activeProvider)
                    if provider == activeProvider {
                        storedAuth = updated
                    }
                    return refreshed.accessToken
                }
                return tokens.accessToken
            }
        }
        let cleaned = try DigitalOceanClient.cleanToken(token)
        let auth = DigitalOceanStoredAuth.personalToken(cleaned)
        persistAuth(auth, for: activeProvider)
        if provider == activeProvider {
            storedAuth = auth
        }
        return cleaned
    }

    private func runWebAuthSession(url: URL) async throws -> URL {
        let anchor = WebAuthAnchor()
        authAnchor = anchor
        return try await withCheckedThrowingContinuation { continuation in
            let session = ASWebAuthenticationSession(
                url: url,
                callback: .customScheme(DigitalOceanOAuth.mobileCallbackScheme)
            ) { callbackURL, error in
                if let error {
                    continuation.resume(throwing: error)
                } else if let callbackURL {
                    continuation.resume(returning: callbackURL)
                } else {
                    continuation.resume(throwing: DigitalOceanOAuthError.invalidResponse("Sign-in did not complete."))
                }
            }
            session.presentationContextProvider = anchor
            session.prefersEphemeralWebBrowserSession = false
            if !session.start() {
                continuation.resume(throwing: DigitalOceanOAuthError.invalidResponse("Could not start sign-in sheet."))
            }
        }
    }

    func selectPreset(_ preset: ServerPreset) {
        self.preset = preset
        let desired = preset.slug(for: provider, arch: archFilter)
        selectedSizeSlug = DropletSizing.resolve(
            desiredSlug: desired,
            in: region,
            from: catalog.sizes,
            provider: provider,
            arch: archFilter
        ) ?? desired
    }

    func selectRegion(_ newRegion: String) {
        region = newRegion
        if let resolved = DropletSizing.resolve(
            desiredSlug: selectedSizeSlug,
            in: newRegion,
            from: catalog.sizes,
            provider: provider,
            arch: archFilter
        ) {
            selectedSizeSlug = resolved
        }
        serverName = ServerCloudInit.defaultServerName(region: newRegion)
    }

    func deploy(into appModel: AppModel) {
        guard !isDeploying else { return }
        deployGeneration &+= 1
        let gen = deployGeneration
        let activeProvider = provider
        let activeArch = archFilter
        errorMessage = nil
        completedServerName = nil
        completedRelayURL = nil

        // Immediate synchronous feedback before any await or network round trip.
        activeStep = .creatingServer(provider: activeProvider)
        elapsedSeconds = 0
        startElapsedTimer(for: gen)

        let currentRegion = region
        let currentSize = selectedSizeSlug
        let currentName = serverName.trimmingCharacters(in: .whitespacesAndNewlines)
        let currentDomain = customDomain.trimmingCharacters(in: .whitespacesAndNewlines)
        let agents = CodingAgentChoice.allCases.filter { selectedAgents.contains($0) }
        let sshKeys = catalog.sshKeys
        let liveSizes = catalog.sizes
        let deviceName = UIDevice.current.name
        let shouldAddRelay = addRelayToPhone
        let client = ServerDeployProviders.client(for: activeProvider)
        let poller = self.poller

        deployTask = Task { [weak self] in
            guard let self else { return }
            var createdServer: ServerSummary?
            var bearerForCleanup: String?
            do {
                let cleanedToken = try await self.resolveBearerToken(for: activeProvider)
                bearerForCleanup = cleanedToken

                let deviceKey = try DeviceKey.create()
                let deviceID = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
                let publicKeyB64 = DeviceKeyEncoding.publicKey(deviceKey.publicKey)
                let relayKeys = RelayKeyPair()
                guard let relayPublic = relayKeys.enrollment else {
                    throw DigitalOceanClient.Failure.invalidResponse
                }

                let resolvedName = try ServerCloudInit.normalizeServerName(
                    currentName.isEmpty ? ServerCloudInit.defaultServerName(region: currentRegion) : currentName
                )
                let resolvedDomain = try ServerCloudInit.normalizeDomain(currentDomain.isEmpty ? nil : currentDomain)
                guard let resolvedSize = DropletSizing.resolve(
                    desiredSlug: currentSize,
                    in: currentRegion,
                    from: liveSizes,
                    provider: activeProvider,
                    arch: activeArch
                ) else {
                    throw DigitalOceanClient.Failure.api(status: 422, message: "Selected size is unavailable in \(currentRegion).")
                }

                let listenToken = ServerCloudInit.randomSecret()
                let bootstrapSecret = ServerCloudInit.randomSecret()
                let userData = try ServerCloudInit.render(.init(
                    serverName: resolvedName,
                    customDomain: resolvedDomain,
                    listenToken: listenToken,
                    bootstrapSecret: bootstrapSecret,
                    phone: .init(
                        deviceID: deviceID,
                        name: deviceName,
                        publicKey: publicKeyB64,
                        dial: relayPublic.dial,
                        tunnel: relayPublic.tunnel
                    ),
                    agents: agents
                ))

                try Task.checkCancellation()
                let created = try await client.createServer(
                    token: cleanedToken,
                    spec: CreateServerSpec(
                        name: resolvedName,
                        region: currentRegion,
                        size: resolvedSize,
                        sshKeys: sshKeys,
                        userData: userData
                    )
                )
                createdServer = created
                self.upsertServer(created)
                try Task.checkCancellation()

                if self.deployGeneration == gen {
                    self.activeStep = .waitingForIP(name: created.name)
                }
                let active = try await client.waitForPublicIP(token: cleanedToken, serverID: created.id)
                createdServer = active
                self.upsertServer(active)
                guard let ip = active.ipv4 else { throw DigitalOceanClient.Failure.noPublicIP }
                let relayURL = resolvedDomain.map { "https://\($0)" }
                    ?? "https://\(ip.replacingOccurrences(of: ".", with: "-")).sslip.io"

                if self.deployGeneration == gen {
                    self.activeStep = .bootingAndInstalling(ip: ip, relayURL: relayURL, status: nil)
                }
                let info = try await poller.pollBootstrap(
                    relayURL: relayURL,
                    bootstrapSecret: bootstrapSecret,
                    onRelayUp: { [weak self] in
                        Task { @MainActor in
                            guard let self, self.deployGeneration == gen else { return }
                            let currentStatus = self.activeStep?.bootstrapStatus
                            self.activeStep = .waitingForServer(ip: ip, relayURL: relayURL, status: currentStatus)
                        }
                    },
                    onStatus: { [weak self] status in
                        Task { @MainActor in
                            guard let self, self.deployGeneration == gen else { return }
                            if case .waitingForServer = self.activeStep {
                                self.activeStep = .waitingForServer(ip: ip, relayURL: relayURL, status: status)
                            } else {
                                self.activeStep = .bootingAndInstalling(ip: ip, relayURL: relayURL, status: status)
                            }
                        }
                    }
                )

                try Task.checkCancellation()
                if self.deployGeneration == gen {
                    self.activeStep = .connecting
                }
                guard let fingerprint = Fingerprint(info.fingerprint) else {
                    throw DigitalOceanClient.Failure.invalidResponse
                }
                let relayInfo = API.RelayInfo(
                    identity: info.identity,
                    relays: info.relays.isEmpty ? [relayURL] : info.relays,
                    route: info.route
                )
                guard let relayRecord = RelayRecord.make(from: relayInfo, keys: relayKeys) else {
                    throw DigitalOceanClient.Failure.invalidResponse
                }
                let computer = Computer(
                    device: info.device ?? deviceID,
                    name: info.computer,
                    origins: [],
                    fingerprint: fingerprint,
                    keyKind: deviceKey.kind,
                    keyData: deviceKey.data,
                    relay: relayRecord
                )
                _ = appModel.add(computer)
                if shouldAddRelay {
                    _ = appModel.addRelay(relayURL)
                }

                self.upsertServer(active)
                if self.deployGeneration == gen {
                    self.completedServerName = info.computer
                    self.completedRelayURL = relayURL
                    self.finishDeploy(for: gen)
                }
            } catch is CancellationError {
                if let created = createdServer, let bearer = bearerForCleanup {
                    let serverID = created.id
                    Task.detached { [weak self] in
                        if (try? await client.destroyServer(token: bearer, id: serverID)) != nil {
                            await MainActor.run {
                                self?.catalog.servers.removeAll { $0.id == serverID }
                            }
                        }
                    }
                }
                self.finishDeploy(for: gen)
            } catch {
                if self.deployGeneration == gen {
                    self.errorMessage = error.localizedDescription
                    self.finishDeploy(for: gen)
                }
            }
        }
    }

    func cancelDeploy() {
        deployGeneration &+= 1
        deployTask?.cancel()
        deployTask = nil
        clearDeployUI()
    }

    func destroyServer(_ server: ServerSummary) async {
        guard !destroyingIDs.contains(server.id) else { return }
        destroyingIDs.insert(server.id)
        errorMessage = nil
        do {
            let bearer = try await resolveBearerToken(for: server.provider)
            let client = ServerDeployProviders.client(for: server.provider)
            try await client.destroyServer(token: bearer, id: server.id)
            catalog.servers.removeAll { $0.id == server.id }
        } catch {
            errorMessage = error.localizedDescription
        }
        destroyingIDs.remove(server.id)
    }

    private func applyCatalog(_ loaded: ServerCatalog) {
        catalog = loaded
        if !loaded.regions.contains(where: { $0.slug == region }), let first = loaded.regions.first {
            region = first.slug
        }
        if let resolved = DropletSizing.resolve(
            desiredSlug: selectedSizeSlug,
            in: region,
            from: loaded.sizes,
            provider: provider,
            arch: archFilter
        ) {
            selectedSizeSlug = resolved
        }
    }

    private func upsertServer(_ server: ServerSummary) {
        if let idx = catalog.servers.firstIndex(where: { $0.id == server.id }) {
            catalog.servers[idx] = server
        } else {
            catalog.servers.insert(server, at: 0)
        }
    }

    private func startElapsedTimer(for generation: UInt64) {
        timerTask?.cancel()
        timerTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled, let self, self.deployGeneration == generation else { break }
                self.elapsedSeconds += 1
            }
        }
    }

    private func finishDeploy(for generation: UInt64) {
        guard deployGeneration == generation else { return }
        deployTask = nil
        clearDeployUI()
    }

    private func clearDeployUI() {
        timerTask?.cancel()
        timerTask = nil
        activeStep = nil
    }
}

private final class WebAuthAnchor: NSObject, ASWebAuthenticationPresentationContextProviding {
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        if let window = scenes.flatMap(\.windows).first(where: \.isKeyWindow) ?? scenes.flatMap(\.windows).first {
            return window
        }
        return scenes.first.map(UIWindow.init(windowScene:)) ?? ASPresentationAnchor()
    }
}
