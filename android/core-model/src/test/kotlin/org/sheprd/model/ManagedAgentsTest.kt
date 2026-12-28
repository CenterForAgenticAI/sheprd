package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ManagedAgentsTest {
    @Test
    fun decodesDaemonManagedAgentsPayload() {
        val raw = """
            {
              "agents": [
                {
                  "id": "claude",
                  "name": "Claude",
                  "installed": true,
                  "installable": true,
                  "authenticated": true,
                  "auth_methods": [
                    {"id": "oauth", "name": "Sign in with Claude", "kind": "oauth"},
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
        """.trimIndent()
        val parsed = SheprdJson.decodeFromString(ManagedAgentsStatus.serializer(), raw)
        assertEquals(2, parsed.agents.size)
        assertTrue(parsed.hasActiveWork)

        val claude = parsed.agents.first { it.id == "claude" }
        assertTrue(claude.installed)
        assertTrue(claude.authenticated)
        assertEquals(2, claude.authMethods.size)

        val gemini = parsed.agents.first { it.id == "gemini" }
        assertFalse(gemini.installed)
        assertTrue(gemini.installable)
        assertEquals(AgentInstallStage.INSTALLING, gemini.install.stage)
        assertEquals("Installing Gemini CLI…", gemini.install.detail)
    }

    @Test
    fun authPromptReadsEveryAuthMethodKind() {
        val kinds = mapOf(
            "oauth" to AuthMethodKind.OAUTH,
            "o_auth" to AuthMethodKind.OAUTH,
            "device_code" to AuthMethodKind.DEVICE_CODE,
            "api_key" to AuthMethodKind.API_KEY,
            "passkey" to AuthMethodKind.OTHER,
        )
        for ((wire, kind) in kinds) {
            val raw = """
                {"agent": "claude", "agent_name": "Claude",
                 "methods": [{"id": "m", "name": "Sign in", "kind": "$wire"}],
                 "state": {"phase": "required", "message": "Sign in required"}}
            """.trimIndent()
            val prompt = SheprdJson.decodeFromString(AuthPrompt.serializer(), raw)
            assertEquals(wire, kind, prompt.methods.single().kind)
        }
    }
}
