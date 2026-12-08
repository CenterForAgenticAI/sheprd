package org.sheprd.remote.data

import android.os.Build
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.sheprd.model.ApiModels
import org.sheprd.model.Base64Url
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.PairingLink
import org.sheprd.model.RelayRecord
import org.sheprd.nearby.NearbyComputer
import org.sheprd.nearby.NearbySas
import org.sheprd.relay.RelayProxy
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.NearbyClient
import org.sheprd.remote.net.NearbyDiscovery
import org.sheprd.remote.net.RelayManager
import org.sheprd.remote.net.RemoteClient
import org.sheprd.tunnel.Tunnel

/**
 * Orchestrates computer pairing from a scanned/pasted QR link or a computer discovered nearby
 * over LAN mDNS or Bluetooth LE, including off-LAN pairing dial fallback through Sheprd relays.
 */
class PairingCoordinator(
    private val scope: CoroutineScope,
    private val nearby: NearbyDiscovery,
    private val relayManager: RelayManager,
    private val onPaired: (Computer) -> Unit,
) {
    private val _state = MutableStateFlow<PairingState>(PairingState.Idle)
    val state: StateFlow<PairingState> = _state.asStateFlow()

    private var activeJob: Job? = null

    fun reset() {
        activeJob?.cancel()
        activeJob = null
        _state.value = PairingState.Idle
    }

    fun pairWithLink(rawLink: String) {
        launchAttempt {
            val link = PairingLink.parse(rawLink)
            _state.value = PairingState.Claiming(link.origin)
            val client = RemoteClient(link.origin, link.fingerprint)
            claimAndAwaitApproval(
                client = client,
                token = link.token,
                fingerprint = link.fingerprint,
                computerHint = "Computer",
                expectedCode = null,
                relayRecord = null,
                throughRelay = false,
            )
        }
    }

    fun pairWithNearby(computer: NearbyComputer) {
        launchAttempt {
            _state.value = PairingState.Claiming(computer.name)
            val sas = NearbySas.create()
            val (result, candidateOrigins) = when (val route = computer.route) {
                is NearbyComputer.Route.Network -> {
                    val client = NearbyClient(route.host, route.port)
                    val res = client.exchange(sas)
                    res to mergeOrigins(listOf(client.origin), res.offer.origins)
                }
                is NearbyComputer.Route.Bluetooth -> {
                    val res = nearby.exchangeBluetooth(route.address, sas)
                    res to mergeOrigins(emptyList(), res.offer.origins)
                }
            }

            _state.value = PairingState.WaitingApproval(result.computer, result.code)

            val relayRecord = result.offer.relay
                ?.takeIf { it.route.isNotBlank() && it.identity.isNotBlank() && it.relays.isNotEmpty() }
                ?.let { RelayRecord(route = it.route, identity = it.identity, relays = it.relays) }

            val reachableClient = pickReachableOrigin(candidateOrigins, result.fingerprint)
            if (reachableClient != null) {
                claimAndAwaitApproval(
                    client = reachableClient,
                    token = result.offer.token,
                    fingerprint = result.fingerprint,
                    computerHint = result.computer,
                    expectedCode = result.code,
                    relayRecord = relayRecord,
                    throughRelay = false,
                )
                return@launchAttempt
            }

            val secret = Base64Url.decode(result.offer.token)
            if (relayRecord != null && secret != null) {
                claimThroughRelay(relayRecord, secret, result)
                return@launchAttempt
            }

            error("Could not reach ${result.computer} on the local network or via relay.")
        }
    }

    /** Races direct [origins] in parallel and returns the first client whose `/api/ping` matches [fingerprint]. */
    private suspend fun pickReachableOrigin(origins: List<String>, fingerprint: Fingerprint): RemoteClient? {
        if (origins.isEmpty()) return null
        return coroutineScope {
            val results = Channel<RemoteClient?>(origins.size)
            val jobs = origins.map { origin ->
                launch {
                    val client = RemoteClient(origin, fingerprint)
                    val matched = runCatching { client.pingFingerprint() == fingerprint }.getOrDefault(false)
                    results.send(if (matched) client else null)
                }
            }
            var winner: RemoteClient? = null
            for (i in origins.indices) {
                val candidate = results.receive()
                if (candidate != null) {
                    winner = candidate
                    break
                }
            }
            jobs.forEach { it.cancel() }
            winner
        }
    }

    private suspend fun claimThroughRelay(
        relayRecord: RelayRecord,
        secret: ByteArray,
        result: NearbySas.Result,
    ) {
        val routeBytes = Base64Url.decode(relayRecord.route)
            ?: error("Invalid relay route from computer.")
        val identityBytes = Base64Url.decode(relayRecord.identity)
            ?: error("Invalid relay identity from computer.")
        val identity = Tunnel.Identity.fromBytes(identityBytes)
        val relayKeys = relayManager.createEphemeralKeys()

        var lastError: Exception? = null
        for (endpoint in relayRecord.relays) {
            val proxy = try {
                RelayProxy(
                    relayEndpoint = endpoint,
                    routeBytes = routeBytes,
                    listenerIdentity = identity,
                    dialKey = relayKeys.dial,
                    tunnelLocalKey = relayKeys.tunnel,
                    pairingSecret = secret,
                )
            } catch (e: Exception) {
                lastError = e
                continue
            }
            try {
                val client = RemoteClient(proxy.origin, result.fingerprint)
                claimAndAwaitApproval(
                    client = client,
                    token = result.offer.token,
                    fingerprint = result.fingerprint,
                    computerHint = result.computer,
                    expectedCode = result.code,
                    relayRecord = relayRecord,
                    throughRelay = true,
                    pregeneratedRelayKeys = relayKeys,
                )
                return
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                lastError = e
            } finally {
                proxy.close()
            }
        }
        throw lastError ?: IllegalStateException("Could not reach ${result.computer} through relay.")
    }

    private suspend fun claimAndAwaitApproval(
        client: RemoteClient,
        token: String,
        fingerprint: Fingerprint,
        computerHint: String,
        expectedCode: String?,
        relayRecord: RelayRecord?,
        throughRelay: Boolean,
        pregeneratedRelayKeys: RelayManager.LocalRelayKeys? = null,
    ) {
        val key = DeviceKey.create()
        val relayKeys = pregeneratedRelayKeys ?: relayManager.createEphemeralKeys()
        val claim = client.claim(
            ApiModels.ClaimRequest(
                token = token,
                name = localDeviceName(),
                publicKey = key.publicKeyBase64Url,
                relay = relayKeys.wirePublic(),
            ),
        )
        if (expectedCode != null && claim.code != expectedCode) {
            error("The computer answered with another code. Pairing stopped.")
        }
        _state.value = PairingState.WaitingApproval(computerHint, claim.code)

        repeat(120) {
            delay(1500)
            val status = try {
                client.claimStatus(claim.claim)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (throughRelay) return@repeat
                throw e
            }
            when (status.state) {
                "approved" -> {
                    val deviceId = status.device ?: error("Missing device id")
                    if (status.fingerprint != null && status.fingerprint != fingerprint) {
                        error("The computer's certificate changed during pairing.")
                    }
                    runCatching { relayManager.saveKeys(deviceId, relayKeys) }
                    val origins = if (throughRelay) {
                        status.origins.orEmpty().filter { it.startsWith("https://") }.distinct()
                    } else {
                        mergeOrigins(listOf(client.origin), status.origins.orEmpty())
                    }
                    val pc = Computer(
                        device = deviceId,
                        name = status.computer ?: computerHint,
                        origins = origins,
                        fingerprint = status.fingerprint ?: fingerprint,
                        keyKind = key.kind,
                        keyRef = key.keyRef,
                        relay = relayRecord,
                    )
                    onPaired(pc)
                    _state.value = PairingState.Paired(pc)
                    return
                }

                "denied" -> {
                    _state.value = PairingState.Failed("Pairing was denied on the computer.")
                    return
                }

                "expired" -> {
                    _state.value = PairingState.Failed("Pairing request expired. Try again.")
                    return
                }
            }
        }
        _state.value = PairingState.Failed("Timed out waiting for approval on the computer.")
    }

    private fun launchAttempt(block: suspend () -> Unit) {
        activeJob?.cancel()
        activeJob = scope.launch {
            try {
                block()
            } catch (_: CancellationException) {
                // Cancelled by reset() or a newer attempt.
            } catch (e: Exception) {
                Log.w(TAG, "Pairing failed: ${e.message}", e)
                _state.value = PairingState.Failed(e.message ?: "Pairing failed")
            }
        }
    }

    private fun mergeOrigins(primary: List<String>, served: List<String>): List<String> =
        (primary + served).filter { Computer.isDirectOrigin(it) }.distinct()

    private fun localDeviceName(): String {
        val mfg = Build.MANUFACTURER.orEmpty().trim()
        val model = Build.MODEL.orEmpty().trim()
        return when {
            model.isEmpty() -> "Android Phone"
            mfg.isEmpty() || model.startsWith(mfg, ignoreCase = true) -> model
            else -> "${mfg.replaceFirstChar { it.uppercaseChar() }} $model"
        }
    }

    companion object {
        private const val TAG = "SheprdPair"
    }
}
