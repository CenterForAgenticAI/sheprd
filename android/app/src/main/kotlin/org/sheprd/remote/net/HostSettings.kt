package org.sheprd.remote.net

import java.io.IOException
import okhttp3.ResponseBody
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonPrimitive

/** A projection of the host's own settings. Unknown or private values appear as Custom. */
@Serializable
internal data class HostSettings(val platform: String, val revision: String, val fields: List<Field>) {
    companion object {
        const val PATH = "/api/v2/host-settings"
        const val MAX_BYTES = 128 * 1024L
    }

    init {
        require(fields.size <= 128 && fields.all { it.options.size <= 64 }) {
            "This computer returned too many settings or choices."
        }
    }

    @Serializable
    data class Field(
        val key: String,
        val title: String,
        val page: String,
        val group: String,
        val value: JsonPrimitive?,
        val options: List<Choice>,
    ) {
        fun matches(query: String) = listOf(title, group, page, key).any { it.contains(query, ignoreCase = true) }

        fun label(selected: JsonPrimitive?) =
            options.find { it.value == selected }?.title ?: selected?.content ?: "Custom"
    }

    @Serializable
    data class Choice(val title: String, val value: JsonPrimitive)

    @Serializable
    data class Edit(val key: String, val value: JsonPrimitive, val revision: String)
}

/** Bound decoded bytes even for chunked, compressed or unsuccessful responses. */
internal fun ResponseBody.readHostSettings(): String {
    val input = source()
    if (contentLength() > HostSettings.MAX_BYTES || input.request(HostSettings.MAX_BYTES + 1)) {
        throw IOException("This computer's settings response is too large.")
    }
    return input.readUtf8()
}
