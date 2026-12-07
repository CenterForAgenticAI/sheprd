import Foundation
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

/// HTTPS client for DigitalOcean API v2 and the newly-deployed droplet's
/// authenticated `/bootstrap/info` endpoint.
public struct DigitalOceanClient: Sendable {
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
                "Enter a valid DigitalOcean API token."
            case .unauthorized:
                "DigitalOcean rejected the API token. Check that it has Read & Write scopes."
            case let .api(status, message):
                "DigitalOcean error (\(status)): \(message)"
            case .noPublicIP:
                "The droplet did not receive a public IP address in time."
            case let .bootstrapFailed(message):
                "Server setup failed: \(message)"
            case .bootstrapTimeout:
                "The server did not finish bootstrapping in time. Check the droplet console."
            case .invalidResponse:
                "DigitalOcean returned an unexpected response."
            }
        }
    }

    public let baseURL: URL
    private let session: URLSession

    public init(baseURL: URL = URL(string: DigitalOceanConstants.apiBase)!, session: URLSession = .shared) {
        self.baseURL = baseURL
        self.session = session
    }

    public func fetchCatalog(token: String) async throws -> DigitalOceanCatalog {
        let tok = try Self.cleanToken(token)
        async let sizesResp: SizesResponse = getJSON("/sizes?per_page=200", token: tok)
        async let regionsResp: RegionsResponse = getJSON("/regions?per_page=200", token: tok)
        let keysResp = try? await getJSON("/account/keys?per_page=200", token: tok) as KeysResponse
        let dropletsResp = try? await getJSON("/droplets?tag_name=\(DigitalOceanConstants.serverTag)&per_page=100", token: tok) as DropletsResponse

        let sizes = try await sizesResp.sizes
        let regions = try await regionsResp.regions.filter(\.available).sorted { $0.slug < $1.slug }
        return DigitalOceanCatalog(
            sizes: sizes,
            regions: regions.isEmpty ? DropletRegion.defaults : regions,
            sshKeys: keysResp?.sshKeys ?? [],
            droplets: dropletsResp?.droplets.map(\.summary) ?? []
        )
    }

    public func createDroplet(
        token: String,
        name: String,
        region: String,
        size: String,
        sshKeys: [Int],
        userData: String
    ) async throws -> DropletSummary {
        let tok = try Self.cleanToken(token)
        let body = CreateDropletBody(
            name: name,
            region: region,
            size: size,
            image: DigitalOceanConstants.dropletImage,
            monitoring: true,
            tags: [DigitalOceanConstants.serverTag, DigitalOceanConstants.relayTag],
            sshKeys: sshKeys,
            userData: userData
        )
        let resp: DropletResponse = try await postJSON("/droplets", body: body, token: tok)
        return resp.droplet.summary
    }

    public func getDroplet(token: String, id: Int) async throws -> DropletSummary {
        let tok = try Self.cleanToken(token)
        let resp: DropletResponse = try await getJSON("/droplets/\(id)", token: tok)
        return resp.droplet.summary
    }

    public func destroyDroplet(token: String, id: Int) async throws {
        let tok = try Self.cleanToken(token)
        var req = URLRequest(url: endpoint("/droplets/\(id)"))
        req.httpMethod = "DELETE"
        req.setValue("Bearer \(tok)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse else { throw Failure.invalidResponse }
        if http.statusCode == 204 || http.statusCode == 200 || http.statusCode == 404 { return }
        throw Self.apiError(status: http.statusCode, data: data)
    }

    public func waitForPublicIP(token: String, dropletID: Int) async throws -> DropletSummary {
        for _ in 0..<60 {
            try Task.checkCancellation()
            let droplet = try await getDroplet(token: token, id: dropletID)
            if droplet.status == "active", droplet.ipv4 != nil {
                return droplet
            }
            try await Task.sleep(for: .seconds(3))
        }
        throw Failure.noPublicIP
    }

    public func pollBootstrap(
        relayURL: String,
        bootstrapSecret: String,
        expectedIP: String? = nil,
        onRelayUp: @Sendable () -> Void,
        onStatus: @Sendable (ServerBootstrapStatus) -> Void = { _ in }
    ) async throws -> ServerBootstrapInfo {
        let trimmed = relayURL.hasSuffix("/") ? String(relayURL.dropLast()) : relayURL
        guard let healthURL = URL(string: "\(trimmed)/healthz"),
              let infoURL = URL(string: "\(trimmed)/bootstrap/info"),
              let statusURL = URL(string: "\(trimmed)/bootstrap/status")
        else { throw Failure.invalidResponse }

        let authHeader = "Bearer \(bootstrapSecret)"
        var relaySeen = false
        var lastStatus: ServerBootstrapStatus?
        for _ in 0..<140 {
            try Task.checkCancellation()
            if let expectedIP, let host = infoURL.host {
                let resolved = await Task.detached(priority: .utility) {
                    Self.resolveHostIPs(host)
                }.value
                if resolved.isEmpty {
                    try await Task.sleep(for: .seconds(3))
                    continue
                }
                try Self.verifyResolvedIPs(host: host, expectedIP: expectedIP, resolved: resolved)
            }
            var infoReq = URLRequest(url: infoURL)
            infoReq.timeoutInterval = 8
            infoReq.setValue(authHeader, forHTTPHeaderField: "Authorization")
            if let (data, resp) = try? await session.data(for: infoReq),
               let http = resp as? HTTPURLResponse,
               http.statusCode == 200,
               let info = try? JSONDecoder().decode(ServerBootstrapInfo.self, from: data),
               !info.route.isEmpty,
               !info.identity.isEmpty,
               !info.fingerprint.isEmpty
            {
                return info
            }
            var statusReq = URLRequest(url: statusURL)
            statusReq.timeoutInterval = 8
            statusReq.setValue(authHeader, forHTTPHeaderField: "Authorization")
            if let (data, resp) = try? await session.data(for: statusReq),
               let http = resp as? HTTPURLResponse,
               http.statusCode == 200,
               let status = try? JSONDecoder().decode(ServerBootstrapStatus.self, from: data)
            {
                if status.phase == "failed" {
                    let errMsg = status.error?.trimmingCharacters(in: .whitespacesAndNewlines)
                    let fallback = status.message.trimmingCharacters(in: .whitespacesAndNewlines)
                    throw Failure.bootstrapFailed(
                        (errMsg?.isEmpty == false ? errMsg : nil)
                            ?? (fallback.isEmpty ? "cloud-init reported a failure" : fallback)
                    )
                }
                if lastStatus != status {
                    lastStatus = status
                    onStatus(status)
                }
            }
            if !relaySeen {
                var healthReq = URLRequest(url: healthURL)
                healthReq.timeoutInterval = 8
                if let (data, resp) = try? await session.data(for: healthReq),
                   let http = resp as? HTTPURLResponse,
                   http.statusCode == 200,
                   String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) == "ok"
                {
                    relaySeen = true
                    onRelayUp()
                }
            }
            try await Task.sleep(for: .seconds(3))
        }
        throw Failure.bootstrapTimeout
    }

    public static func cleanToken(_ raw: String) throws -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= 512, !trimmed.contains(where: \.isWhitespace) else {
            throw Failure.invalidToken
        }
        return trimmed
    }

    public static func verifyResolvedIPs(host: String, expectedIP: String, resolved: [String]) throws {
        if let bad = resolved.first(where: { $0 != expectedIP }) {
            throw Failure.bootstrapFailed(
                "DNS for \(host) resolved to \(bad), expected droplet IP \(expectedIP)."
            )
        }
    }

    private static func resolveHostIPs(_ host: String) -> [String] {
        var hints = addrinfo(
            ai_flags: 0,
            ai_family: AF_UNSPEC,
            ai_socktype: SOCK_STREAM,
            ai_protocol: 0,
            ai_addrlen: 0,
            ai_canonname: nil,
            ai_addr: nil,
            ai_next: nil
        )
        var result: UnsafeMutablePointer<addrinfo>?
        guard getaddrinfo(host, nil, &hints, &result) == 0, let first = result else {
            return []
        }
        defer { freeaddrinfo(first) }
        var ips: [String] = []
        var cursor: UnsafeMutablePointer<addrinfo>? = first
        while let current = cursor {
            if let addr = current.pointee.ai_addr {
                var buf = [CChar](repeating: 0, count: Int(NI_MAXHOST))
                if getnameinfo(
                    addr,
                    current.pointee.ai_addrlen,
                    &buf,
                    socklen_t(buf.count),
                    nil,
                    0,
                    NI_NUMERICHOST
                ) == 0 {
                    let ip = String(cString: buf)
                    if !ip.isEmpty { ips.append(ip) }
                }
            }
            cursor = current.pointee.ai_next
        }
        return ips
    }

    private func endpoint(_ path: String) -> URL {
        URL(string: baseURL.absoluteString.trimmingCharacters(in: CharacterSet(charactersIn: "/")) + path)!
    }

    private func getJSON<T: Decodable>(_ path: String, token: String) async throws -> T {
        var req = URLRequest(url: endpoint(path))
        req.timeoutInterval = 20
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse else { throw Failure.invalidResponse }
        guard (200..<300).contains(http.statusCode) else {
            throw Self.apiError(status: http.statusCode, data: data)
        }
        return try JSONDecoder().decode(T.self, from: data)
    }

    private func postJSON<Body: Encodable, T: Decodable>(_ path: String, body: Body, token: String) async throws -> T {
        var req = URLRequest(url: endpoint(path))
        req.httpMethod = "POST"
        req.timeoutInterval = 20
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try JSONEncoder().encode(body)
        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse else { throw Failure.invalidResponse }
        guard (200..<300).contains(http.statusCode) else {
            throw Self.apiError(status: http.statusCode, data: data)
        }
        return try JSONDecoder().decode(T.self, from: data)
    }

    private static func apiError(status: Int, data: Data) -> Failure {
        if status == 401 || status == 403 { return .unauthorized }
        struct ErrorBody: Decodable { let message: String? }
        let msg = (try? JSONDecoder().decode(ErrorBody.self, from: data))?.message ?? "HTTP \(status)"
        return .api(status: status, message: msg)
    }
}

private struct SizesResponse: Decodable { let sizes: [DropletSize] }
private struct RegionsResponse: Decodable { let regions: [DropletRegion] }
private struct KeysResponse: Decodable {
    let sshKeys: [DigitalOceanSSHKey]
    enum CodingKeys: String, CodingKey { case sshKeys = "ssh_keys" }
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
    struct RawNetworks: Decodable { let v4: [RawNet]? }
    struct RawNet: Decodable {
        let ipAddress: String
        let type: String
        enum CodingKeys: String, CodingKey {
            case type
            case ipAddress = "ip_address"
        }
    }

    var summary: DropletSummary {
        DropletSummary(
            id: id,
            name: name,
            status: status,
            region: region?.slug ?? "",
            sizeSlug: sizeSlug ?? "",
            vcpus: vcpus ?? 0,
            memoryMB: memory ?? 0,
            ipv4: networks?.v4?.first(where: { $0.type == "public" })?.ipAddress,
            createdAt: createdAt ?? ""
        )
    }
}
