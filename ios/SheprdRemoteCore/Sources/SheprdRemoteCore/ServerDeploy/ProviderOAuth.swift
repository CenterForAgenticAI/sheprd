import Foundation

/// Multi-provider OAuth 2.0 support for iOS (`ASWebAuthenticationSession`):
/// - DigitalOcean: RFC 7591 DCR + PKCE (`DigitalOceanOAuth`) — works out of the box.
/// - Linode / Akamai: Public client implicit grant (`response_type=token`)
///   returning `#access_token=...` to `herdr-remote://oauth/linode`.
/// - Vultr: Authorization Code + PKCE (S256) returning `?code=...` to
///   `herdr-remote://oauth/vultr`, with `refresh_token` support.
/// - Hetzner Cloud: No OAuth 2.0 API (static project token only).
public enum ProviderOAuthAvailability: Equatable, Sendable {
    case ready
    case needsClientID(appsURL: URL, infoPlistKey: String, redirectURI: String)
    case unsupported
}

public enum ProviderOAuthSession: Equatable, Sendable {
    case digitalOcean(DigitalOceanOAuthRequest)
    case linode(clientID: String, state: String, authorizeURL: URL)
    case vultr(clientID: String, redirectURI: String, state: String, codeVerifier: String, authorizeURL: URL)

    public var authorizeURL: URL {
        switch self {
        case let .digitalOcean(req): req.authorizeURL
        case let .linode(_, _, url): url
        case let .vultr(_, _, _, _, url): url
        }
    }
}

public struct ServerProviderOAuth: Sendable {
    public static let linodeBuiltinClientID = ""
    public static let vultrBuiltinClientID = ""

    public static let linodeBaseURL = "https://login.linode.com"
    public static let linodeScope = "linodes:read_write account:read_only"
    public static let linodeMobileRedirectURI = "herdr-remote://oauth/linode"

    public static let vultrBaseURL = "https://login.vultr.com"
    public static let vultrScope = "openid offline_access"
    public static let vultrMobileRedirectURI = "herdr-remote://oauth/vultr"

    private let digitalOcean: DigitalOceanOAuth
    private let vultrBase: String
    private let session: URLSession

    public init(
        digitalOcean: DigitalOceanOAuth = DigitalOceanOAuth(),
        vultrBaseURL: String = Self.vultrBaseURL,
        session: URLSession = .shared
    ) {
        self.digitalOcean = digitalOcean
        self.vultrBase = vultrBaseURL.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        self.session = session
    }

