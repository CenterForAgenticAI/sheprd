package org.sheprd.model

/**
 * What the person ticked, switched, folded, and chose in one panel. It stays
 * on this phone: the agent never learns of it. As on the desktop, a pick
 * holds until it matches what the agent says.
 */
data class RailPicks(
    private val flags: Map<String, Boolean> = emptyMap(),
    private val choices: Map<String, String> = emptyMap(),
) {
    fun isOn(id: String, default: Boolean): Boolean = flags[id] ?: default

    fun set(id: String, on: Boolean, default: Boolean): RailPicks =
        copy(flags = if (on == default) flags - id else flags + (id to on))

    fun choice(id: String, default: String?): String? = choices[id] ?: default

    fun choose(id: String, option: String, default: String?): RailPicks =
        copy(choices = if (option == default) choices - id else choices + (id to option))
}

/**
 * The picks in every panel of the chats, by [ChatRail.Keyed.key], for as long
 * as the app runs: a page or a chat closed and opened again shows them as
 * they were.
 */
data class RailPickBook(private val chats: Map<PaneKey, Map<String, RailPicks>> = emptyMap()) {
    fun of(chat: PaneKey): Map<String, RailPicks> = chats[chat].orEmpty()

    fun with(chat: PaneKey, panel: String, change: (RailPicks) -> RailPicks): RailPickBook {
        val picks = of(chat)
        return RailPickBook(chats + (chat to picks + (panel to change(picks[panel] ?: RailPicks()))))
    }

    /** Without the panels that [rail], all the chat has now, no longer lists. */
    fun keeping(chat: PaneKey, rail: ChatRail): RailPickBook {
        val picks = chats[chat] ?: return this
        val kept = picks.filterKeys { key -> rail.all.any { it.key == key } }
        return if (kept.size == picks.size) this else RailPickBook(if (kept.isEmpty()) chats - chat else chats + (chat to kept))
    }

    fun forgetting(device: String): RailPickBook = RailPickBook(chats.filterKeys { it.device != device })
}
