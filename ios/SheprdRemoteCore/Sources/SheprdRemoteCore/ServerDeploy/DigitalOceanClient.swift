import Foundation

/// HTTPS client for DigitalOcean API v2 conforming to `ServerDeployProvider`.
public struct DigitalOceanClient: ServerDeployProvider, Sendable {
    public enum Failure: Error, LocalizedError, Equatable {
        case invalidToken
        case unauthorized
        case api(status: Int, message: String)
        case noPublicIP
        case bootstrapFailed(String)
        case bootstrapTimeout
        case invalidResponse

        public var errorDescription: String? {
            switch self {
            case .invalidToken:
                "Enter a valid API token."
            case .unauthorized:
                "The cloud provider rejected the credentials. Check permissions and try again."
            case let .api(status, message):
                "Provider error (\(status)): \(message)"
            case .noPublicIP:
                "The server did not receive a public IP address in time."
            case let .bootstrapFailed(message):
                "Server setup failed: \(message)"
            case .bootstrapTimeout:
                "The server did not finish bootstrapping in time."
            case .invalidResponse:
                "The cloud provider returned an unexpected response."
            }
        }
    }

    public let kind: ServerProvider = .digitalOcean
    public let baseURL: URL
    private let http: ServerDeployHTTP
    private let poller: BootstrapPoller

    public init(baseURL: URL = URL(string: DigitalOceanConstants.apiBase)!, session: URLSession = .shared) {
        self.baseURL = baseURL
        self.http = ServerDeployHTTP(baseURL: baseURL, session: session)
        self.poller = BootstrapPoller(session: session)
    }

    public func fetchCatalog(token: String) async throws -> ServerCatalog {
        let tok = try Self.cleanToken(token)
        async let sizesResp: SizesResponse = http.getJSON("/sizes?per_page=200", token: tok)
        async let regionsResp: RegionsResponse = http.getJSON("/regions?per_page=200", token: tok)
        let keysResp = try? await http.getJSON("/account/keys?per_page=200", token: tok) as KeysResponse
        let dropletsResp = try? await http.getJSON("/droplets?tag_name=\(DigitalOceanConstants.serverTag)&per_page=100", token: tok) as DropletsResponse

        let sizes = try await sizesResp.sizes
        let regions = try await regionsResp.regions.filter(\.available).sorted { $0.slug < $1.slug }
        return ServerCatalog(
            sizes: sizes,
            regions: regions.isEmpty ? ServerRegion.defaults(for: .digitalOcean) : regions,
            sshKeys: keysResp?.sshKeys.map(\.summary) ?? [],
            servers: dropletsResp?.droplets.map(\.summary) ?? []
        )
    }

    public func createServer(token: String, spec: CreateServerSpec) async throws -> ServerSummary {
        let tok = try Self.cleanToken(token)
        let keyIDs = spec.sshKeys.compactMap { Int($0.id) }
        let body = CreateDropletBody(
            name: spec.name,
            region: spec.region,
            size: spec.size,
            image: DigitalOceanConstants.dropletImage,
            monitoring: true,
            tags: [DigitalOceanConstants.serverTag, DigitalOceanConstants.relayTag],
            sshKeys: keyIDs,
            userData: spec.userData
        )
        let resp: DropletResponse = try await http.postJSON("/droplets", body: body, token: tok)
        return resp.droplet.summary
    }

    public func getServer(token: String, id: String) async throws -> ServerSummary {
        let tok = try Self.cleanToken(token)
        let resp: DropletResponse = try await http.getJSON("/droplets/\(id)", token: tok)
        return resp.droplet.summary
    }

    public func destroyServer(token: String, id: String) async throws {
        let tok = try Self.cleanToken(token)
        try await http.delete("/droplets/\(id)", token: tok)
    }

    public func pollBootstrap(
        relayURL: String,
        bootstrapSecret: String,
        onRelayUp: @Sendable () -> Void,
        onStatus: @Sendable (ServerBootstrapStatus) -> Void = { _ in }
    ) async throws -> ServerBootstrapInfo {
        try await poller.pollBootstrap(
            relayURL: relayURL,
            bootstrapSecret: bootstrapSecret,
            onRelayUp: onRelayUp,
            onStatus: onStatus
        )
    }

    public static func cleanToken(_ raw: String) throws -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= 2048,
              trimmed.unicodeScalars.allSatisfy({ !CharacterSet.whitespacesAndNewlines.contains($0) && !CharacterSet.controlCharacters.contains($0) })
        else {
            throw Failure.invalidToken
        }
        return trimmed
    }

    private struct SizesResponse: Decodable { let sizes: [ServerSize] }
    private struct RegionsResponse: Decodable { let regions: [ServerRegion] }
    private struct KeysResponse: Decodable {
        let sshKeys: [RawKey]
        enum CodingKeys: String, CodingKey { case sshKeys = "ssh_keys" }
    }
    private struct RawKey: Decodable {
        let id: Int
        let name: String
        let fingerprint: String?
        let publicKey: String?
        enum CodingKeys: String, CodingKey {
            case id, name, fingerprint
            case publicKey = "public_key"
        }
        var summary: ServerSSHKey {
            ServerSSHKey(id: String(id), name: name, fingerprint: fingerprint ?? "", publicKey: publicKey)
        }
    }
    private struct DropletsResponse: Decodable { let droplets: [RawDroplet] }
    private struct DropletResponse: Decodable { let droplet: RawDroplet }
    private struct CreateDropletBody: Encodable {
        let name: String
        let region: String
        let size: String
        let image: String
        let monitoring: Bool
        let tags: [String]
        let sshKeys: [Int]
        let userData: String
        enum CodingKeys: String, CodingKey {
            case name, region, size, image, monitoring, tags
            case sshKeys = "ssh_keys"
            case userData = "user_data"
        }
    }
    private struct RawDroplet: Decodable {
        let id: Int
        let name: String
        let status: String
        let memory: Int?
        let vcpus: Int?
        let sizeSlug: String?
        let createdAt: String?
        let region: RawRegion?
        let networks: RawNetworks?
        enum CodingKeys: String, CodingKey {
            case id, name, status, memory, vcpus, region, networks
            case sizeSlug = "size_slug"
            case createdAt = "created_at"
        }
        struct RawRegion: Decodable { let slug: String }
        struct RawNetworks: Decodable { let v4: [RawNetV4]? }
        struct RawNetV4: Decodable {
            let ipAddress: String
            let type: String
            enum CodingKeys: String, CodingKey {
                case ipAddress = "ip_address"
                case type
            }
        }
        var summary: ServerSummary {
            let ipv4 = networks?.v4?.first(where: { $0.type == "public" })?.ipAddress
            return ServerSummary(
                provider: .digitalOcean,
                id: String(id),
                name: name,
                status: status,
                region: region?.slug ?? "",
                sizeSlug: sizeSlug ?? "",
                vcpus: vcpus ?? 0,
                memoryMB: memory ?? 0,
                ipv4: ipv4,
                createdAt: createdAt ?? ""
            )
        }
    }
}