    public static func clientID(for provider: ServerProvider) -> String? {
        let plistKey: String
        let envKey: String
        let builtin: String
        switch provider {
        case .linode:
            plistKey = "SheprdLinodeOAuthClientId"
            envKey = "SHEPRD_LINODE_OAUTH_CLIENT_ID"
            builtin = linodeBuiltinClientID
        case .vultr:
            plistKey = "SheprdVultrOAuthClientId"
            envKey = "SHEPRD_VULTR_OAUTH_CLIENT_ID"
            builtin = vultrBuiltinClientID
        case .digitalOcean, .hetzner:
            return nil
        }
        if let env = ProcessInfo.processInfo.environment[envKey]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !env.isEmpty
        {
            return env
        }
        if let plist = Bundle.main.object(forInfoDictionaryKey: plistKey) as? String {
            let trimmed = plist.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty { return trimmed }
        }
        let trimmed = builtin.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    public static func availability(for provider: ServerProvider) -> ProviderOAuthAvailability {
        switch provider {
        case .digitalOcean:
            return .ready
        case .hetzner:
            return .unsupported
        case .linode:
            if clientID(for: .linode) != nil { return .ready }
            return .needsClientID(
                appsURL: URL(string: "https://cloud.linode.com/profile/clients")!,
                infoPlistKey: "SheprdLinodeOAuthClientId",
                redirectURI: linodeMobileRedirectURI
            )
        case .vultr:
            if clientID(for: .vultr) != nil { return .ready }
            return .needsClientID(
                appsURL: URL(string: "https://my.vultr.com/settings/#settingsapi")!,
                infoPlistKey: "SheprdVultrOAuthClientId",
                redirectURI: vultrMobileRedirectURI
            )
        }
    }

    public func beginAuthorization(for provider: ServerProvider) async throws -> ProviderOAuthSession {
        switch provider {
        case .digitalOcean:
            let req = try await digitalOcean.beginAuthorization()
            return .digitalOcean(req)
        case .hetzner:
            throw DigitalOceanOAuthError.invalidResponse("Hetzner Cloud does not support OAuth; use an API token.")
        case .linode:
            guard let cid = Self.clientID(for: .linode) else {
                throw DigitalOceanOAuthError.invalidResponse("Linode OAuth client ID is not configured.")
            }
            let state = DigitalOceanOAuth.randomURLSafe(byteCount: 24)
            let url = try Self.buildLinodeAuthorizeURL(clientID: cid, redirectURI: Self.linodeMobileRedirectURI, state: state)
            return .linode(clientID: cid, state: state, authorizeURL: url)
        case .vultr:
            guard let cid = Self.clientID(for: .vultr) else {
                throw DigitalOceanOAuthError.invalidResponse("Vultr OAuth client ID is not configured.")
            }
            let verifier = DigitalOceanOAuth.randomURLSafe(byteCount: 48)
            let challenge = DigitalOceanOAuth.pkceChallenge(verifier: verifier)
            let state = DigitalOceanOAuth.randomURLSafe(byteCount: 24)
            let url = try Self.buildVultrAuthorizeURL(
                baseURL: vultrBase,
                clientID: cid,
                redirectURI: Self.vultrMobileRedirectURI,
                state: state,
                challenge: challenge
            )
            return .vultr(clientID: cid, redirectURI: Self.vultrMobileRedirectURI, state: state, codeVerifier: verifier, authorizeURL: url)
        }
    }

    public func completeAuthorization(session pending: ProviderOAuthSession, callbackURL: URL) async throws -> DigitalOceanOAuthTokens {
        switch pending {
        case let .digitalOcean(req):
            let code = try DigitalOceanOAuth.parseCallback(url: callbackURL, expectedState: req.state)
            return try await digitalOcean.exchangeCode(request: req, code: code)
        case let .linode(clientID, state, _):
            return try Self.parseLinodeCallback(url: callbackURL, clientID: clientID, expectedState: state)
        case let .vultr(clientID, redirectURI, state, verifier, _):
            let code = try DigitalOceanOAuth.parseCallback(url: callbackURL, expectedState: state)
            return try await exchangeVultrCode(clientID: clientID, code: code, redirectURI: redirectURI, verifier: verifier)
        }
    }

    public func refresh(provider: ServerProvider, tokens: DigitalOceanOAuthTokens) async throws -> DigitalOceanOAuthTokens {
        guard let refreshToken = tokens.refreshToken else {
            throw DigitalOceanClient.Failure.unauthorized
        }
        switch provider {
        case .digitalOcean:
            return try await digitalOcean.refresh(clientID: tokens.clientID, refreshToken: refreshToken)
        case .vultr:
            return try await refreshVultr(clientID: tokens.clientID, refreshToken: refreshToken)
        case .linode, .hetzner:
            throw DigitalOceanClient.Failure.unauthorized
        }
    }

    public func revoke(provider: ServerProvider, token: String) async {
        if provider == .digitalOcean {
            await digitalOcean.revoke(token: token)
        }
    }

    public static func buildLinodeAuthorizeURL(
        baseURL: String = linodeBaseURL,
        clientID: String,
        redirectURI: String,
        state: String
    ) throws -> URL {
        guard var comps = URLComponents(string: "\(baseURL.trimmingCharacters(in: CharacterSet(charactersIn: "/")))/oauth/authorize") else {
            throw DigitalOceanOAuthError.invalidResponse("Invalid Linode OAuth URL")
        }
        comps.queryItems = [
            URLQueryItem(name: "response_type", value: "token"),
            URLQueryItem(name: "client_id", value: clientID),
            URLQueryItem(name: "redirect_uri", value: redirectURI),
            URLQueryItem(name: "scopes", value: linodeScope),
            URLQueryItem(name: "state", value: state),
        ]
        guard let url = comps.url else {
            throw DigitalOceanOAuthError.invalidResponse("Could not build Linode authorize URL")
        }
        return url
    }

    public static func parseLinodeCallback(
        url: URL,
        clientID: String,
        expectedState: String
    ) throws -> DigitalOceanOAuthTokens {
        let fragment = url.fragment ?? ""
        var comps = URLComponents()
        comps.percentEncodedQuery = fragment
        let items = Dictionary(uniqueKeysWithValues: (comps.queryItems ?? []).compactMap { item -> (String, String)? in
            guard let v = item.value else { return nil }
            return (item.name, v)
        })
        guard items["state"] == expectedState else {
            throw DigitalOceanOAuthError.invalidResponse("Linode sign-in state mismatch. Please try again.")
        }
        if let err = items["error"] {
            throw DigitalOceanOAuthError.invalidResponse(items["error_description"] ?? err)
        }
        guard let accessToken = items["access_token"], !accessToken.isEmpty else {
            throw DigitalOceanOAuthError.invalidResponse("Linode did not return an access token.")
        }
        let expiresAt: UInt64? = items["expires_in"].flatMap(UInt64.init).map {
            UInt64(Date().timeIntervalSince1970) + $0
        }
        return DigitalOceanOAuthTokens(
            clientID: clientID,
            accessToken: accessToken,
            refreshToken: nil,
            expiresAtUnix: expiresAt
        )
    }

    public static func buildVultrAuthorizeURL(
        baseURL: String = vultrBaseURL,
        clientID: String,
        redirectURI: String,
        state: String,
        challenge: String
    ) throws -> URL {
        guard var comps = URLComponents(string: "\(baseURL.trimmingCharacters(in: CharacterSet(charactersIn: "/")))/oauth/authorize") else {
            throw DigitalOceanOAuthError.invalidResponse("Invalid Vultr OAuth URL")
        }
        comps.queryItems = [
            URLQueryItem(name: "response_type", value: "code"),
            URLQueryItem(name: "client_id", value: clientID),
            URLQueryItem(name: "redirect_uri", value: redirectURI),
            URLQueryItem(name: "scope", value: vultrScope),
            URLQueryItem(name: "state", value: state),
            URLQueryItem(name: "code_challenge", value: challenge),
            URLQueryItem(name: "code_challenge_method", value: "S256"),
        ]
        guard let url = comps.url else {
            throw DigitalOceanOAuthError.invalidResponse("Could not build Vultr authorize URL")
        }
        return url
    }

    private func exchangeVultrCode(clientID: String, code: String, redirectURI: String, verifier: String) async throws -> DigitalOceanOAuthTokens {
        try await postVultrTokenForm(clientID: clientID, params: [
            "grant_type": "authorization_code",
            "client_id": clientID,
            "code": code,
            "redirect_uri": redirectURI,
            "code_verifier": verifier,
        ])
    }

    private func refreshVultr(clientID: String, refreshToken: String) async throws -> DigitalOceanOAuthTokens {
        try await postVultrTokenForm(clientID: clientID, params: [
            "grant_type": "refresh_token",
            "client_id": clientID,
            "refresh_token": refreshToken,
        ])
    }

    private func postVultrTokenForm(clientID: String, params: [String: String]) async throws -> DigitalOceanOAuthTokens {
        guard let url = URL(string: "\(vultrBase)/oauth/token") else {
            throw DigitalOceanOAuthError.invalidResponse("Invalid Vultr token URL")
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        var comps = URLComponents()
        comps.queryItems = params.map { URLQueryItem(name: $0.key, value: $0.value) }
        request.httpBody = Data((comps.percentEncodedQuery ?? "").utf8)

        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse else {
            throw DigitalOceanOAuthError.invalidResponse("Invalid Vultr OAuth response")
        }
        guard (200..<300).contains(http.statusCode) else {
            throw DigitalOceanOAuthError.providerError(status: http.statusCode, message: "HTTP \(http.statusCode)")
        }
        struct TokenResponse: Decodable {
            let accessToken: String
            let refreshToken: String?
            let expiresIn: UInt64?
            enum CodingKeys: String, CodingKey {
                case accessToken = "access_token"
                case refreshToken = "refresh_token"
                case expiresIn = "expires_in"
            }
        }
        let decoded = try JSONDecoder().decode(TokenResponse.self, from: data)
        let expiresAt = decoded.expiresIn.map { UInt64(Date().timeIntervalSince1970) + $0 }
        return DigitalOceanOAuthTokens(
            clientID: clientID,
            accessToken: decoded.accessToken,
            refreshToken: decoded.refreshToken,
            expiresAtUnix: expiresAt
        )
    }
}
