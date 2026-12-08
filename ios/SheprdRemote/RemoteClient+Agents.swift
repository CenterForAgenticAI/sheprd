import Foundation
import SheprdRemoteCore

extension RemoteClient {
    // MARK: Managed ACP Agents

    /// Installed/missing ACP coding agents and auth status on this computer.
    func computerAgents(bearer: String) async throws -> ManagedAgentsStatus {
        try await send("GET", "/api/v2/agents", bearer: bearer, timeout: 15)
    }

    /// Starts installing a missing ACP agent on this computer.
    func installComputerAgent(_ agentID: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send("POST", "/api/v2/agents/\(Self.segment(agentID))/install", bearer: bearer, timeout: 15)
    }

    /// Starts a headless sign-in flow for an installed ACP agent on this computer.
    func startComputerAgentAuth(_ agentID: String, methodID: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send(
            "POST",
            "/api/v2/agents/\(Self.segment(agentID))/auth/start",
            body: StartAgentAuthRequest(methodID: methodID),
            bearer: bearer,
            timeout: 15
        )
    }

    /// Submits an authorization code or API key to an active agent sign-in flow.
    func submitComputerAgentAuth(_ agentID: String, code: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send(
            "POST",
            "/api/v2/agents/\(Self.segment(agentID))/auth/submit",
            body: SubmitAgentAuthRequest(code: code),
            bearer: bearer,
            timeout: 15
        )
    }

    /// Cancels an active agent sign-in flow on this computer.
    func cancelComputerAgentAuth(_ agentID: String, bearer: String) async throws -> ManagedAgentsStatus {
        try await send("POST", "/api/v2/agents/\(Self.segment(agentID))/auth/cancel", bearer: bearer, timeout: 15)
    }
}
