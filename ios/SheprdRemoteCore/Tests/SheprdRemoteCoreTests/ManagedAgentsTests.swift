import Foundation
import SheprdRemoteCore
import Testing

@Suite("ManagedAgents")
struct ManagedAgentsTests {
    @Test func decodesDaemonAgentsPayload() throws {
        let json = """
        {
          "agents": [
            {
              "id": "claude",
              "name": "Claude",
              "installed": true,
              "installable": true,
              "authenticated": true,
              "auth_methods": [
                {"id": "oauth", "name": "Sign in with Claude", "description": "Opens Claude sign-in.", "kind": "oauth"},
                {"id": "api_key", "name": "Use Anthropic API Key", "kind": "api_key"}
              ],
              "install": {"stage": "idle"}
            },
            {
              "id": "gemini",
              "name": "Gemini",
              "installed": false,
              "installable": true,
              "authenticated": false,
              "install": {"stage": "installing", "detail": "Installing Gemini CLI…"}
            }
          ]
        }
        """
        let status = try JSONDecoder().decode(ManagedAgentsStatus.self, from: Data(json.utf8))
        #expect(status.agents.count == 2)
        #expect(status.hasActiveWork)

        let claude = try #require(status.agents.first { $0.id == "claude" })
        #expect(claude.installed)
        #expect(claude.authenticated)
        #expect(claude.authMethods.count == 2)

        let gemini = try #require(status.agents.first { $0.id == "gemini" })
        #expect(!gemini.installed)
        #expect(gemini.installable)
        #expect(gemini.install.stage == .installing)
        #expect(gemini.install.detail == "Installing Gemini CLI…")
    }

    @Test(arguments: [
        ("oauth", AuthMethodKind.oauth),
        ("o_auth", .oauth),
        ("device_code", .deviceCode),
        ("api_key", .apiKey),
        ("passkey", .other),
    ])
    func readsEveryAuthMethodKind(wire: String, kind: AuthMethodKind) throws {
        let json = #"{"id": "m", "name": "Sign in", "kind": "\#(wire)"}"#
        let option = try JSONDecoder().decode(AuthOption.self, from: Data(json.utf8))
        #expect(option.kind == kind)
    }
}
