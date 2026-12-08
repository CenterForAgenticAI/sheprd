package org.sheprd.remote.data

import android.content.Context
import android.os.Build
import kotlinx.coroutines.delay
import org.sheprd.model.ApiModels
import org.sheprd.model.Base64Url
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.PairingLink
import org.sheprd.model.RelayRecord
import org.sheprd.nearby.NearbyComputer
import org.sheprd.nearby.NearbySas
import org.sheprd.relay.RelayProof
import org.sheprd.relay.RelayProxy
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.NearbyDiscovery
import org.sheprd.remote.net.NearbyPairingClient
import org.sheprd.remote.net.RelayManager
import org.sheprd.remote.net.RemoteClient
import org.sheprd.tunnel.Tunnel

/**
 * Orchestrates QR/link pairing and Nearby SAS pairing (over Bluetooth LE or LAN HTTPS),
 * including claim code verification and dual-approval polling.
 */
internal class PairingFlow(
    private val context: Context,
    private val relayManager: RelayManager,
    private val nearby: NearbyDiscovery,
    private val onState: (PairingState) -> Unit,
    private val onPaired: (Computer) -> Unit,
) {
    private fun deviceName(): String =
        "${Build.MANUFACTURER.replaceFirstChar { it.uppercaseChar() }} ${Build.MODEL}"

    suspend fun pairWithLink(rawLink: String) {
        val link = PairingLink.parse(rawLink)
        onState(PairingState.Claiming(link.origin))
        val client = RemoteClient(link.origin, link.fingerprint)
        claimAndPoll(
            client = client,
            token = link.token,
            fingerprint = link.fingerprint,
            computerLabel = "Computer",
            expectedCode = null,
            pairedOrigins = listOf(link.origin),
            relayRecord = null,
            throughRelay = false,
            fallbackPollClient = null,
        )
    }

    suspend fun pairNearby(pc: NearbyComputer) {
        // Stop background discovery/info probes so the BLE pairing connection has exclusive access.
        val closedGatts = nearby.stopAll()
        onState(PairingState.Claiming(pc.name))
        if (closedGatts && pc.route is NearbyComputer.Route.Bluetooth) {
            // Let Android's BtGatt stack finish closing any aborted info-probe before connecting.
            delay(300)
        }

        val sas = NearbySas.create()
        val result: NearbySas.Result
        val candidateOrigins: List<String>
        when (val route = pc.route) {
            is NearbyComputer.Route.Bluetooth -> {
                result = NearbyPairingClient.exchangeOverBluetooth(context, route.address, sas)
                candidateOrigins = result.offer.origins.filter { it.startsWith("https://") }.distinct()
            }
            is NearbyComputer.Route.Network -> {
                val directOrigin = NearbyPairingClient.formatOrigin(route.host, route.port)
                result = NearbyPairingClient.exchangeOverNetwork(route.host, route.port, sas)
                candidateOrigins = (listOf(directOrigin) + result.offer.origins)
                    .filter { it.startsWith("https://") }
                    .distinct()
            }
        }

        if (!pc.matches(result.fingerprint)) {
            error("The computer's identity changed during pairing.")
        }

        onState(PairingState.WaitingApproval(result.computer, result.code))

        val relayRecord = result.offer.relay
            ?.takeIf { it.route.isNotBlank() && it.identity.isNotBlank() && it.relays.isNotEmpty() }
            ?.let { RelayRecord(it.route, it.identity, it.relays) }

        // Prefer a direct LAN or Tailscale origin first.
        for (origin in candidateOrigins) {
            val client = RemoteClient(origin, result.fingerprint)
            val pinged = runCatching { client.pingFingerprint() }.getOrNull() ?: continue
            if (Fingerprint.parse(pinged) != result.fingerprint) continue
            claimAndPoll(
                client = client,
                token = result.offer.token,
                fingerprint = result.fingerprint,
                computerLabel = result.computer,
                expectedCode = result.code,
                pairedOrigins = (listOf(origin) + candidateOrigins).distinct(),
                relayRecord = relayRecord,
                throughRelay = false,
                fallbackPollClient = null,
            )
            return
        }

        // Fall back to the computer's relay when the phone is on a different network.
        val tokenBytes = Base64Url.decode(result.offer.token)
        if (relayRecord != null && tokenBytes != null) {
            claimThroughRelay(
                relayRecord = relayRecord,
                tokenSecret = tokenBytes,
                result = result,
                candidateOrigins = candidateOrigins,
            )
            return
        }

        error("Could not reach ${result.computer} on this network.")
    }

    private suspend fun claimThroughRelay(
        relayRecord: RelayRecord,
        tokenSecret: ByteArray,
        result: NearbySas.Result,
        candidateOrigins: List<String>,
    ) {
        val routeBytes = Base64Url.decode(relayRecord.route) ?: error("Invalid relay route.")
        val identityBytes = Base64Url.decode(relayRecord.identity) ?: error("Invalid relay identity.")
        val identity = Tunnel.Identity.fromBytes(identityBytes)
        val endpoint = relayRecord.relays.firstOrNull() ?: error("No relay endpoint offered.")
        val relayKeys = relayManager.createEphemeralKeys()
        val pairingDialKey = RelayProof.pairingDialKey(tokenSecret)

        val pairingProxy = RelayProxy(
            relayEndpoint = endpoint,
            routeBytes = routeBytes,
            listenerIdentity = identity,
            dialKey = pairingDialKey,
            tunnelLocalKey = relayKeys.tunnel,
            pairingSecret = tokenSecret,
        )
        var pollProxy: RelayProxy? = null
        try {
            val claimClient = RemoteClient(pairingProxy.origin, result.fingerprint)
            claimAndPoll(
                client = claimClient,
                token = result.offer.token,
                fingerprint = result.fingerprint,
                computerLabel = result.computer,
                expectedCode = result.code,
                pairedOrigins = candidateOrigins,
                relayRecord = relayRecord,
                throughRelay = true,
                existingRelayKeys = relayKeys,
                fallbackPollClient = {
                    val active = pollProxy ?: RelayProxy(
                        relayEndpoint = endpoint,
                        routeBytes = routeBytes,
                        listenerIdentity = identity,
                        dialKey = relayKeys.dial,
                        tunnelLocalKey = relayKeys.tunnel,
                    ).also { pollProxy = it }
                    RemoteClient(active.origin, result.fingerprint)
                },
            )
        } finally {
            runCatching { pairingProxy.close() }
            runCatching { pollProxy?.close() }
        }
    }

    private suspend fun claimAndPoll(
        client: RemoteClient,
        token: String,
        fingerprint: Fingerprint,
        computerLabel: String,
        expectedCode: String?,
        pairedOrigins: List<String>,
        relayRecord: RelayRecord?,
        throughRelay: Boolean,
        existingRelayKeys: RelayManager.LocalRelayKeys? = null,
        fallbackPollClient: (() -> RemoteClient)?,
    ) {
        val key = DeviceKey.create()
        val relayKeys = existingRelayKeys ?: relayManager.createEphemeralKeys()
        val claim = client.claim(
            ApiModels.ClaimRequest(
                token = token,
                name = deviceName(),
                publicKey = key.publicKeyBase64Url,
                relay = relayKeys.wirePublic(),
            ),
        )
        if (expectedCode != null && claim.code != expectedCode) {
            error("The computer answered with another code. Pairing stopped.")
        }
        onState(PairingState.WaitingApproval(computerLabel, claim.code))

        var pollClient = client
        repeat(120) {
            delay(1500)
            val status = try {
                pollClient.claimStatus(claim.claim)
            } catch (e: Exception) {
                if (throughRelay && fallbackPollClient != null) {
                    pollClient = fallbackPollClient()
                    return@repeat
                }
                throw e
            }
            when (status.state) {
                "approved" -> {
                    val deviceId = status.device ?: error("Missing device id")
                    if (status.fingerprint != null && status.fingerprint != fingerprint) {
                        error("The computer's certificate changed during pairing.")
                    }
                    runCatching { relayManager.saveKeys(deviceId, relayKeys) }
                    val origins = status.origins
                        ?.filter { it.startsWith("https://") }
                        ?.ifEmpty { pairedOrigins }
                        ?: pairedOrigins
                    val pc = Computer(
                        device = deviceId,
                        name = status.computer ?: computerLabel,
                        origins = origins,
                        fingerprint = fingerprint,
                        keyKind = key.kind,
                        keyRef = key.keyRef,
                        relay = relayRecord,
                    )
                    onPaired(pc)
                    onState(PairingState.Paired(pc))
                    return
                }

                "denied" -> {
                    onState(PairingState.Failed("Pairing was denied on the computer."))
                    return
                }

                "expired" -> {
                    onState(PairingState.Failed("Pairing request expired. Try again."))
                    return
                }
            }
        }
        onState(PairingState.Failed("Timed out waiting for approval on the computer."))
    }
}
