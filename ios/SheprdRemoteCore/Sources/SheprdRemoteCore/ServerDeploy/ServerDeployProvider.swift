import Foundation
import zlib

/// Request to provision one Ubuntu 24.04 VM with `cloud-init` on any provider.
public struct CreateServerSpec: Sendable {
    public let name: String
    public let region: String
    public let size: String
    public let sshKeys: [ServerSSHKey]
    public let userData: String

    public init(
        name: String,
        region: String,
        size: String,
        sshKeys: [ServerSSHKey],
        userData: String
    ) {
        self.name = name
        self.region = region
        self.size = size
        self.sshKeys = sshKeys
        self.userData = userData
    }
}

/// Uniform cloud VM lifecycle protocol implemented by DigitalOcean, Hetzner,
/// Linode (Akamai), and Vultr.
public protocol ServerDeployProvider: Sendable {
    var kind: ServerProvider { get }
    func fetchCatalog(token: String) async throws -> ServerCatalog
    func createServer(token: String, spec: CreateServerSpec) async throws -> ServerSummary
    func getServer(token: String, id: String) async throws -> ServerSummary
    func destroyServer(token: String, id: String) async throws
}

public extension ServerDeployProvider {
    func waitForPublicIP(token: String, serverID: String) async throws -> ServerSummary {
        for _ in 0..<60 {
            try Task.checkCancellation()
            let server = try await getServer(token: token, id: serverID)
            if server.isReady {
                return server
            }
            try await Task.sleep(for: .seconds(3))
        }
        throw DigitalOceanClient.Failure.noPublicIP
    }
}

/// Factory returning the provider client for `provider`.
public enum ServerDeployProviders {
    public static func client(for provider: ServerProvider, session: URLSession = .shared) -> any ServerDeployProvider {
        switch provider {
        case .digitalOcean: DigitalOceanClient(session: session)
        case .hetzner: HetznerProvider(session: session)
        case .linode: LinodeProvider(session: session)
        case .vultr: VultrProvider(session: session)
        }
    }
}

/// Provider-agnostic HTTPS poller for `/healthz`, `/bootstrap/status`, and `/bootstrap/info`.
public struct BootstrapPoller: Sendable {
    private let session: URLSession

    public init(session: URLSession = .shared) {
        self.session = session
    }

    public func pollBootstrap(
        relayURL: String,
        bootstrapSecret: String,
        onRelayUp: @Sendable () -> Void,
        onStatus: @Sendable (ServerBootstrapStatus) -> Void = { _ in }
    ) async throws -> ServerBootstrapInfo {
        let trimmed = relayURL.hasSuffix("/") ? String(relayURL.dropLast()) : relayURL
        guard let healthURL = URL(string: "\(trimmed)/healthz"),
              let infoURL = URL(string: "\(trimmed)/bootstrap/info"),
              let statusURL = URL(string: "\(trimmed)/bootstrap/status")
        else {
            throw DigitalOceanClient.Failure.invalidResponse
        }
        var relayUpNotified = false
        var lastStatus: ServerBootstrapStatus?

        for _ in 0..<140 {
            try Task.checkCancellation()

            var infoReq = URLRequest(url: infoURL)
            infoReq.timeoutInterval = 8
            infoReq.setValue("Bearer \(bootstrapSecret)", forHTTPHeaderField: "Authorization")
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
            statusReq.setValue("Bearer \(bootstrapSecret)", forHTTPHeaderField: "Authorization")
            if let (data, resp) = try? await session.data(for: statusReq),
               let http = resp as? HTTPURLResponse,
               http.statusCode == 200,
               let status = try? JSONDecoder().decode(ServerBootstrapStatus.self, from: data)
            {
                if status.phase == "failed" {
                    let detail = [status.error, status.message]
                        .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
                        .first(where: { !$0.isEmpty }) ?? "cloud-init reported a failure"
                    throw DigitalOceanClient.Failure.bootstrapFailed(detail)
                }
                if lastStatus != status {
                    lastStatus = status
                    onStatus(status)
                }
            }

            if !relayUpNotified {
                var healthReq = URLRequest(url: healthURL)
                healthReq.timeoutInterval = 6
                if let (data, resp) = try? await session.data(for: healthReq),
                   let http = resp as? HTTPURLResponse,
                   http.statusCode == 200,
                   String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) == "ok"
                {
                    relayUpNotified = true
                    onRelayUp()
                }
            }

            try await Task.sleep(for: .seconds(3))
        }
        throw DigitalOceanClient.Failure.bootstrapTimeout
    }
}

