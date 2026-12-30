package org.sheprd.model

import kotlinx.serialization.Serializable

/** What the person has an agent act as, such as a reviewer (`sheprd_chat_protocol::Role`). */
@Serializable
data class AgentRole(
    val id: String,
    val name: String,
    /** A mark by name, such as `shield`; one this app does not know draws as a star. */
    val icon: String = "other",
    /** A key of `Tokens.role`; one this app does not know draws as slate. */
    val color: String = "other",
)

/** Part of a conversation held under one role, or none, after entry [after]; null from the start. */
@Serializable
data class RoleStretch(val after: Long? = null, val role: AgentRole? = null)

/** Which role held the conversation when, oldest first. */
@Serializable
data class Roles(val stretches: List<RoleStretch> = emptyList()) {
    /** The role the agent acts in now. */
    val current: AgentRole? get() = stretches.lastOrNull()?.role

    /** The role the prompt [entry] was sent in. */
    fun at(entry: Long): AgentRole? = stretches.lastOrNull { it.after == null || it.after < entry }?.role
}

/** What a prompt shows of roles: the one its answer was given in, and the switch it came with. */
data class PromptRole(val role: AgentRole?, val was: AgentRole?, val switched: Boolean) {
    /** The words of the switch, as the desktop says them. */
    val switchText: String
        get() = when {
            role != null && was != null -> "Now ${role.name} · was ${was.name}"
            role != null -> "Now ${role.name}"
            else -> "No role · was ${was?.name.orEmpty()}"
        }

    companion object {
        /**
         * The roles of [prompts], in order. The role a conversation starts in is
         * no switch, and one picked while a turn runs takes over with the next prompt.
         */
        fun of(roles: Roles?, prompts: List<Long>): Map<Long, PromptRole> {
            if (roles == null || roles.stretches.isEmpty()) return emptyMap()
            var last: AgentRole? = null
            return prompts.withIndex().associate { (index, prompt) ->
                val role = roles.at(prompt)
                val was = last
                last = role
                prompt to PromptRole(role, was, switched = index > 0 && role != was)
            }
        }
    }
}

/** A role with what it tells the agent: listed by `GET /api/v2/roles`, and sent back to pick it. */
@Serializable
data class RoleBrief(
    val id: String,
    val name: String,
    val icon: String = "other",
    val color: String = "other",
    val instructions: String,
    val model: String? = null,
    val modes: List<String> = emptyList(),
) {
    val role: AgentRole get() = AgentRole(id, name, icon, color)

    /** The permission mode it asks for first, as a short word beside its name. */
    val modeLabel: String? get() = modes.firstOrNull()?.replace('_', '-')

    /**
     * The first line of its instructions, on what the agent does:
     * "You are the builder: you turn…" reads "You turn…".
     */
    val summary: String
        get() {
            val line = instructions.lineSequence().map { it.trim() }.firstOrNull { it.isNotEmpty() }.orEmpty()
            val said = if (line.startsWith("You are")) line.substringAfter(": ", line) else line
            return said.replaceFirstChar { it.uppercase() }
        }
}

@Serializable
data class RoleList(val roles: List<RoleBrief> = emptyList())
