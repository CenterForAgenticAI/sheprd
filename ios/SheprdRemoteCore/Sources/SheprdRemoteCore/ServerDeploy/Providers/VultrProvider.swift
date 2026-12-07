import Foundation

/// Vultr REST API v2 adapter.
/// Resolves Ubuntu 24.04 LTS x64 `os_id` dynamically (fallback 2284), handles
/// UUID instance/SSH-key IDs, base64-encodes `user_data`, and masks placeholder
/// `"0.0.0.0"` IP addresses while provisioning.
public struct VultrProvider: ServerDeployProvider, Sendable {
    public static let apiBase = "https://api.vultr.com/v2"
    private static let fallbackUbuntu24OSID = 2284

    public let kind: ServerProvider = .vultr
    private let http: ServerDeployHTTP

    public init(baseURL: URL = URL(string: Self.apiBase)!, session: URLSession = .shared) {
        self.http = ServerDeployHTTP(baseURL: baseURL, session: session)
    }

    public func fetchCatalog(token: String) async throws -> ServerCatalog {
        let tok = try DigitalOceanClient.cleanToken(token)
        async let plansResp: PlansResponse = http.getJSON("/plans?per_page=500", token: tok)
        async let regionsResp: RegionsResponse = http.getJSON("/regions?per_page=200", token: tok)
        let keysResp = try? await http.getJSON("/ssh-keys?per_page=200", token: tok) as KeysResponse
        let instResp = try? await http.getJSON("/instances?tag=\(DigitalOceanConstants.serverTag)&per_page=100", token: tok) as InstancesResponse

        let sizes = try await plansResp.plans
            .filter { $0.ram >= ServerSize.minMemoryMB && !($0.planType ?? "").hasPrefix("vcg") }
            .map(\.serverSize)
        let regions = try await regionsResp.regions
            .map { r -> ServerRegion in
                let label: String
                if let city = r.city, !city.isEmpty {
                    label = (r.country?.isEmpty == false) ? "\(city) (\(r.country!))" : city
                } else {
                    label = r.id
                }
                return ServerRegion(slug: r.id, name: label)
            }
            .sorted { $0.slug < $1.slug }
        return ServerCatalog(
            sizes: sizes,
            regions: regions.isEmpty ? ServerRegion.defaults(for: .vultr) : regions,
            sshKeys: keysResp?.sshKeys.map(\.summary) ?? [],
            servers: instResp?.instances.map(\.summary) ?? []
        )
    }

    public func createServer(token: String, spec: CreateServerSpec) async throws -> ServerSummary {
        let tok = try DigitalOceanClient.cleanToken(token)
        let osID = await resolveUbuntuOSID(token: tok)
        let keyIDs = spec.sshKeys.map(\.id)
        let body = CreateBody(
            region: spec.region,
            plan: spec.size,
            osID: osID,
            label: spec.name,
            hostname: spec.name,
            tags: [DigitalOceanConstants.serverTag, DigitalOceanConstants.relayTag],
            sshKeyID: keyIDs.isEmpty ? nil : keyIDs,
            userData: Data(spec.userData.utf8).base64EncodedString()
        )
        let resp: InstanceResponse = try await http.postJSON("/instances", body: body, token: tok)
        return resp.instance.summary
    }

    public func getServer(token: String, id: String) async throws -> ServerSummary {
        let tok = try DigitalOceanClient.cleanToken(token)
        let resp: InstanceResponse = try await http.getJSON("/instances/\(id)", token: tok)
        return resp.instance.summary
    }

    public func destroyServer(token: String, id: String) async throws {
        let tok = try DigitalOceanClient.cleanToken(token)
        try await http.delete("/instances/\(id)", token: tok)
    }

    private func resolveUbuntuOSID(token: String) async -> Int {
        guard let resp = try? await http.getJSON("/os?per_page=200", token: token) as OSResponse,
              let match = resp.os.first(where: {
                  ($0.family?.lowercased() == "ubuntu")
                      && ($0.name?.contains("24.04") == true)
                      && ($0.arch?.lowercased() == "x64")
              })
        else {
            return Self.fallbackUbuntu24OSID
        }
        return match.id
    }

