package org.sheprd.remote.net

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonPrimitive

/** A projection of the host's own settings. Unknown or private values appear as Custom. */
@Serializable
internal data class HostSettings(val platform: String, val revision: String, val fields: List<Field>) {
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
