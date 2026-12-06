import Foundation
import SheprdRemoteCore
import UIKit

/// Coordinates DigitalOcean token storage (in Keychain, app-only access group),
/// live droplet catalog loading (all the way up to the biggest droplets),
/// blazing-fast parallel deployment of full Sheprd + private relay, and
/// automatic zero-touch pairing into `AppModel`.
@MainActor
@Observable
final class ServerDeployModel {
    private static let tokenAccount = "digitalocean.api.token"

    var token = ""
    private(set) var tokenSaved = false
    private(set) var loadingCatalog = false
    private(set) var catalog = DigitalOceanCatalog()

    var preset: ServerPreset = .fast
    var selectedSizeSlug = ServerPreset.fast.slug
    var region = "nyc3"
    var serverName = ServerCloudInit.defaultServerName(region: "nyc3")
    var customDomain = ""
    var selectedAgents: Set<CodingAgentChoice> = [.claude]
    var addRelayToPhone = true

    private(set) var activeStep: ServerDeployStep?
    private(set) var elapsedSeconds = 0
    private(set) var completedServerName: String?
    private(set) var completedRelayURL: String?
    private(set) var errorMessage: String?
    private(set) var destroyingIDs: Set<Int> = []

    private var deployTask: Task<Void, Never>?
    private var timerTask: Task<Void, Never>?
    private let client = DigitalOceanClient()

    var isDeploying: Bool { activeStep != nil }

    var availableSizes: [DropletSize] {
        let live = DropletSizing.sizes(in: region, from: catalog.sizes)
        return live.isEmpty ? ServerPreset.allCases.map(\.fallbackSize) : live
    }

    var selectedSize: DropletSize? {
        availableSizes.first(where: { $0.slug == selectedSizeSlug })
    }

    func loadSavedTokenAndCatalog() async {
        if let data = try? Keychain.read(Self.tokenAccount, group: nil),
           let saved = String(data: data, encoding: .utf8),
           !saved.isEmpty
        {
            token = saved
            tokenSaved = true
            await refreshCatalog()
        }
    }

    func saveTokenAndRefresh() async {
        errorMessage = nil
        do {
            let cleaned = try DigitalOceanClient.cleanToken(token)
            token = cleaned
            loadingCatalog = true
            let loaded = try await client.fetchCatalog(token: cleaned)
            try? Keychain.write(Data(cleaned.utf8), account: Self.tokenAccount, group: nil)
            tokenSaved = true
            applyCatalog(loaded)
        } catch {
            errorMessage = error.localizedDescription
        }
        loadingCatalog = false
    }

    func refreshCatalog() async {
        guard !token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        loadingCatalog = true
        errorMessage = nil
        do {
            let loaded = try await client.fetchCatalog(token: token)
            applyCatalog(loaded)
        } catch {
            errorMessage = error.localizedDescription
        }
        loadingCatalog = false
    }

    func forgetToken() {
        try? Keychain.delete(Self.tokenAccount, group: nil)
        token = ""
        tokenSaved = false
        catalog = DigitalOceanCatalog()
        errorMessage = nil
    }

    func selectPreset(_ preset: ServerPreset) {
        self.preset = preset
        selectedSizeSlug = DropletSizing.resolve(desiredSlug: preset.slug, in: region, from: catalog.sizes) ?? preset.slug
    }

    func selectRegion(_ newRegion: String) {
        region = newRegion
        if let resolved = DropletSizing.resolve(desiredSlug: selectedSizeSlug, in: newRegion, from: catalog.sizes) {
            selectedSizeSlug = resolved
        }
        serverName = ServerCloudInit.defaultServerName(region: newRegion)
    }

    func deploy(into appModel: AppModel) {
        guard !isDeploying else { return }
        errorMessage = nil
        completedServerName = nil
        completedRelayURL = nil

        // Immediate synchronous feedback before any await or network round trip.
        activeStep = .creatingDroplet
        elapsedSeconds = 0
        startElapsedTimer()

        let currentToken = token
        let currentRegion = region
        let currentSize = selectedSizeSlug
        let currentName = serverName.trimmingCharacters(in: .whitespacesAndNewlines)
        let currentDomain = customDomain.trimmingCharacters(in: .whitespacesAndNewlines)
        let agents = CodingAgentChoice.allCases.filter { selectedAgents.contains($0) }
        let sshKeys = catalog.sshKeys.map(\.id)
        let liveSizes = catalog.sizes
        let deviceName = UIDevice.current.name
        let shouldAddRelay = addRelayToPhone
        let client = self.client

        deployTask = Task { [weak self] in
            guard let self else { return }
            do {
                let cleanedToken = try DigitalOceanClient.cleanToken(currentToken)
                try? Keychain.write(Data(cleanedToken.utf8), account: Self.tokenAccount, group: nil)
                self.tokenSaved = true

                // Generate phone keys locally; private halves NEVER leave this phone.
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
                    from: liveSizes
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

                let created = try await client.createDroplet(
                    token: cleanedToken,
                    name: resolvedName,
                    region: currentRegion,
                    size: resolvedSize,
                    sshKeys: sshKeys,
                    userData: userData
                )

                self.activeStep = .waitingForIP(name: created.name)
                let active = try await client.waitForPublicIP(token: cleanedToken, dropletID: created.id)
                guard let ip = active.ipv4 else { throw DigitalOceanClient.Failure.noPublicIP }
                let relayURL = resolvedDomain.map { "https://\($0)" }
                    ?? "https://\(ip.replacingOccurrences(of: ".", with: "-")).sslip.io"

                self.activeStep = .bootingAndInstalling(ip: ip, relayURL: relayURL)
                let info = try await client.pollBootstrap(
                    relayURL: relayURL,
                    bootstrapSecret: bootstrapSecret
                ) { [weak self] in
                    Task { @MainActor in
                        self?.activeStep = .waitingForServer(ip: ip, relayURL: relayURL)
                    }
                }

                self.activeStep = .connecting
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

                self.catalog.droplets.insert(active, at: 0)
                self.completedServerName = info.computer
                self.completedRelayURL = relayURL
                self.finishDeploy()
            } catch is CancellationError {
                self.finishDeploy()
            } catch {
                self.errorMessage = error.localizedDescription
                self.finishDeploy()
            }
        }
    }

    func cancelDeploy() {
        deployTask?.cancel()
        deployTask = nil
        finishDeploy()
    }

    func destroyDroplet(_ droplet: DropletSummary) async {
        guard !destroyingIDs.contains(droplet.id) else { return }
        destroyingIDs.insert(droplet.id)
        errorMessage = nil
        do {
            try await client.destroyDroplet(token: token, id: droplet.id)
            catalog.droplets.removeAll { $0.id == droplet.id }
        } catch {
            errorMessage = error.localizedDescription
        }
        destroyingIDs.remove(droplet.id)
    }

    private func applyCatalog(_ loaded: DigitalOceanCatalog) {
        catalog = loaded
        if !loaded.regions.contains(where: { $0.slug == region }), let first = loaded.regions.first {
            region = first.slug
        }
        if let resolved = DropletSizing.resolve(desiredSlug: selectedSizeSlug, in: region, from: loaded.sizes) {
            selectedSizeSlug = resolved
        }
    }

    private func startElapsedTimer() {
        timerTask?.cancel()
        timerTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled else { break }
                self?.elapsedSeconds += 1
            }
        }
    }

    private func finishDeploy() {
        timerTask?.cancel()
        timerTask = nil
        activeStep = nil
    }
}