    private struct OSResponse: Decodable { let os: [RawOS] }
    private struct RawOS: Decodable {
        let id: Int
        let name: String?
        let arch: String?
        let family: String?
    }
    private struct PlansResponse: Decodable { let plans: [RawPlan] }
    private struct RegionsResponse: Decodable { let regions: [RawRegion] }
    private struct KeysResponse: Decodable {
        let sshKeys: [RawKey]
        enum CodingKeys: String, CodingKey { case sshKeys = "ssh_keys" }
    }
    private struct InstancesResponse: Decodable { let instances: [RawInstance] }
    private struct InstanceResponse: Decodable { let instance: RawInstance }

    private struct RawRegion: Decodable {
        let id: String
        let city: String?
        let country: String?
    }
    private struct RawPlan: Decodable {
        let id: String
        let vcpuCount: Int
        let ram: Int
        let disk: Int
        let monthlyCost: Double
        let hourlyCost: Double?
        let planType: String?
        let locations: [String]?
        enum CodingKeys: String, CodingKey {
            case id, ram, disk, locations
            case vcpuCount = "vcpu_count"
            case monthlyCost = "monthly_cost"
            case hourlyCost = "hourly_cost"
            case planType = "type"
        }
        var serverSize: ServerSize {
            let desc: String = switch planType {
            case "voc-c": "CPU Optimized"
            case "voc-g": "General Purpose"
            case "voc-m": "Memory Optimized"
            case "voc-s": "Storage Optimized"
            case "vhf": "High Frequency"
            case "vhp": "High Performance"
            case "vc2": "Regular Cloud"
            default: planType ?? ""
            }
            return ServerSize(
                slug: id,
                memoryMB: ram,
                vcpus: vcpuCount,
                diskGB: disk,
                priceMonthly: monthlyCost,
                priceHourly: hourlyCost ?? (monthlyCost / 672.0),
                regions: locations ?? [],
                available: true,
                description: desc,
                currency: .usd,
                architecture: .x86_64
            )
        }
    }
    private struct RawKey: Decodable {
        let id: String
        let name: String
        let sshKey: String?
        enum CodingKeys: String, CodingKey {
            case id, name
            case sshKey = "ssh_key"
        }
        var summary: ServerSSHKey {
            ServerSSHKey(id: id, name: name, fingerprint: "", publicKey: sshKey)
        }
    }
    private struct RawInstance: Decodable {
        let id: String
        let label: String?
        let hostname: String?
        let status: String?
        let region: String?
        let plan: String?
        let vcpuCount: Int?
        let ram: Int?
        let mainIP: String?
        let dateCreated: String?
        enum CodingKeys: String, CodingKey {
            case id, label, hostname, status, region, plan, ram
            case vcpuCount = "vcpu_count"
            case mainIP = "main_ip"
            case dateCreated = "date_created"
        }
        var summary: ServerSummary {
            let displayName = (label?.isEmpty == false) ? label! : (hostname ?? id)
            let ip = mainIP.flatMap { (!$0.isEmpty && $0 != "0.0.0.0") ? $0 : nil }
            return ServerSummary(
                provider: .vultr,
                id: id,
                name: displayName,
                status: status ?? "",
                region: region ?? "",
                sizeSlug: plan ?? "",
                vcpus: vcpuCount ?? 0,
                memoryMB: ram ?? 0,
                ipv4: ip,
                createdAt: dateCreated ?? ""
            )
        }
    }
    private struct CreateBody: Encodable {
        let region: String
        let plan: String
        let osID: Int
        let label: String
        let hostname: String
        let tags: [String]
        let sshKeyID: [String]?
        let userData: String
        enum CodingKeys: String, CodingKey {
            case region, plan, label, hostname, tags
            case osID = "os_id"
            case sshKeyID = "sshkey_id"
            case userData = "user_data"
        }
    }
}
