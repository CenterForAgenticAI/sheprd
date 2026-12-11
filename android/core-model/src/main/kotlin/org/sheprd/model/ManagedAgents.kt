package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** Stage of an ACP coding agent installation on a paired computer (`GET /api/v2/agents`). */
@Serializable
enum class AgentInstallStage {
    @SerialName("idle") IDLE,
    @SerialName("installing") INSTALLING,
    @SerialName("failed") FAILED,
}

@Serializable
data class AgentInstallStatus(
    val stage: AgentInstallStage = AgentInstallStage.IDLE,
    val detail: String? = null,
)

@Serializable
data class ManagedAgent(
    val id: String,
    val name: String,
    val installed: Boolean,
    val installable: Boolean = false,
    val authenticated: Boolean = false,
    @SerialName("auth_methods") val authMethods: List<AuthOption> = emptyList(),
    val install: AgentInstallStatus = AgentInstallStatus(),
    val auth: AuthPrompt? = null,
) {
    /** Initial sign-in prompt shown before the user picks a method. */
    fun initialAuthPrompt(): AuthPrompt = AuthPrompt(
        agent = id,
        agentName = name,
        methods = authMethods,
        state = AuthState.Required(
            message = if (authenticated) {
                "Re-authenticate or update the API key for $name."
            } else {
                "Choose how to sign in to $name on this computer."
            },
        ),
    )
}

@Serializable
data class ManagedAgentsStatus(
    val agents: List<ManagedAgent> = emptyList(),
) {
    val hasActiveWork: Boolean
        get() = agents.any { it.install.stage == AgentInstallStage.INSTALLING || it.auth?.state is AuthState.InProgress }
}

@Serializable
data class StartAgentAuthRequest(
    @SerialName("method_id") val methodId: String,
)

@Serializable
data class SubmitAgentAuthRequest(
    val code: String,
)
