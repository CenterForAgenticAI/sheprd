import Foundation

/// Interactive agent sign-in state carried by `sheprd_chat_protocol::AuthPrompt` (revision 9).
public struct AuthPrompt: Codable, Hashable, Sendable {
    public var agent: String
    public var agentName: String
    public var methods: [AuthOption]
    public var state: AuthState

    public init(agent: String, agentName: String, methods: [AuthOption], state: AuthState) {
        self.agent = agent
        self.agentName = agentName
        self.methods = methods
        self.state = state
    }

    enum CodingKeys: String, CodingKey {
        case agent, methods, state
        case agentName = "agent_name"
    }
}

public struct AuthOption: Codable, Hashable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var description: String?
    public var kind: AuthMethodKind

    public init(id: String, name: String, description: String? = nil, kind: AuthMethodKind) {
        self.id = id
        self.name = name
        self.description = description
        self.kind = kind
    }
}

public enum AuthMethodKind: String, Codable, Hashable, Sendable {
    case oauth
    case deviceCode = "device_code"
    case apiKey = "api_key"
    case other

    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        // Older daemons send OAuth as "o_auth".
        self = raw == "o_auth" ? .oauth : AuthMethodKind(rawValue: raw) ?? .other
    }
}

public enum AuthState: Codable, Hashable, Sendable {
    case required(message: String)
    case inProgress(
        methodID: String,
        url: String?,
        userCode: String?,
        instructions: String,
        expectsCode: Bool,
        codeLabel: String?
    )
    case failed(message: String)

    enum CodingKeys: String, CodingKey {
        case phase, message, url, instructions
        case methodID = "method_id"
        case userCode = "user_code"
        case expectsCode = "expects_code"
        case codeLabel = "code_label"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        switch try c.decode(String.self, forKey: .phase) {
        case "required":
            self = .required(message: try c.decode(String.self, forKey: .message))
        case "in_progress":
            self = .inProgress(
                methodID: try c.decode(String.self, forKey: .methodID),
                url: try c.decodeIfPresent(String.self, forKey: .url),
                userCode: try c.decodeIfPresent(String.self, forKey: .userCode),
                instructions: try c.decode(String.self, forKey: .instructions),
                expectsCode: try c.decodeIfPresent(Bool.self, forKey: .expectsCode) ?? false,
                codeLabel: try c.decodeIfPresent(String.self, forKey: .codeLabel)
            )
        case "failed":
            self = .failed(message: try c.decode(String.self, forKey: .message))
        default:
            self = .required(message: try c.decodeIfPresent(String.self, forKey: .message) ?? "Sign in required")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .required(message):
            try c.encode("required", forKey: .phase)
            try c.encode(message, forKey: .message)
        case let .inProgress(methodID, url, userCode, instructions, expectsCode, codeLabel):
            try c.encode("in_progress", forKey: .phase)
            try c.encode(methodID, forKey: .methodID)
            try c.encodeIfPresent(url, forKey: .url)
            try c.encodeIfPresent(userCode, forKey: .userCode)
            try c.encode(instructions, forKey: .instructions)
            try c.encode(expectsCode, forKey: .expectsCode)
            try c.encodeIfPresent(codeLabel, forKey: .codeLabel)
        case let .failed(message):
            try c.encode("failed", forKey: .phase)
            try c.encode(message, forKey: .message)
        }
    }
}
