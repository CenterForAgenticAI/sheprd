package org.sheprd.remote.ui.chat

import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.sheprd.model.PaneKey

/** What the person has typed and picked in one chat's composer but not sent. */
internal class ChatDraft {
    var text by mutableStateOf("")
    var images by mutableStateOf<List<Uri>>(emptyList())

    val isEmpty: Boolean get() = text.isEmpty() && images.isEmpty()

    fun clear() {
        text = ""
        images = emptyList()
    }
}

/**
 * Unsent composer drafts, one per pane, kept for the life of the app process so
 * leaving a chat, rotating, or changing appearance does not lose a message.
 */
internal object ChatDrafts {
    private val drafts = HashMap<PaneKey, ChatDraft>()

    /** The draft for [key]; empty drafts of other panes are dropped as they are no longer needed. */
    fun of(key: PaneKey): ChatDraft {
        drafts.entries.removeAll { (other, draft) -> other != key && draft.isEmpty }
        return drafts.getOrPut(key) { ChatDraft() }
    }
}
