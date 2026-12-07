import Foundation

/// Linode / Akamai Cloud REST API v4 adapter.
/// Filters regions by `Metadata` capability, gzip+base64-encodes `user_data`
/// to fit cleanly under Linode's 16 KiB Metadata limit, sends SSH public keys
/// via `authorized_keys`, and generates an ephemeral strong `root_pass`.
public struct LinodeProvider: ServerDeployProvider, Sendable {
    public static let apiBase = "https://api.linode.com/v4"

    public let kind: ServerProvider = .linode
    private let http: ServerDeployHTTP

    public init(baseURL: URL = URL(string: Self.apiBase)!, session: URLSession = .shared) {
        self.http = ServerDeployHTTP(baseURL: baseURL, session: session)
    }

    public func fetchCatalog(token: String) async throws -> ServerCatalog {
        let tok = try DigitalOceanClient.cleanToken(token)
        async let typesResp: TypesResponse = http.getJSON("/linode/types?page_size=200", token: tok)
        async let regionsResp: RegionsResponse = http.getJSON("/regions?page_size=200", token: tok)
        let keysResp = try? await http.getJSON("/profile/sshkeys?page_size=100", token: tok) as KeysResponse
        let instResp = try? await http.getJSON("/linode/instances?page_size=100", token: tok) as InstancesResponse

        let sizes = try await typesResp.data
            .filter { $0.planClass != "gpu" && $0.memory >= ServerSize.minMemoryMB }
            .map(\.serverSize)
        let regions = try await regionsResp.data
            .filter {
                $0.status == "ok"
                    && ($0.capabilities ?? []).contains("Metadata")
                    && ($0.capabilities ?? []).contains("Linodes")
            }
            .map { ServerRegion(slug: $0.id, name: ($0.label?.isEmpty == false ? $0.label! : ($0.country ?? $0.id).uppercased())) }
            .sorted { $0.slug < $1.slug }
        let servers = (instResp?.data ?? [])
            .filter { ($0.tags ?? []).contains(DigitalOceanConstants.serverTag) }
            .map(\.summary)

        return ServerCatalog(
            sizes: sizes,
            regions: regions.isEmpty ? ServerRegion.defaults(for: .linode) : regions,
            sshKeys: keysResp?.data.map(\.summary) ?? [],
            servers: servers
        )
    }

    public func createServer(token: String, spec: CreateServerSpec) async throws -> ServerSummary {
        let tok = try DigitalOceanClient.cleanToken(token)
        let compressed = GzipEncoder.compress(spec.userData) ?? Data(spec.userData.utf8)
        let userDataB64 = compressed.base64EncodedString()
        let authKeys = spec.sshKeys.compactMap(\.publicKey).filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
        let rootPass = "Sh9!\(DigitalOceanOAuth.randomURLSafe(byteCount: 24))aZ"
        let body = CreateBody(
            label: spec.name,
            region: spec.region,
            type: spec.size,
            image: "linode/ubuntu24.04",
            rootPass: rootPass,
            booted: true,
            tags: [DigitalOceanConstants.serverTag, DigitalOceanConstants.relayTag],
            authorizedKeys: authKeys.isEmpty ? nil : authKeys,
            metadata: .init(userData: userDataB64)
        )
        let resp: RawInstance = try await http.postJSON("/linode/instances", body: body, token: tok)
        return resp.summary
    }

    public func getServer(token: String, id: String) async throws -> ServerSummary {
        let tok = try DigitalOceanClient.cleanToken(token)
        let resp: RawInstance = try await http.getJSON("/linode/instances/\(id)", token: tok)
        return resp.summary
    }

    public func destroyServer(token: String, id: String) async throws {
        let tok = try DigitalOceanClient.cleanToken(token)
        try await http.delete("/linode/instances/\(id)", token: tok)
    }

    private struct TypesResponse: Decodable { let data: [RawType] }
    private struct RegionsResponse: Decodable { let data: [RawRegion] }
    private struct KeysResponse: Decodable { let data: [RawKey] }
    private struct InstancesResponse: Decodable { let data: [RawInstance] }

    private struct RawRegion: Decodable {
        let id: String
        let label: String?
        let country: String?
        let status: String?
        let capabilities: [String]?
    }
    private struct RawPrice: Decodable {
        let hourly: Double?
        let monthly: Double?
    }
    private struct RawType: Decodable {
        let id: String
        let label: String?
        let planClass: String?
        let memory: Int
        let vcpus: Int
        let disk: Int
        let price: RawPrice?
        enum CodingKeys: String, CodingKey {
            case id, label, memory, vcpus, disk, price
            case planClass = "class"
        }
        var serverSize: ServerSize {
            let desc: String = switch planClass {
            case "dedicated": "Dedicated CPU"
            case "highmem": "High Memory"
            case "premium": "Premium CPU"
            case "standard": "Shared CPU"
            case "nanode": "Nanode"
            default: label ?? ""
            }
            return ServerSize(
                slug: id,
                memoryMB: memory,
                vcpus: vcpus,
                diskGB: disk / 1024,
                priceMonthly: price?.monthly ?? 0,
                priceHourly: price?.hourly ?? 0,
                regions: [],
                available: true,
                description: desc,
                currency: .usd,
                architecture: .x86_64
            )
        }
    }
    private struct RawKey: Decodable {
        let id: Int
        let label: String
        let sshKey: String?
        enum CodingKeys: String, CodingKey {
            case id, label
            case sshKey = "ssh_key"
        }
        var summary: ServerSSHKey {
            ServerSSHKey(id: String(id), name: label, fingerprint: "", publicKey: sshKey)
        }
    }
    private struct RawInstance: Decodable {
        struct Specs: Decodable {
            let memory: Int?
            let vcpus: Int?
        }
        let id: Int
        let label: String
        let status: String
        let region: String?
        let type: String?
        let ipv4: [String]?
        let created: String?
        let tags: [String]?
        let specs: Specs?
        var summary: ServerSummary {
            let ip = ipv4?.first(where: { !$0.isEmpty && $0 != "0.0.0.0" })
            return ServerSummary(
                provider: .linode,
                id: String(id),
                name: label,
                status: status,
                region: region ?? "",
                sizeSlug: type ?? "",
                vcpus: specs?.vcpus ?? 0,
                memoryMB: specs?.memory ?? 0,
                ipv4: ip,
                createdAt: created ?? ""
            )
        }
    }
    private struct CreateBody: Encodable {
        struct Metadata: Encodable {
            let userData: String
            enum CodingKeys: String, CodingKey { case userData = "user_data" }
        }
        let label: String
        let region: String
        let type: String
        let image: String
        let rootPass: String
        let booted: Bool
        let tags: [String]
        let authorizedKeys: [String]?
        let metadata: Metadata
        enum CodingKeys: String, CodingKey {
            case label, region, type, image, booted, tags, metadata
            case rootPass = "root_pass"
            case authorizedKeys = "authorized_keys"
        }
    }
}
