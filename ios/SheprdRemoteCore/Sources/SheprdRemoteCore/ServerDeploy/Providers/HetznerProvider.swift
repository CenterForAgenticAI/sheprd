import Foundation

/// Hetzner Cloud REST API v1 adapter supporting both Ampere ARM64 (`cax*`) and
/// x86 Shared/Dedicated (`cpx*`/`ccx*`), EUR pricing, and `sheprd-server=true` labels.
public struct HetznerProvider: ServerDeployProvider, Sendable {
    public static let apiBase = "https://api.hetzner.cloud/v1"

    public let kind: ServerProvider = .hetzner
    private let http: ServerDeployHTTP

    public init(baseURL: URL = URL(string: Self.apiBase)!, session: URLSession = .shared) {
        self.http = ServerDeployHTTP(baseURL: baseURL, session: session)
    }

    public func fetchCatalog(token: String) async throws -> ServerCatalog {
        let tok = try DigitalOceanClient.cleanToken(token)
        async let typesResp: TypesResponse = http.getJSON("/server_types?per_page=100", token: tok)
        async let locResp: LocationsResponse = http.getJSON("/locations?per_page=100", token: tok)
        let keysResp = try? await http.getJSON("/ssh_keys?per_page=100", token: tok) as KeysResponse
        let serversResp = try? await http.getJSON("/servers?label_selector=\(DigitalOceanConstants.serverTag)%3Dtrue&per_page=100", token: tok) as ServersResponse

        let sizes = try await typesResp.serverTypes
            .filter { !($0.deprecated ?? false) }
            .map(\.serverSize)
        let regions = try await locResp.locations
            .map { ServerRegion(slug: $0.name, name: ($0.description?.isEmpty == false ? $0.description! : ($0.city ?? $0.name))) }
            .sorted { $0.slug < $1.slug }
        return ServerCatalog(
            sizes: sizes,
            regions: regions.isEmpty ? ServerRegion.defaults(for: .hetzner) : regions,
            sshKeys: keysResp?.sshKeys.map(\.summary) ?? [],
            servers: serversResp?.servers.map(\.summary) ?? []
        )
    }

    public func createServer(token: String, spec: CreateServerSpec) async throws -> ServerSummary {
        let tok = try DigitalOceanClient.cleanToken(token)
        let body = CreateBody(
            name: spec.name,
            serverType: spec.size,
            location: spec.region,
            image: "ubuntu-24.04",
            startAfterCreate: true,
            publicNet: .init(enableIPv4: true, enableIPv6: true),
            labels: [DigitalOceanConstants.serverTag: "true", DigitalOceanConstants.relayTag: "true"],
            sshKeys: spec.sshKeys.compactMap { Int($0.id) },
            userData: spec.userData
        )
        let resp: ServerResponse = try await http.postJSON("/servers", body: body, token: tok)
        return resp.server.summary
    }

    public func getServer(token: String, id: String) async throws -> ServerSummary {
        let tok = try DigitalOceanClient.cleanToken(token)
        let resp: ServerResponse = try await http.getJSON("/servers/\(id)", token: tok)
        return resp.server.summary
    }

    public func destroyServer(token: String, id: String) async throws {
        let tok = try DigitalOceanClient.cleanToken(token)
        try await http.delete("/servers/\(id)", token: tok)
    }

    private struct TypesResponse: Decodable {
        let serverTypes: [RawServerType]
        enum CodingKeys: String, CodingKey { case serverTypes = "server_types" }
    }
    private struct LocationsResponse: Decodable { let locations: [RawLocation] }
    private struct KeysResponse: Decodable {
        let sshKeys: [RawKey]
        enum CodingKeys: String, CodingKey { case sshKeys = "ssh_keys" }
    }
    private struct ServersResponse: Decodable { let servers: [RawServer] }
    private struct ServerResponse: Decodable { let server: RawServer }

