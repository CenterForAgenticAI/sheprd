package org.sheprd.remote.data

import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.sheprd.model.ShortcutSync
import org.sheprd.model.TextShortcuts
import org.sheprd.remote.net.RemoteClient
import java.util.concurrent.ConcurrentHashMap

/**
 * Keeps this phone's text shortcuts in step with every paired computer's copy
 * (`shortcuts_ms` in each home, `GET/PUT /api/v2/shortcuts`), matching iOS's
 * `ShortcutStore` and `Fleet+Offers`. The decisions live in [ShortcutSync]; this feeds
 * it, in order, on one coroutine, and runs the fetches and offers it asks for.
 */
class ShortcutSyncCoordinator(
    private val scope: CoroutineScope,
    private val repository: AppRepository,
    private val sessionFor: suspend (String) -> Pair<RemoteClient, String>,
) {
    private sealed interface Event {
        data class Edited(val shortcuts: TextShortcuts) : Event
        data class Home(val device: String, val updatedMs: Long?) : Event
        data class Offline(val device: String) : Event
        data class Fetched(val device: String, val copy: TextShortcuts) : Event
        data class FetchFailed(val device: String) : Event
        data class Answered(val device: String, val copy: TextShortcuts, val offered: TextShortcuts) : Event
    }

    private val events = Channel<Event>(Channel.UNLIMITED)

    /** One request at a time per computer, so offers reach it in the order they were made. */
    private val requests = ConcurrentHashMap<String, Mutex>()

    init {
        scope.launch { run() }
        scope.launch {
            repository.settingsFlow.map { it.shortcuts }.distinctUntilChanged().collect { events.send(Event.Edited(it)) }
        }
    }

    /** A computer's home reported its shortcuts' edit time; `null` from a computer too old to keep them. */
    fun home(device: String, updatedMs: Long?) {
        events.trySend(Event.Home(device, updatedMs))
    }

    /** The computer went offline or was forgotten. */
    fun offline(device: String) {
        events.trySend(Event.Offline(device))
    }

    private suspend fun run() {
        // Start from the saved list, never the empty default, so a computer cannot replace it unseen.
        val sync = ShortcutSync(repository.settingsFlow.first().shortcuts)
        // Lists this coordinator saved, oldest first: their echoes from the settings flow are not edits.
        val written = ArrayDeque<TextShortcuts>()
        for (event in events) {
            if (event is Event.Edited) {
                val echo = written.indexOfFirst { it == event.shortcuts }
                if (echo >= 0) {
                    // The flow may skip intermediate values, so earlier saves are settled too.
                    repeat(echo + 1) { written.removeFirst() }
                    continue
                }
            }
            val before = sync.local
            val now = System.currentTimeMillis()
            val actions = when (event) {
                is Event.Edited -> sync.edit(event.shortcuts.shortcuts, event.shortcuts.sort, now)
                is Event.Home -> sync.home(event.updatedMs, event.device, now)
                is Event.Offline -> emptyList<ShortcutSync.Action>().also { sync.offline(event.device) }
                is Event.Fetched -> sync.fetched(event.copy, event.device, now)
                is Event.FetchFailed -> sync.fetchFailed(event.device)
                is Event.Answered -> sync.answered(event.copy, event.offered, event.device, now)
            }
            val after = sync.local
            if (event is Event.Edited) {
                // Save what the edit became within bounds (at most 64, tidied), so the phone shows
                // what computers keep, unless the person edited the list again since.
                if (!after.sameContent(event.shortcuts)) save(written, after) { it == event.shortcuts }
            } else if (after != before) {
                // Keep a copy from a computer, unless the person edited the list since.
                save(written, after) { it.sameContent(before) || it.sameContent(after) }
            }
            actions.forEach(::perform)
        }
    }

    private suspend fun save(written: ArrayDeque<TextShortcuts>, next: TextShortcuts, unchanged: (TextShortcuts) -> Boolean) {
        var saved = false
        repository.updateSettings { s ->
            if (unchanged(s.shortcuts) && s.shortcuts != next) {
                saved = true
                s.copy(shortcuts = next)
            } else {
                s
            }
        }
        if (saved) {
            written.addLast(next)
            while (written.size > MAX_PENDING_ECHOES) written.removeFirst()
        }
    }

    private fun perform(action: ShortcutSync.Action) {
        scope.launch {
            val device = action.device
            requests.getOrPut(device) { Mutex() }.withLock {
                try {
                    val (client, bearer) = sessionFor(device)
                    when (action) {
                        is ShortcutSync.Action.Fetch ->
                            events.send(Event.Fetched(device, client.getShortcuts(bearer)))
                        is ShortcutSync.Action.Offer ->
                            events.send(Event.Answered(device, client.offerShortcuts(action.copy, bearer), action.copy))
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.w(TAG, "shortcut ${action::class.simpleName} failed for $device: ${e.message}")
                    if (action is ShortcutSync.Action.Fetch) events.send(Event.FetchFailed(device))
                }
            }
        }
    }

    private companion object {
        const val TAG = "ShortcutSync"
        const val MAX_PENDING_ECHOES = 16
    }
}
