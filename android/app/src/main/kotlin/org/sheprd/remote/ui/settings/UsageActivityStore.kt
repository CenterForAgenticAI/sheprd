package org.sheprd.remote.ui.settings

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.loadUsageActivity
import org.sheprd.remote.net.RemoteStatusException
import java.util.TimeZone

/** One computer's activity query: its range and optional fleet host filter. */
data class UsageActivityKey(val device: String, val range: UsageRange, val host: String?)

data class UsageActivityEntry(
    val summary: UsageSummary? = null,
    /** The daemon predates `/api/v2/usage/activity` (HTTP 404). */
    val tooOld: Boolean = false,
    val error: String? = null,
    val loading: Boolean = false,
)

/**
 * Activity summaries kept across visits to the Usage page, so returning to
 * it, or switching back to a range already seen, shows data at once while a
 * fresh copy loads.
 */
object UsageActivityStore {
    private val _entries = MutableStateFlow<Map<UsageActivityKey, UsageActivityEntry>>(emptyMap())
    val entries: StateFlow<Map<UsageActivityKey, UsageActivityEntry>> = _entries.asStateFlow()

    /** Fetches [key] unless a fetch for it is already running. */
    suspend fun load(fleet: FleetController, key: UsageActivityKey) {
        var started = false
        _entries.update { current ->
            val prev = current[key]
            started = prev?.loading != true
            if (started) current + (key to (prev ?: UsageActivityEntry()).copy(loading = true, error = null)) else current
        }
        if (!started) return
        try {
            val tzMinutes = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
            val result = fleet.loadUsageActivity(key.device, key.range, tzMinutes, key.host)
            val failure = result.exceptionOrNull()
            if (failure is CancellationException) throw failure
            _entries.update { current ->
                val prev = current[key] ?: UsageActivityEntry()
                val next = result.fold(
                    onSuccess = { prev.copy(summary = it, tooOld = false, error = null, loading = false) },
                    onFailure = { err ->
                        if (err is RemoteStatusException && err.statusCode == 404) {
                            prev.copy(tooOld = true, error = null, loading = false)
                        } else {
                            prev.copy(error = err.message ?: "Could not load usage", loading = false)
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
