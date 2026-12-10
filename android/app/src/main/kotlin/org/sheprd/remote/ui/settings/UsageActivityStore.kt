package org.sheprd.remote.ui.settings

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.loadUsageActivity
import org.sheprd.remote.data.loadUsageYou
import org.sheprd.remote.net.RemoteStatusException
import java.util.TimeZone

/** The phone's current offset from UTC in minutes, east positive, as the usage endpoints expect. */
internal fun phoneUtcOffsetMinutes(): Int = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000

/** One computer's activity query: its range and optional fleet host filter. */
data class UsageActivityKey(val device: String, val range: UsageRange, val host: String?)

/** One computer's You page query. */
data class UsageYouKey(val device: String, val range: YouRange)

data class UsageLoadEntry<T>(
    val summary: T? = null,
    /** The daemon predates the endpoint (HTTP 404). */
    val tooOld: Boolean = false,
    val error: String? = null,
    val loading: Boolean = false,
)

/**
 * Summaries kept across visits to the Usage page, so returning to it, or
 * switching back to a range already seen, shows data at once while a fresh
 * copy loads.
 */
open class UsageLoadStore<K, T>(private val fallbackError: String) {
    private val _entries = MutableStateFlow<Map<K, UsageLoadEntry<T>>>(emptyMap())
    val entries: StateFlow<Map<K, UsageLoadEntry<T>>> = _entries.asStateFlow()

    /** Runs [fetch] for [key] with the phone's UTC offset in minutes, unless a fetch for it is already running. */
    protected suspend fun fetchInto(key: K, fetch: suspend (tzMinutes: Int) -> Result<T>) {
        var started = false
        _entries.update { current ->
            val prev = current[key]
            started = prev?.loading != true
            if (started) current + (key to (prev ?: UsageLoadEntry()).copy(loading = true, error = null)) else current
        }
        if (!started) return
        try {
            val result = fetch(phoneUtcOffsetMinutes())
            val failure = result.exceptionOrNull()
            if (failure is CancellationException) throw failure
            _entries.update { current ->
                val prev = current[key] ?: UsageLoadEntry()
                val next = result.fold(
                    onSuccess = { prev.copy(summary = it, tooOld = false, error = null, loading = false) },
                    onFailure = { err ->
                        if (err is RemoteStatusException && err.statusCode == 404) {
                            prev.copy(tooOld = true, error = null, loading = false)
                        } else {
                            prev.copy(error = err.message ?: fallbackError, loading = false)
                        }
                    },
                )
                current + (key to next)
            }
        } finally {
            _entries.update { current ->
                val entry = current[key]
                if (entry != null && entry.loading) current + (key to entry.copy(loading = false)) else current
            }
        }
    }
}

object UsageActivityStore : UsageLoadStore<UsageActivityKey, UsageSummary>("Could not load usage") {
    suspend fun load(fleet: FleetController, key: UsageActivityKey) =
        fetchInto(key) { tz -> fleet.loadUsageActivity(key.device, key.range, tz, key.host) }
}

object UsageYouStore : UsageLoadStore<UsageYouKey, YouSummary>("Could not load your usage") {
    suspend fun load(fleet: FleetController, key: UsageYouKey) =
        fetchInto(key) { tz -> fleet.loadUsageYou(key.device, key.range, tz) }
}
