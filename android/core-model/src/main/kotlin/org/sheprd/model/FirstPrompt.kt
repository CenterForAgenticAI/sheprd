package org.sheprd.model

import kotlinx.serialization.Serializable

/** What a chat was started with (`GET /api/v2/chat/{pane}/first-prompt`). */
@Serializable
data class FirstPrompt(val id: Long, val text: String) {
    companion object {
        /** The first prompt of a transcript that still reaches back to it. */
        fun of(live: Transcript): FirstPrompt? {
            if (live.truncated) return null
            return live.entries.firstNotNullOfOrNull { entry ->
                (entry.kind as? EntryKind.User)?.let { FirstPrompt(entry.id, it.text) }
            }
        }
    }
}
