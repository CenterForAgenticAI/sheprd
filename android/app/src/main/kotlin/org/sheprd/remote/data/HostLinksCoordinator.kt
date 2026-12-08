package org.sheprd.remote.data

import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.sheprd.fleetlog.HostLink
import org.sheprd.fleetlog.HostState
import org.sheprd.model.Computer
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.RemoteStatusException
import java.util.concurrent.ConcurrentHashMap

/**
 * Pairs this phone with the other hosts each directly paired computer vouches for (`GET /api/v2/hosts`,
 * `POST /api/v2/hosts/{host}/pair`), matching iOS `HostLinks.swift` and `HostPairings.swift`.
 *
 * - Automatically posts a fresh device key for hosts in `allowed` state.
 * - Exposes `offered`, `asking`, `pending`, `failed`, and unheld `paired` hosts so the Workspaces
 *   tab can render them under their vouching computer with a one-tap Pair / Retry action.
 * - Polls every 2 seconds while any posted key is waiting for enrollment.
 */
class HostLinksCoordinator(
    private val scope: CoroutineScope,
    private val computersProvider: () -> List<Computer>,
    private val sessionProvider: suspend (String) -> Pair<RemoteClient, String>,
    private val onHostPaired: (Computer) -> Unit,
) {
    private data class PendingKey(
        val key: DeviceKey,
        val sinceMs: Long,
    )

    private val rawHostsByDevice = ConcurrentHashMap<String, List<HostLink>>()
    private val pendingByDevice = ConcurrentHashMap<String, ConcurrentHashMap<String, PendingKey>>()
    private val lastAskedMs = ConcurrentHashMap<String, Long>()
    private val pollJobs = ConcurrentHashMap<String, Job>()
    private val postingKeys = ConcurrentHashMap.newKeySet<String>()

    private val _rowsByDevice = MutableStateFlow<Map<String, List<HostLink>>>(emptyMap())
    val rowsByDevice: StateFlow<Map<String, List<HostLink>>> = _rowsByDevice.asStateFlow()

    private val _posting = MutableStateFlow<Set<String>>(emptySet())
    val posting: StateFlow<Set<String>> = _posting.asStateFlow()

    /** Checks [computer]'s vouched hosts when it comes online (at most once per minute unless [force]). */
    fun onComputerOnline(computer: Computer, force: Boolean = false) {
        // Computers paired via another host are never asked so pairings do not chain.
        if (computer.via != null) return
        val now = System.currentTimeMillis()
        val last = lastAskedMs[computer.device]
        if (!force && last != null && now - last < CHECK_INTERVAL_MS) return
        lastAskedMs[computer.device] = now
        startFollow(computer, automatic = true)
    }

    /** Manually pairs or retries [hostId] through its vouching computer [throughDevice]. */
    fun pairHost(throughDevice: String, hostId: String) {
        val computer = computersProvider().firstOrNull { it.device == throughDevice } ?: return
        scope.launch {
            postKey(computer, hostId)
            startFollow(computer, automatic = false)
        }
    }

    fun forget(computer: Computer) {
        pollJobs.remove(computer.device)?.cancel()
        rawHostsByDevice.remove(computer.device)
        pendingByDevice.remove(computer.device)
        lastAskedMs.remove(computer.device)
        rebuildRows()
    }

    fun onComputersChanged() {
        rebuildRows()
    }

    private fun startFollow(computer: Computer, automatic: Boolean) {
        if (pollJobs[computer.device]?.isActive == true) return
        pollJobs[computer.device] = scope.launch {
            try {
                follow(computer, automatic = automatic)
            } finally {
                pollJobs.remove(computer.device)
            }
        }
    }

    private suspend fun follow(computer: Computer, automatic: Boolean) {
        var first = automatic
        var failures = 0
        while (scope.isActive) {
            val listed = listHosts(computer)
            if (listed != null) {
                failures = 0
                val paired = applyUpdate(computer, listed)
                paired.forEach(onHostPaired)
                if (first) {
                    val pending = pendingByDevice[computer.device]
                    val autoHosts = listed.filter { it.state is HostState.Allowed && pending?.containsKey(it.host) != true }
                    for (host in autoHosts) {
                        postKey(computer, host.host)
                    }
                    first = false
                }
                rebuildRows()
            } else {
                failures += 1
                if (failures >= LIST_RETRIES) return
            }

            val waiting = pendingByDevice[computer.device]?.isNotEmpty() == true
            if (!waiting) return
            delay(POLL_INTERVAL_MS)
        }
    }

    private suspend fun listHosts(computer: Computer): List<HostLink>? = try {
        val (client, bearer) = sessionProvider(computer.device)
        client.listHosts(bearer)
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Log.d(TAG, "${computer.name} listed no hosts: ${e.message}")
        null
    }

    private suspend fun postKey(computer: Computer, hostId: String) {
        val token = postingKey(computer.device, hostId)
        if (!postingKeys.add(token)) return
        _posting.value = postingKeys.toSet()
        try {
            val key = DeviceKey.create()
            val (client, bearer) = sessionProvider(computer.device)
            val answer = client.pairHost(hostId, key.publicKeyBase64Url, bearer)
            val pendingMap = pendingByDevice.getOrPut(computer.device) { ConcurrentHashMap() }
            pendingMap[hostId] = PendingKey(key = key, sinceMs = System.currentTimeMillis())
            updateHostState(computer.device, hostId, answer)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(TAG, "${computer.name} refused pair for $hostId: ${e.message}")
            pendingByDevice[computer.device]?.remove(hostId)
            updateHostState(computer.device, hostId, HostState.Failed(describeFailure(e)))
        } finally {
            postingKeys.remove(token)
            _posting.value = postingKeys.toSet()
            rebuildRows()
        }
    }

    private fun applyUpdate(computer: Computer, hosts: List<HostLink>): List<Computer> {
        rawHostsByDevice[computer.device] = hosts
        val pendingMap = pendingByDevice[computer.device] ?: return emptyList()
        val hostIds = hosts.mapTo(HashSet()) { it.host }
        pendingMap.keys.retainAll(hostIds)

        val now = System.currentTimeMillis()
        val held = computersProvider()
        val newlyPaired = ArrayList<Computer>()

        for (link in hosts) {
            val waiting = pendingMap[link.host] ?: continue
            if (now - waiting.sinceMs >= PATIENCE_MS) {
                pendingMap.remove(link.host)
                continue
            }
            when (val st = link.state) {
                HostState.Asking, HostState.Pending -> continue
                is HostState.Paired -> {
                    pendingMap.remove(link.host)
                    val alreadyDirect = held.any { it.fingerprint == st.fingerprint && it.via == null }
                    if (!alreadyDirect) {
                        newlyPaired.add(
                            Computer(
                                device = st.device,
                                name = st.computer.ifBlank { link.name },
                                origins = st.origins.filter { Computer.isDirectOrigin(it) },
                                fingerprint = st.fingerprint,
                                keyKind = waiting.key.kind,
                                keyRef = waiting.key.keyRef,
                                via = computer.fingerprint.hex,
                            ),
                        )
                    }
                }
                HostState.Offered, HostState.Allowed, is HostState.Failed -> {
                    pendingMap.remove(link.host)
                }
            }
        }
        return newlyPaired
    }

    private fun updateHostState(deviceId: String, hostId: String, state: HostState) {
        val current = rawHostsByDevice[deviceId] ?: return
        rawHostsByDevice[deviceId] = current.map { link ->
            if (link.host == hostId) link.copy(state = state) else link
        }
    }

    private fun rebuildRows() {
        val held = computersProvider()
        val out = LinkedHashMap<String, List<HostLink>>()
        for ((deviceId, hosts) in rawHostsByDevice) {
            val pc = held.firstOrNull { it.device == deviceId } ?: continue
            if (pc.via != null) continue
            val pendingMap = pendingByDevice[deviceId]
            val waiting = hosts.filter { pendingMap?.containsKey(it.host) == true }
            val offers = hosts.filter { link ->
                if (pendingMap?.containsKey(link.host) == true) return@filter false
                when (val st = link.state) {
                    HostState.Offered, is HostState.Failed ->
                        held.none { it.name.equals(link.name, ignoreCase = true) }
                    is HostState.Paired ->
                        held.none { it.fingerprint == st.fingerprint }
                    HostState.Allowed, HostState.Asking, HostState.Pending -> false
                }
            }
            val rows = waiting + offers
            if (rows.isNotEmpty()) out[deviceId] = rows
        }
        _rowsByDevice.value = out
    }

    private fun describeFailure(e: Exception): String = when (e) {
        is RemoteStatusException -> when (e.statusCode) {
            429 -> "Already being paired. Try again in a minute."
            404 -> "The computer no longer knows this host."
            else -> e.message ?: "Pairing failed"
        }
        else -> e.message ?: "Pairing failed"
    }

    companion object {
        private const val TAG = "SheprdHosts"
        private const val CHECK_INTERVAL_MS = 60_000L
        private const val POLL_INTERVAL_MS = 2_000L
        private const val PATIENCE_MS = 10 * 60_000L
        private const val LIST_RETRIES = 15

        fun postingKey(deviceId: String, hostId: String): String = "$deviceId:$hostId"
    }
}
