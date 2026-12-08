import Foundation

/// Stage of an ACP coding agent installation on a paired computer (`GET /api/v2/agents`).
public enum AgentInstallStage: String, Codable, Hashable, Sendable {
    case idle
    case installing
    case failed

    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        self = AgentInstallStage(rawValue: raw) ?? .idle
    }
}

/// Current install progress or failure for one agent on a computer.
public struct AgentInstallStatus: Codable, Hashable, Sendable {
    public var stage: AgentInstallStage
    public var detail: String?

    public init(stage: AgentInstallStage = .idle, detail: String? = nil) {
        self.stage = stage
        self.detail = detail
    }
}

/// Status and remote install/sign-in state for one ACP agent on a computer.
public struct ManagedAgent: Codable, Hashable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var installed: Bool
    public var installable: Bool
    public var authenticated: Bool
    public var authMethods: [AuthOption]
    public var install: AgentInstallStatus
    public var auth: AuthPrompt?

    public init(
        id: String,
        name: String,
        installed: Bool,
        installable: Bool,
        authenticated: Bool,
        authMethods: [AuthOption] = [],
        install: AgentInstallStatus = AgentInstallStatus(),
        auth: AuthPrompt? = nil
    ) {
        self.id = id
        self.name = name
        self.installed = installed
        self.installable = installable
        self.authenticated = authenticated
        self.authMethods = authMethods
        self.install = install
        self.auth = auth
    }

    enum CodingKeys: String, CodingKey {
        case id, name, installed, installable, authenticated, install, auth
        case authMethods = "auth_methods"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        installed = try c.decode(Bool.self, forKey: .installed)
        installable = try c.decodeIfPresent(Bool.self, forKey: .installable) ?? false
        authenticated = try c.decodeIfPresent(Bool.self, forKey: .authenticated) ?? false
        authMethods = try c.decodeIfPresent([AuthOption].self, forKey: .authMethods) ?? []
        install = try c.decodeIfPresent(AgentInstallStatus.self, forKey: .install) ?? AgentInstallStatus()
        auth = try c.decodeIfPresent(AuthPrompt.self, forKey: .auth)
    }

    /// Initial prompt shown before the user picks a sign-in method.
    public var initialAuthPrompt: AuthPrompt {
        AuthPrompt(
            agent: id,
            agentName: name,
            methods: authMethods,
            state: .required(message: authenticated
                ? "Re-authenticate or update the API key for \(name)."
                : "Choose how to sign in to \(name) on this computer.")
        )
    }
}

/// Full list of managed ACP agents returned by `GET /api/v2/agents`.
public struct ManagedAgentsStatus: Codable, Hashable, Sendable {
    public var agents: [ManagedAgent]

    public init(agents: [ManagedAgent] = []) {
        self.agents = agents
    }

    /// Whether any agent currently has an active install or sign-in job.
    public var hasActiveWork: Bool {
        agents.contains { agent in
            if agent.install.stage == .installing { return true }
            if case .inProgress = agent.auth?.state { return true }
            return false
        }
    }
}

public struct StartAgentAuthRequest: Codable, Hashable, Sendable {
    public var methodID: String

    public init(methodID: String) {
        self.methodID = methodID
    }

    enum CodingKeys: String, CodingKey {
        case methodID = "method_id"
    }
}

public struct SubmitAgentAuthRequest: Codable, Hashable, Sendable {
    public var code: String

    public init(code: String) {
        self.code = code
    }
}
