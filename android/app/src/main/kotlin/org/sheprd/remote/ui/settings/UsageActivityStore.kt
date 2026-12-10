package org.sheprd.remote.ui.settings

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.sheprd.model.UsageCombine
import org.sheprd.model.UsageMachine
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

    /** The all-computers summary of [range] over [devices], from what was read so far: each computer's own machines, each machine once. */
    fun combined(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, devices: List<String>): UsageCombine.Combined {
        val wholes = wholeSummaries(entries, range, devices)
        return UsageCombine.combine(UsageCombine.plan(wholes), wholes.toMap()) { device, host ->
            entries[UsageActivityKey(device, range, host)]?.summary
        }
    }

    /** The computer that counts machine [host] in [range], null until the computers' summaries of [range] that list it are read. */
    fun owner(entries: Map<UsageActivityKey, UsageActivityEntry>, host: String, range: UsageRange, devices: List<String>): String? =
        UsageCombine.owners(wholeSummaries(entries, range, devices))[host]

    /** Every machine of [devices] in [range], each once, for the machine picker. */
    fun allMachines(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, devices: List<String>): List<UsageMachine> =
        wholeSummaries(entries, range, devices).flatMap { it.second.machines }.distinctBy { it.id }

    /** Whether every online computer's whole summary of [range] has been tried, successfully or not. */
    fun combinedSettled(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, online: List<String>): Boolean =
        online.all { device ->
            val entry = entries[UsageActivityKey(device, range, null)]
            entry != null && !entry.loading && (entry.summary != null || entry.error != null || entry.tooOld)
        }

    /**
     * Reads what the all-computers view of [range] needs: each online
     * computer's whole summary, then, with [parts], the machines an online
     * computer must add alone. Owners are chosen over every computer of
     * [devices] read so far, as [combined] chooses them.
     */
    suspend fun loadCombined(fleet: FleetController, range: UsageRange, devices: List<String>, online: List<String>, parts: Boolean) {
        coroutineScope {
            online.forEach { launch { load(fleet, UsageActivityKey(it, range, null)) } }
        }
        if (!parts) return
        val plan = UsageCombine.plan(wholeSummaries(_entries.value, range, devices))
        coroutineScope {
            for ((device, part) in plan.parts) {
                if (device !in online || part !is UsageCombine.Part.Hosts) continue
                part.hosts.forEach { launch { load(fleet, UsageActivityKey(device, range, it)) } }
            }
        }
    }

    private fun wholeSummaries(
        entries: Map<UsageActivityKey, UsageActivityEntry>,
        range: UsageRange,
        devices: List<String>,
    ): List<Pair<String, UsageSummary>> =
        devices.mapNotNull { device -> entries[UsageActivityKey(device, range, null)]?.summary?.let { device to it } }
}
