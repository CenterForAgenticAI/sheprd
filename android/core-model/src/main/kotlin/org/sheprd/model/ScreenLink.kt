package org.sheprd.model

import java.net.URI
import java.net.URLDecoder

/**
 * A link an agent writes in its chat to a screen of this app: `sheprd://chat/PANE` (an agent's chat,
 * else its terminal), `sheprd://term/PANE`, `sheprd://workspace/WORKSPACE`, or
 * `sheprd://changes/WORKSPACE`, with Herdr's ids. It opens on the chat's own computer, unless
 * [on] names another paired one. It only shows a screen, and never acts. Matches iOS `ScreenLink`.
 */
data class ScreenLink(
    val screen: AgentScreen,
    /** The start of another computer's certificate fingerprint, as written; null for the chat's own computer. */
    val on: String? = null,
) {
    /**
     * The computer it opens on, for a chat on [device]; null when [on] does not name exactly one of
     * [computers], so it never opens on the wrong one.
     */
    fun computer(device: String, computers: List<Computer>): Computer? {
        if (on == null) return computers.firstOrNull { it.device == device }
        if (on.length < MIN_PREFIX) return null
        return computers.filter { it.fingerprint.hex.startsWith(on, ignoreCase = true) }.singleOrNull()
    }

    companion object {
        /** The fewest hex characters of a fingerprint that name a computer, and how many this app writes. */
        const val MIN_PREFIX = 16

        /** The screen [url] names; null for any other link. */
        fun parse(url: String): ScreenLink? {
            val uri = try { URI(url) } catch (_: Exception) { return null }
            if (uri.scheme?.lowercase() != "sheprd") return null
            // One path segment: the id, as written (Herdr's ids keep their case).
            val id = uri.rawPath.orEmpty().split('/').filter { it.isNotEmpty() }.singleOrNull()?.let(::decode)
            if (id.isNullOrEmpty()) return null
            val screen = when (uri.host?.lowercase()) {
                "chat" -> AgentScreen.Chat(id)
                "term" -> AgentScreen.Term(id)
                "workspace" -> AgentScreen.Workspace(id)
                "changes" -> AgentScreen.Changes(id)
                else -> return null
            }
            val hosts = uri.rawQuery.orEmpty().split('&').filter { decode(it.substringBefore('=')) == "on" }
            if (hosts.size > 1) return null
            return ScreenLink(screen, hosts.singleOrNull()?.let { decode(it.substringAfter('=', "")) })
        }

        /** `sheprd://KIND/ID?on=COMPUTER`, with [id] as one path segment. */
        fun write(kind: String, id: String, on: Fingerprint): String =
            "sheprd://$kind/${encode(id)}?on=${on.hex.take(MIN_PREFIX)}"

        // A `+` in a path is itself, not the space a form would mean by it.
        private fun decode(text: String): String = URLDecoder.decode(text.replace("+", "%2B"), "UTF-8")

        /** Percent-encodes all but the characters no part of a URL gives a meaning. */
        private fun encode(text: String): String = buildString {
            for (byte in text.toByteArray(Charsets.UTF_8)) {
                val c = (byte.toInt() and 0xff).toChar()
                if (c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c in "-_.~:") append(c)
                else append("%%%02X".format(byte))
            }
        }
    }
}
