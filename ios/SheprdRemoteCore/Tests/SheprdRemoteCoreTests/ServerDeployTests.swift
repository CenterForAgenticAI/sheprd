import Foundation
import Testing
@testable import SheprdRemoteCore

@Suite("ServerDeploy")
struct ServerDeployTests {
    private let sampleSizes: [DropletSize] = [
        .init(slug: "s-1vcpu-1gb", memoryMB: 1024, vcpus: 1, diskGB: 25, priceMonthly: 6, priceHourly: 0.009, regions: ["nyc3"], available: true, description: "Basic"),
        .init(slug: "c-8", memoryMB: 16384, vcpus: 8, diskGB: 100, priceMonthly: 168, priceHourly: 0.25, regions: ["nyc3"], available: true, description: "CPU-Optimized"),
        .init(slug: "c-60", memoryMB: 122880, vcpus: 60, diskGB: 750, priceMonthly: 1260, priceHourly: 1.875, regions: ["nyc3", "fra1"], available: true, description: "CPU-Optimized"),
        .init(slug: "m3-32vcpu-256gb", memoryMB: 262144, vcpus: 32, diskGB: 960, priceMonthly: 2100, priceHourly: 3.125, regions: ["nyc3", "fra1"], available: true, description: "Memory-Optimized"),
    ]

    @Test func filtersTinyAndIncludesBiggestDroplets() {
        let nyc = DropletSizing.sizes(in: "nyc3", from: sampleSizes)
        #expect(nyc.map(\.slug) == ["c-8", "m3-32vcpu-256gb", "c-60"])
        #expect(nyc.last?.tier == "CPU-Optimized")
        #expect(nyc[1].tier == "Memory-Optimized")
    }

    @Test func resolvesFallbackWhenRegionLacksSlug() {
        #expect(DropletSizing.resolve(desiredSlug: "c-8", in: "nyc3", from: sampleSizes) == "c-8")
        #expect(DropletSizing.resolve(desiredSlug: "c-8", in: "fra1", from: sampleSizes) == "c-60")
        #expect(DropletSizing.resolve(desiredSlug: "c-8", in: "missing", from: sampleSizes) == nil)
    }