    private struct RawLocation: Decodable {
        let name: String
        let description: String?
        let city: String?
    }
    private struct RawPriceAmount: Decodable {
        let net: String?
        let gross: String?
        var value: Double {
            if let net, let v = Double(net) { return v }
            if let gross, let v = Double(gross) { return v }
            return 0
        }
    }
    private struct RawPrice: Decodable {
        let location: String
        let priceHourly: RawPriceAmount
        let priceMonthly: RawPriceAmount
        enum CodingKeys: String, CodingKey {
            case location
            case priceHourly = "price_hourly"
            case priceMonthly = "price_monthly"
        }
    }
    private struct RawServerType: Decodable {
        let name: String
        let description: String?
        let cores: Int
        let memory: Double
        let disk: Int
        let deprecated: Bool?
        let architecture: String?
        let cpuType: String?
        let prices: [RawPrice]?
        enum CodingKeys: String, CodingKey {
            case name, description, cores, memory, disk, deprecated, architecture, prices
            case cpuType = "cpu_type"
        }
        var serverSize: ServerSize {
            let arch: CpuArch = (architecture?.lowercased() == "arm") ? .arm64 : .x86_64
            let list = prices ?? []
            let first = list.first
            let desc: String = switch (arch, cpuType) {
            case (.arm64, _): "Ampere ARM64"
            case (.x86_64, "dedicated"): "Dedicated x86"
            case (.x86_64, "shared"): "Shared x86"
            default: description ?? ""
            }
            return ServerSize(
                slug: name,
                memoryMB: Int((memory * 1024.0).rounded()),
                vcpus: cores,
                diskGB: disk,
                priceMonthly: first?.priceMonthly.value ?? 0,
                priceHourly: first?.priceHourly.value ?? 0,
                regions: list.map(\.location),
                available: !list.isEmpty,
                description: desc,
                currency: .eur,
                architecture: arch
            )
        }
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
    private struct RawServer: Decodable {
        let id: Int
        let name: String
        let status: String
        let created: String?
        let datacenter: RawDC?
        let serverType: RawSummaryType?
        let publicNet: RawPublicNet?
        enum CodingKeys: String, CodingKey {
            case id, name, status, created, datacenter
            case serverType = "server_type"
            case publicNet = "public_net"
        }
        struct RawDC: Decodable { let location: RawLocName? }
        struct RawLocName: Decodable { let name: String }
        struct RawSummaryType: Decodable {
            let name: String
            let cores: Int?
            let memory: Double?
        }
        struct RawPublicNet: Decodable { let ipv4: RawIP? }
        struct RawIP: Decodable { let ip: String }
        var summary: ServerSummary {
            let ip = publicNet?.ipv4?.ip
            return ServerSummary(
                provider: .hetzner,
                id: String(id),
                name: name,
                status: status,
                region: datacenter?.location?.name ?? "",
                sizeSlug: serverType?.name ?? "",
                vcpus: serverType?.cores ?? 0,
                memoryMB: Int(((serverType?.memory ?? 0) * 1024.0).rounded()),
                ipv4: (ip?.isEmpty == false) ? ip : nil,
                createdAt: created ?? ""
            )
        }
    }
    private struct CreateBody: Encodable {
        struct PublicNet: Encodable {
            let enableIPv4: Bool
            let enableIPv6: Bool
            enum CodingKeys: String, CodingKey {
                case enableIPv4 = "enable_ipv4"
                case enableIPv6 = "enable_ipv6"
            }
        }
        let name: String
        let serverType: String
        let location: String
        let image: String
        let startAfterCreate: Bool
        let publicNet: PublicNet
        let labels: [String: String]
        let sshKeys: [Int]
        let userData: String
        enum CodingKeys: String, CodingKey {
            case name, location, image, labels
            case serverType = "server_type"
            case startAfterCreate = "start_after_create"
            case publicNet = "public_net"
            case sshKeys = "ssh_keys"
            case userData = "user_data"
        }
    }
}