/// Shared bearer-authenticated JSON HTTP client used by all 4 provider adapters.
struct ServerDeployHTTP: Sendable {
    let baseURL: URL
    let session: URLSession

    func getJSON<T: Decodable>(_ path: String, token: String) async throws -> T {
        var req = URLRequest(url: endpoint(path))
        req.timeoutInterval = 20
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        let (data, response) = try await session.data(for: req)
        return try decode(data: data, response: response)
    }

    func postJSON<B: Encodable, T: Decodable>(_ path: String, body: B, token: String) async throws -> T {
        var req = URLRequest(url: endpoint(path))
        req.httpMethod = "POST"
        req.timeoutInterval = 25
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        req.httpBody = try JSONEncoder().encode(body)
        let (data, response) = try await session.data(for: req)
        return try decode(data: data, response: response)
    }

    func delete(_ path: String, token: String) async throws {
        var req = URLRequest(url: endpoint(path))
        req.httpMethod = "DELETE"
        req.timeoutInterval = 20
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse else {
            throw DigitalOceanClient.Failure.invalidResponse
        }
        if http.statusCode == 204 || http.statusCode == 200 || http.statusCode == 202 || http.statusCode == 404 {
            return
        }
        throw Self.apiError(status: http.statusCode, data: data)
    }

    private func endpoint(_ path: String) -> URL {
        let base = baseURL.absoluteString.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let suffix = path.hasPrefix("/") ? path : "/\(path)"
        return URL(string: base + suffix) ?? baseURL
    }

    private func decode<T: Decodable>(data: Data, response: URLResponse) throws -> T {
        guard let http = response as? HTTPURLResponse else {
            throw DigitalOceanClient.Failure.invalidResponse
        }
        guard (200..<300).contains(http.statusCode) else {
            throw Self.apiError(status: http.statusCode, data: data)
        }
        do {
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            throw DigitalOceanClient.Failure.invalidResponse
        }
    }

    static func apiError(status: Int, data: Data) -> DigitalOceanClient.Failure {
        if status == 401 || status == 403 {
            return .unauthorized
        }
        if let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            if let msg = json["message"] as? String, !msg.isEmpty {
                return .api(status: status, message: msg)
            }
            if let errStr = json["error"] as? String, !errStr.isEmpty {
                return .api(status: status, message: errStr)
            }
            if let errObj = json["error"] as? [String: Any], let msg = errObj["message"] as? String, !msg.isEmpty {
                return .api(status: status, message: msg)
            }
            if let errs = json["errors"] as? [[String: Any]], let reason = errs.first?["reason"] as? String, !reason.isEmpty {
                return .api(status: status, message: reason)
            }
        }
        return .api(status: status, message: "HTTP \(status)")
    }
}

/// Gzip-compresses UTF-8 text using Darwin's built-in `zlib` (for Linode's
/// 16 KiB base64 `metadata.user_data` limit).
public enum GzipEncoder {
    public static func compress(_ text: String) -> Data? {
        let input = Data(text.utf8)
        guard !input.isEmpty else { return Data() }

        var stream = z_stream()
        let initStatus = deflateInit2_(
            &stream,
            Z_BEST_COMPRESSION,
            Z_DEFLATED,
            MAX_WBITS + 16,
            MAX_MEM_LEVEL,
            Z_DEFAULT_STRATEGY,
            ZLIB_VERSION,
            Int32(MemoryLayout<z_stream>.size)
        )
        guard initStatus == Z_OK else { return nil }
        defer { deflateEnd(&stream) }

        var output = Data(count: max(1024, input.count / 2))
        var status: Int32 = Z_OK
        input.withUnsafeBytes { inPtr in
            guard let base = inPtr.bindMemory(to: Bytef.self).baseAddress else { return }
            stream.next_in = UnsafeMutablePointer<Bytef>(mutating: base)
            stream.avail_in = uInt(input.count)

            repeat {
                if Int(stream.total_out) >= output.count {
                    output.count += max(1024, input.count / 2)
                }
                let outCount = output.count
                output.withUnsafeMutableBytes { outPtr in
                    guard let outBase = outPtr.bindMemory(to: Bytef.self).baseAddress else { return }
                    stream.next_out = outBase.advanced(by: Int(stream.total_out))
                    stream.avail_out = uInt(outCount - Int(stream.total_out))
                    status = deflate(&stream, Z_FINISH)
                }
            } while status == Z_OK
        }
        guard status == Z_STREAM_END else { return nil }
        output.count = Int(stream.total_out)
        return output
    }
}
