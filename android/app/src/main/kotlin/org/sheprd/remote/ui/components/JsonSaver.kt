package org.sheprd.remote.ui.components

import androidx.compose.runtime.saveable.Saver
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json

private val saverJson = Json { ignoreUnknownKeys = true }

/**
 * Saves a serializable value as JSON for `rememberSaveable`. A value saved by an
 * older build that no longer decodes restores as null, so the caller's initial value is used.
 */
fun <T> jsonSaver(serializer: KSerializer<T>): Saver<T, String> = Saver(
    save = { saverJson.encodeToString(serializer, it) },
    restore = { raw ->
        try {
            saverJson.decodeFromString(serializer, raw)
        } catch (_: IllegalArgumentException) {
            // SerializationException is an IllegalArgumentException.
            null
        }
    },
)
