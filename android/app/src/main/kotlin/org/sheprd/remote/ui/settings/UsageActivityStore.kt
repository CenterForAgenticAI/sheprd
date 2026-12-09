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

    /** The all-computers view: the sum of what was read, and how many computers it counts. */
    data class Combined(val summary: UsageSummary?, val counted: Int)

    /** The all-computers summary of [range] over [devices], from what was read so far: each computer's own machines, each machine once. */
    fun combined(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, devices: List<String>): Combined {
        val wholes = wholeSummaries(entries, range, devices)
        val owners = UsageCombine.owners(wholes)
        val parts = wholes.flatMap { (device, summary) ->
            when (val part = UsageCombine.part(device, summary, owners)) {
                UsageCombine.Part.Whole -> listOf(summary)
                is UsageCombine.Part.Hosts -> part.hosts.mapNotNull { entries[UsageActivityKey(device, range, it)]?.summary }
                UsageCombine.Part.Nothing -> emptyList()
            }
        }
        return Combined(UsageCombine.merge(parts), wholes.size)
    }

    /** The computer that counts machine [host] in the all-computers view: its owner by tokens, else the first that lists it. */
    fun owner(entries: Map<UsageActivityKey, UsageActivityEntry>, host: String, range: UsageRange, devices: List<String>): String? {
        val wholes = wholeSummaries(entries, range, devices)
        return UsageCombine.owners(wholes)[host]
            ?: wholes.firstOrNull { (_, summary) -> summary.machines.any { it.id == host } }?.first
    }

    /** Every machine of [devices], each once, for the machine picker. */
    fun allMachines(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, devices: List<String>): List<UsageMachine> =
        wholeSummaries(entries, range, devices).flatMap { it.second.machines }.distinctBy { it.id }

    /** Whether every online computer's whole summary of [range] has been tried, successfully or not. */
    fun combinedSettled(entries: Map<UsageActivityKey, UsageActivityEntry>, range: UsageRange, online: List<String>): Boolean =
        online.all { device ->
            val entry = entries[UsageActivityKey(device, range, null)]
            entry != null && !entry.loading && (entry.summary != null || entry.error != null || entry.tooOld)
        }

    /**
     * Reads what the all-computers view of [range] needs from [online]: each
     * computer's whole summary, then, where computers share synced machines,
     * each one's own machines alone.
     */
    suspend fun loadCombined(fleet: FleetController, range: UsageRange, online: List<String>) {
        coroutineScope {
            online.forEach { launch { load(fleet, UsageActivityKey(it, range, null)) } }
        }
        val wholes = wholeSummaries(_entries.value, range, online)
        val owners = UsageCombine.owners(wholes)
        coroutineScope {
            for ((device, summary) in wholes) {
                val part = UsageCombine.part(device, summary, owners) as? UsageCombine.Part.Hosts ?: continue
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
