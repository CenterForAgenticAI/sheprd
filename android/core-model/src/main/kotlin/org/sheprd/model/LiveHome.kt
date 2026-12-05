package org.sheprd.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive

/**
 * The `home_changes` message: what changed of the last home the socket sent
 * (`docs/ios-app-plan.md`, "The v2 wire, exactly"). [home] holds every field
 * but only the workspaces that changed; [order] names every workspace in
 * order, so one missing from [home] is the one held.
 */
@Serializable
data class HomeChanges(val home: Home, val order: List<String>) {
    /** The whole home this makes of [held]; null without one, or when it names a workspace neither carries. */
    fun appliedTo(held: Home?): Home? {
        if (held == null) return null
        val changed = home.workspaces.associateBy { it.id }
        val kept = held.workspaces.associateBy { it.id }
        val workspaces = order.map { id -> changed[id] ?: kept[id] ?: return null }
        return home.copy(workspaces = workspaces)
    }
}

/** A `home_changes` that could not be read as a whole home: the socket must close. */
class HomeChangesLost(message: String) : Exception(message)

/**
 * A live socket's home, held so its `home_changes` read as whole homes: the
 * rest of the app only ever sees `home`. One per socket, as the computer
 * starts each socket's home with a whole one.
 */
class LiveHome {
    private var held: Home? = null

    /**
     * The event [text] carries, a `home_changes` read as the home it makes;
     * null for a message this app cannot read, which is skipped. Throws
     * [HomeChangesLost] when a change cannot be applied, since later changes
     * would build on a wrong home; the socket's next connection starts with
     * a whole one.
     */
    @Synchronized
    @Throws(HomeChangesLost::class)
    fun event(text: String): LiveEvent? {
        val element = runCatching { SheprdJson.parseToJsonElement(text) }.getOrNull()
        val type = (element as? JsonObject)?.get("type")?.let { runCatching { it.jsonPrimitive.contentOrNull }.getOrNull() }
        if (type == "home_changes") {
            val changes = runCatching { SheprdJson.decodeFromJsonElement(HomeChanges.serializer(), element!!) }
                .getOrElse {
                    held = null
                    throw HomeChangesLost("a home change did not decode: ${it.message}")
                }
            val home = changes.appliedTo(held) ?: run {
                held = null
                throw HomeChangesLost("a home change names a workspace this app does not hold")
            }
            held = home
            return LiveEvent.HomeEvent(home)
        }
        val event = element?.let { runCatching { SheprdJson.decodeFromJsonElement(LiveEvent.serializer(), it) }.getOrNull() }
        when {
            event is LiveEvent.HomeEvent -> held = event.home
            // Later changes would have nothing to build on.
            type == "home" -> held = null
        }
        return event
    }
}
