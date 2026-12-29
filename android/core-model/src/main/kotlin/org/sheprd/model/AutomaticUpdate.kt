package org.sheprd.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put

/**
 * A prompt Sheprd itself sent to wake the agent: news of a watched pull
 * request, a report from a chat this one started, the CPU, memory, or disk
 * space it waited for, or the automatic move its agent asked for. The Rust library's `automatic`
 * call (`crates/sheprd-fleet-ffi`) reads it with the desktop's own reader,
 * so a phone never shows one as the person's words.
 */
@Serializable
data class AutomaticUpdate(
    /** `pull_requests`, `workers`, `cpu`, `memory`, `disk`, or `move`. */
    val kind: String,
    /** The news on one line, when it tells some. */
    val headline: String? = null,
    /** The same shorter, with a mark, for the line it draws in the chat. */
    val digest: UpdateDigest? = null,
    val news: List<News> = emptyList(),
) {
    /** What it says of one pull request, worker, the computer, or a move. */
    @Serializable
    data class News(val subject: String, val url: String? = null, val items: List<String> = emptyList())

    val isPullRequests: Boolean get() = kind == "pull_requests"
    val isCpu: Boolean get() = kind == "cpu"
    val isMemory: Boolean get() = kind == "memory"
    val isDisk: Boolean get() = kind == "disk"
    val isMove: Boolean get() = kind == "move"
    val name: String get() = when {
        isPullRequests -> "Pull request update"
        isCpu -> "CPU update"
        isMemory -> "Memory update"
        isDisk -> "Disk space update"
        isMove -> "Move update"
        else -> "Agent report"
    }
    val url: String? get() = news.firstNotNullOfOrNull { it.url }

    companion object {
        /** Whether [text] is worth asking the library about: every update opens so. */
        fun mayBe(text: String): Boolean = text.startsWith("Automatic update from Sheprd")

        /** The library call for [text]. */
        fun request(text: String): String = buildJsonObject {
            put("call", "automatic")
            put("text", text)
        }.toString()

        /** The update in the library's [answer], or null when the text is not one. */
        fun read(answer: String): AutomaticUpdate? = runCatching {
            val ok = SheprdJson.parseToJsonElement(answer).jsonObject["ok"]?.jsonObject?.get("update") as? JsonObject ?: return null
            SheprdJson.decodeFromJsonElement<AutomaticUpdate>(ok)
        }.getOrNull()
    }
}