    @Test func validatesNameAndDomain() throws {
        #expect(try ServerCloudInit.normalizeServerName("My-Server-1") == "my-server-1")
        #expect(throws: ServerCloudInit.ValidationError.self) {
            try ServerCloudInit.normalizeServerName("bad;name")
        }
        #expect(try ServerCloudInit.normalizeDomain(" box.example.org. ") == "box.example.org")
        #expect(try ServerCloudInit.normalizeDomain("  ") == nil)
        #expect(throws: ServerCloudInit.ValidationError.self) {
            try ServerCloudInit.normalizeDomain("singlelabel")
        }
    }

    @Test func rendersParallelCloudInitWithPreEnrolledPhone() throws {
        let rendered = try ServerCloudInit.render(.init(
            serverName: "sheprd-nyc3-1234",
            listenToken: "tok_abc",
            bootstrapSecret: "sec_xyz",
            phone: .init(
                deviceID: "dev-phone-1",
                name: "iPhone",
                publicKey: "PublicKeyB64",
                dial: "DialPub",
                tunnel: "TunnelPub"
            ),
            agents: [.claude, .opencode]
        ))
        #expect(rendered.hasPrefix("#cloud-config\n"))
        #expect(rendered.contains("/opt/sheprd-relay/compose.yml"))
        #expect(rendered.contains("/opt/sheprd-server/setup.sh"))

        let setupLine = try #require(
            rendered
                .components(separatedBy: "path: /opt/sheprd-server/setup.sh\n")
                .dropFirst()
                .first?
                .components(separatedBy: "\n")
                .first(where: { $0.trimmingCharacters(in: .whitespaces).hasPrefix("content: ") })
        )
        let b64 = setupLine.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "content: ", with: "")
        let decoded = try #require(Data(base64Encoded: b64).flatMap { String(data: $0, encoding: .utf8) })
        #expect(decoded.contains("install_sheprd &"))
        #expect(decoded.contains("install_relay &"))
        #expect(decoded.contains("sheprd-bootstrap-shred"))
        #expect(decoded.contains("tok_abc"))
        #expect(decoded.contains("sec_xyz"))
        #expect(decoded.contains("ensure_cosign"))
        #expect(decoded.contains("\"$COSIGN\" verify-blob"))

        let caddyLine = try #require(
            rendered
                .components(separatedBy: "path: /opt/sheprd-relay/Caddyfile\n")
                .dropFirst()
                .first?
                .components(separatedBy: "\n")
                .first(where: { $0.trimmingCharacters(in: .whitespaces).hasPrefix("content: ") })
        )
        let caddyB64 = caddyLine.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "content: ", with: "")
        let caddy = try #require(Data(base64Encoded: caddyB64).flatMap { String(data: $0, encoding: .utf8) })
        #expect(caddy.contains("route /bootstrap* {"))
        #expect(caddy.contains("/bootstrap/info"))
        #expect(caddy.contains("/bootstrap/status"))
        #expect(!caddy.contains("handle /bootstrap*"))
    }

    @Test func decodesBootstrapInfo() throws {
        let json = """
        {"computer":"sheprd-nyc3-1234","relay":"https://203-0-113-10.sslip.io","fingerprint":"AA:BB","route":"r1","identity":"i1","relays":["https://203-0-113-10.sslip.io"],"device":"dev-phone-1"}
        """
        let info = try JSONDecoder().decode(ServerBootstrapInfo.self, from: Data(json.utf8))
        #expect(info.computer == "sheprd-nyc3-1234")
        #expect(info.device == "dev-phone-1")
        #expect(info.relays == ["https://203-0-113-10.sslip.io"])
    }

    @Test func oauthPKCEAndCallbackValidation() throws {
        let challenge = DigitalOceanOAuth.pkceChallenge(verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")
        #expect(challenge == "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")

        let callback = URL(string: "herdr-remote://oauth/digitalocean?code=abc123&state=st42")!
        let code = try DigitalOceanOAuth.parseCallback(url: callback, expectedState: "st42")
        #expect(code == "abc123")

        let stored = DigitalOceanStoredAuth.oauth(DigitalOceanOAuthTokens(
            clientID: "cid-1",
            accessToken: "doo_v1_tok",
            refreshToken: "dor_v1_ref",
            expiresAtUnix: 9_999_999_999
        ))
        let encoded = try #require(stored.encodeStored())
        #expect(DigitalOceanStoredAuth.decodeStored(encoded) == stored)
        #expect(DigitalOceanStoredAuth.decodeStored("dop_v1_legacy") == .personalToken("dop_v1_legacy"))
    }

    @Test func authPromptAndCommandsRoundTrip() throws {
        let json = """
        {"change":"auth","auth":{"agent":"codex","agent_name":"Codex","methods":[{"id":"device_auth","name":"Sign in with ChatGPT","kind":"device_code"}],"state":{"phase":"in_progress","method_id":"device_auth","url":"https://auth.openai.com/codex/device","user_code":"WDJB-MJHT","instructions":"Enter code","expects_code":false}}}
        """
        let change = try JSONDecoder().decode(Change.self, from: Data(json.utf8))
        var transcript = Transcript(agent: "Codex")
        try transcript.apply(change)
        #expect(transcript.auth?.agent == "codex")
        if case let .inProgress(_, url, userCode, _, _, _) = transcript.auth?.state {
            #expect(url == "https://auth.openai.com/codex/device")
            #expect(userCode == "WDJB-MJHT")
        } else {
            Issue.record("Expected inProgress auth state")
        }

        let startData = try JSONEncoder().encode(ChatCommand.startAuth(methodID: "device_auth"))
        let startObj = try JSONDecoder().decode([String: String].self, from: startData)
        #expect(startObj == ["command": "start_auth", "method_id": "device_auth"])
    }

    @Test func bootstrapStatusDecodesAndAdvancesProgress() throws {
        let json = """
        {"phase":"installing","message":"Verifying private relay...","progress":60,"steps":[{"id":"firewall","label":"Configure firewall & network","state":"done"},{"id":"relay","label":"Verify & start private relay","state":"running"},{"id":"future","label":"Future step","state":"custom_future_state"}]}
        """
        let status = try JSONDecoder().decode(ServerBootstrapStatus.self, from: Data(json.utf8))
        #expect(status.phase == "installing")
        #expect(status.progress == 60)
        #expect(status.steps.count == 3)
        #expect(status.steps[0].state == .done)
        #expect(status.steps[1].state == .running)
        #expect(status.steps[2].state == .unknown)

        let step = ServerDeployStep.bootingAndInstalling(ip: "1.2.3.4", relayURL: "https://1-2-3-4.sslip.io", status: status)
        #expect(step.title == "Verifying private relay...")
        #expect(step.progress > 0.65 && step.progress < 0.70)
    }

    @Test func multiProviderPresetsArchFilterAndGzipFitLinodeLimit() throws {
        // Hetzner supports both ARM64 (cax*) and x86 Dedicated (ccx*) with EUR pricing.
        let hzSizes: [ServerSize] = [
            .init(slug: "cax31", memoryMB: 16384, vcpus: 8, diskGB: 160, priceMonthly: 12.49, priceHourly: 0.02, regions: ["nbg1"], available: true, description: "Ampere ARM64", currency: .eur, architecture: .arm64),
            .init(slug: "ccx33", memoryMB: 32768, vcpus: 8, diskGB: 240, priceMonthly: 48.49, priceHourly: 0.077, regions: ["nbg1"], available: true, description: "Dedicated x86", currency: .eur, architecture: .x86_64),
        ]
        #expect(DropletSizing.sizes(in: "nbg1", from: hzSizes, arch: .arm64).map(\.slug) == ["cax31"])
        #expect(DropletSizing.sizes(in: "nbg1", from: hzSizes, arch: .x86_64).map(\.slug) == ["ccx33"])
        #expect(ServerPreset.fast.slug(for: .hetzner, arch: .arm64) == "cax31")
        #expect(ServerPreset.fast.slug(for: .hetzner, arch: .x86_64) == "ccx23")
        #expect(hzSizes[0].displayLabel.contains("€"))
        #expect(hzSizes[0].displayLabel.contains("ARM64"))

        // Linode gzip-compressed base64 cloud-init fits well under 16,384 bytes.
        let yaml = try ServerCloudInit.render(.init(
            serverName: "sheprd-us-east-1",
            listenToken: "tok_abc",
            bootstrapSecret: "sec_xyz",
            phone: .init(deviceID: "d1", name: "iPhone", publicKey: "pk", dial: "d", tunnel: "t"),
            agents: [.claude, .codex]
        ))
        let gz = try #require(GzipEncoder.compress(yaml))
        #expect(gz.prefix(2) == Data([0x1f, 0x8b]))
        #expect(gz.base64EncodedString().count < 16384)

        // Vultr 0.0.0.0 placeholder IP is not considered ready.
        let pendingVultr = ServerSummary(provider: .vultr, id: "uuid-1", name: "box", status: "active", region: "ewr", sizeSlug: "voc-c-8c-16gb-150s-amd", vcpus: 8, memoryMB: 16384, ipv4: "0.0.0.0", createdAt: "")
        #expect(!pendingVultr.isReady)
        let readyVultr = ServerSummary(provider: .vultr, id: "uuid-1", name: "box", status: "active", region: "ewr", sizeSlug: "voc-c-8c-16gb-150s-amd", vcpus: 8, memoryMB: 16384, ipv4: "203.0.113.5", createdAt: "")
        #expect(readyVultr.isReady)
    }

    @Test func linodeAndVultrOAuthURLsAndCallbacks() throws {
        let linodeURL = try ServerProviderOAuth.buildLinodeAuthorizeURL(
            clientID: "linode-cid",
            redirectURI: ServerProviderOAuth.linodeMobileRedirectURI,
            state: "st99"
        )
        #expect(linodeURL.absoluteString.contains("response_type=token"))
        #expect(linodeURL.absoluteString.contains("client_id=linode-cid"))

        let callback = URL(string: "herdr-remote://oauth/linode#access_token=lin_tok&expires_in=7200&state=st99")!
        let tokens = try ServerProviderOAuth.parseLinodeCallback(url: callback, clientID: "linode-cid", expectedState: "st99")
        #expect(tokens.accessToken == "lin_tok")
        #expect(tokens.expiresAtUnix != nil)

        let vultrURL = try ServerProviderOAuth.buildVultrAuthorizeURL(
            clientID: "vultr-cid",
            redirectURI: ServerProviderOAuth.vultrMobileRedirectURI,
            state: "vst1",
            challenge: "chal123"
        )
        #expect(vultrURL.absoluteString.contains("response_type=code"))
        #expect(vultrURL.absoluteString.contains("code_challenge=chal123"))
        #expect(vultrURL.absoluteString.contains("code_challenge_method=S256"))
    }
}
