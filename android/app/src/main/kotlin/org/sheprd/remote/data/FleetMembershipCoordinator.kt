package org.sheprd.remote.data

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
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
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import org.sheprd.fleetlog.FleetApiHost
import org.sheprd.fleetlog.FleetApiStatus
import org.sheprd.fleetlog.FleetCodec
import org.sheprd.fleetlog.FleetJoinRequest
import org.sheprd.fleetlog.FleetMember
import org.sheprd.fleetlog.FleetStatus
import org.sheprd.fleetlog.FleetSyncRequest
import org.sheprd.fleetlog.FleetView
import org.sheprd.model.Base64Url
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.SheprdJson
import org.sheprd.relay.RelayProof
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.RelayManager
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.tunnel.Tunnel
import java.io.File
import java.security.KeyStore
import java.util.concurrent.ConcurrentHashMap
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Manages this Android device's membership in a Sheprd Fleet:
 * - Detects paired computers that belong to a fleet (`GET /api/v2/fleet`)
 * - Joins through a paired computer (`POST /api/v2/fleet/join`) and polls until admitted
 * - Signs canonical `Body.Link` operations (`POST /api/v2/fleet/sync`) to add other Sheprd hosts
 * - Verifies CA-signed `FleetRoute` records and installs fleet relay keys so linked computers
 *   work directly on LAN and off-LAN through relays.
 */
class FleetMembershipCoordinator(
    private val context: Context,
    private val scope: CoroutineScope,
    private val relayManager: RelayManager,
    private val computersProvider: () -> List<Computer>,
    private val sessionProvider: suspend (String) -> Pair<RemoteClient, String>,
    private val onComputerLinked: (Computer) -> Unit,
    private val onUpdateComputer: (String, (Computer) -> Computer) -> Unit,
) {
    @Serializable
    private data class PendingLink(
        val hostId: String,
        val name: String,
        val keyKind: Computer.KeyKind,
        val keyRef: String,
        val publicKey65B64: String,
    )

    @Serializable
    private data class FleetRecord(
        val keyKind: Computer.KeyKind,
        val keyRef: String,
        val memberId: String,
        val fleetId: String,
        val throughDevice: String,
        val admitted: Boolean = false,
        val relayDialPrivB64: String,
        val relayTunnelPrivB64: String,
        val pendingLinks: List<PendingLink> = emptyList(),
        val signedSeq: Long = 0L,
        val routeRevs: Map<String, Long> = emptyMap(),
    )

    private val recordFile = File(context.filesDir, "fleet_membership.enc")
    private val mutex = Mutex()

    @Volatile private var record: FleetRecord? = runCatching { loadRecord() }.getOrNull()
    @Volatile private var latestApiStatus: FleetApiStatus? = null
    @Volatile private var busy: Boolean = false
    @Volatile private var problem: String? = null
    @Volatile private var step: String? = null
    @Volatile private var offerDismissed: Boolean = false

    private val fleetsByDevice = ConcurrentHashMap<String, String>()
    private val hostCountByDevice = ConcurrentHashMap<String, Int>()
    private val lastAskedMs = ConcurrentHashMap<String, Long>()
    private var joinFollowJob: Job? = null

    private val _status = MutableStateFlow(FleetStatus())
    val status: StateFlow<FleetStatus> = _status.asStateFlow()

    init {
        rebuildStatus()
    }

    /** Called when a computer's live socket opens; checks its fleet status at most once per minute. */
    fun onComputerOnline(computer: Computer, client: RemoteClient, bearer: String, force: Boolean = false) {
        val rec = record
        val eligible = computer.via == null || (rec != null && candidates(rec).any { it.device == computer.device })
        if (!eligible) return
        val now = System.currentTimeMillis()
        val last = lastAskedMs[computer.device]
        if (!force && last != null && now - last < CHECK_INTERVAL_MS) return
        lastAskedMs[computer.device] = now
        scope.launch {
            checkWithSession(computer, client, bearer)
        }
    }

    /** Re-checks fleet status across online candidate computers (or all direct computers if not joined). */
    fun refresh() {
        scope.launch {
            val rec = record
            val targets = if (rec != null) {
                candidates(rec)
            } else {
                computersProvider().filter { it.via == null }
            }
            for (pc in targets) {
                val session = runCatching { sessionProvider(pc.device) }.getOrNull() ?: continue
                val ok = checkWithSession(pc, session.first, session.second)
                if (ok && rec != null) break
            }
        }
    }

    /** Refreshes derived `offers` and `joinable` state when the computer list changes. */
    fun onComputersChanged() {
        rebuildStatus()
    }

    /** Dismisses the Home/Workspaces fleet offer banner for this app session. */
    fun dismissOffer() {
        offerDismissed = true
        rebuildStatus()
    }

    /** Joins the detected fleet through the first available paired computer. */
    fun join(deviceName: String = defaultDeviceName()) {
        scope.launch {
            val joinable = joinableComputer() ?: return@launch
            val fleetId = fleetsByDevice[joinable.device] ?: return@launch
            val fleetId32 = FleetCodec.fromHex32(fleetId) ?: return@launch
            if (record != null || busy) return@launch

            busy = true
            problem = null
            rebuildStatus()

            var createdKey: DeviceKey? = null
            try {
                val (bundleBytes, signature64, newRecord) = mutex.withLock {
                    if (record != null) return@launch
                    val fleetKey = DeviceKey.create()
                    createdKey = fleetKey
                    val relayKeys = relayManager.createEphemeralKeys()
                    val bundle = FleetCodec.encodePhoneBundle(
                        fleetPublicKeyCompressed33 = fleetKey.publicKeyCompressed33,
                        name = deviceName,
                        relayDialCompressed33 = relayKeys.dial.compressedPublicBytes,
                        relayTunnel32 = relayKeys.tunnel.publicBytes,
                    )
                    val memberId = FleetCodec.memberIdHex(fleetKey.publicKeyCompressed33)
                    val sig = fleetKey.signRaw(FleetCodec.joinMessage(fleetId32, bundle))
                    val rec = FleetRecord(
                        keyKind = fleetKey.kind,
                        keyRef = fleetKey.keyRef,
                        memberId = memberId,
                        fleetId = fleetId,
                        throughDevice = joinable.device,
                        admitted = false,
                        relayDialPrivB64 = Base64Url.encode(relayKeys.dial.privateBytes),
                        relayTunnelPrivB64 = Base64Url.encode(relayKeys.tunnel.privateBytes),
                    )
                    // Persist BEFORE posting so an interrupted response never strands the member key.
                    saveRecord(rec)
                    record = rec
                    Triple(bundle, sig, rec)
                }
                rebuildStatus()

                val (client, bearer) = sessionProvider(joinable.device)
                val joined = client.joinFleet(
                    FleetJoinRequest(
                        bundle = Base64Url.encode(bundleBytes),
                        signature = Base64Url.encode(signature64),
                    ),
                    bearer = bearer,
                )
                if (joined.state.equals("member", ignoreCase = true)) {
                    mutex.withLock {
                        val updated = (record ?: newRecord).copy(admitted = true)
                        saveRecord(updated)
                        record = updated
                    }
                    checkWithSession(joinable, client, bearer)
                } else {
                    followJoin(joinable)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(TAG, "Fleet join failed through ${joinable.name}: ${e.message}")
                problem = e.message ?: "Could not join fleet"
                if (requestMayHaveLanded(e)) {
                    followJoin(joinable)
                } else {
                    mutex.withLock {
                        createdKey?.let { DeviceKey.delete(it.kind, it.keyRef) }
                        deleteRecord()
                        record = null
                    }
                }
            } finally {
                busy = false
                rebuildStatus()
            }
        }
    }

    /** Cancels a pending (unadmitted) fleet join and removes its key. */
    fun cancelJoin() {
        scope.launch {
            joinFollowJob?.cancel()
            joinFollowJob = null
            mutex.withLock {
                val rec = record ?: return@withLock
                if (rec.admitted) return@withLock
                DeviceKey.delete(rec.keyKind, rec.keyRef)
                deleteRecord()
                record = null
                problem = null
            }
            rebuildStatus()
        }
    }

    /** Signs `Body.Link` operations for [hosts] (or all currently offered hosts if empty) and adds them. */
    fun linkHosts(hosts: List<FleetApiHost> = emptyList()) {
        scope.launch {
            val rec = record ?: return@launch
            if (!rec.admitted || busy) return@launch
            val targets = hosts.ifEmpty { _status.value.offers }
                .filter { it.runsSheprd && FleetCodec.fromHex32(it.id) != null }
            if (targets.isEmpty()) return@launch

            busy = true
            problem = null
            fun progress(text: String) {
                step = text
                rebuildStatus()
            }
            progress("Finding a fleet computer…")

            try {
                // Find an online fleet computer to sync through.
                var through: Computer? = null
                var session: Pair<RemoteClient, String>? = null
                for (pc in candidates(rec)) {
                    val s = runCatching { sessionProvider(pc.device) }.getOrNull()
                    if (s != null) {
                        through = pc
                        session = s
                        break
                    }
                }
                if (through == null || session == null) {
                    problem = "No fleet computer is online right now"
                    return@launch
                }
                val (client, bearer) = session
                progress("Reading the fleet from ${through.name}…")
                val currentStatus = client.getFleetStatus(rec.memberId, bearer)
                val next = currentStatus.next
                if (next == null || next.parents.isEmpty()) {
                    problem = "Fleet log is not ready to link yet"
                    return@launch
                }

                progress("Signing links for ${plural(targets.size)}…")
                // Create/reuse device keys and persist them BEFORE signing.
                val (signedOps, freshHostIds) = mutex.withLock {
                    var current = record ?: return@launch
                    val fleetId32 = FleetCodec.fromHex32(current.fleetId) ?: error("Invalid fleet id")
                    val signerId32 = FleetCodec.fromHex32(current.memberId) ?: error("Invalid member id")
                    val fleetKey = DeviceKey.load(current.keyKind, current.keyRef)

                    val existingByHost = current.pendingLinks.associateBy { it.hostId.lowercase() }
                    val planned = ArrayList<PendingLink>(targets.size)
                    val freshIds = HashSet<String>()

                    for (host in targets) {
                        val lower = host.id.lowercase()
                        val existing = existingByHost[lower]
                        if (existing != null) {
                            planned.add(existing)
                        } else {
                            val key = DeviceKey.create()
                            val key65 = key.publicKeyUncompressed65
                            freshIds.add(lower)
                            planned.add(
                                PendingLink(
                                    hostId = lower,
                                    name = host.name,
                                    keyKind = key.kind,
                                    keyRef = key.keyRef,
                                    publicKey65B64 = Base64Url.encode(key65),
                                ),
                            )
                        }
                    }

                    val mergedPending = mergePendingLinks(current.pendingLinks, planned)
                    current = current.copy(pendingLinks = mergedPending)
                    saveRecord(current)
                    record = current

                    var seq = maxOf(next.seq, current.signedSeq + 1L)
                    var parents = next.parents.mapNotNull { FleetCodec.fromHex32(it) }
                    if (parents.isEmpty()) error("Missing fleet log parents")

                    val nowMs = System.currentTimeMillis()
                    val ops = ArrayList<String>(planned.size)
                    for (link in planned) {
                        val hostId32 = FleetCodec.fromHex32(link.hostId) ?: continue
                        val key65 = Base64Url.decode(link.publicKey65B64) ?: continue
                        val op = FleetCodec.buildSignedLinkOp(
                            fleetId32 = fleetId32,
                            signerId32 = signerId32,
                            seq = seq,
                            issuedMs = nowMs,
                            parents = parents,
                            hostId32 = hostId32,
                            deviceKey65 = key65,
                            sign = { bytes -> fleetKey.signRaw(bytes) },
                        )
                        ops.add(op.base64Url)
                        seq += 1L
                        parents = listOf(op.idBytes)
                    }

                    current = current.copy(signedSeq = seq - 1L, throughDevice = through.device)
                    saveRecord(current)
                    record = current
                    ops to freshIds
                }

                if (signedOps.isEmpty()) {
                    problem = "Nothing to sign: the fleet's host ids or keys could not be read"
                    return@launch
                }
                progress("Sending to ${through.name}…")

                val applied = client.syncFleet(
                    FleetSyncRequest(
                        fleet = rec.fleetId,
                        heads = currentStatus.heads,
                        ops = signedOps,
                    ),
                    bearer = bearer,
                )

                progress("Waiting for ${through.name} to confirm…")
                var refreshed = client.getFleetStatus(rec.memberId, bearer)
                latestApiStatus = refreshed
                val refused = if (applied.refused > 0) freshHostIds else emptySet()
                settleLinks(refreshed, through, refusedHosts = refused)
                updateLinkedRoutes(refreshed)

                // If any linked host has not appeared yet in `links`, check once more shortly after.
                if (record?.pendingLinks?.isNotEmpty() == true && applied.refused == 0) {
                    delay(800L)
                    refreshed = runCatching { client.getFleetStatus(rec.memberId, bearer) }.getOrDefault(refreshed)
                    latestApiStatus = refreshed
                    settleLinks(refreshed, through)
                    updateLinkedRoutes(refreshed)
                }

                if (applied.refused > 0) {
                    Log.w(TAG, "Fleet link sync through ${through.name}: ${applied.refused} of ${signedOps.size} refused: ${applied.reasons}")
                }
                problem = linkOutcomeProblem(
                    refused = applied.refused,
                    requested = targets.map { it.id.lowercase() }.toSet(),
                    linked = refreshed.links.map { it.lowercase() }.toSet(),
                    computerName = through.name,
                    reasons = applied.reasons,
                )
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(TAG, "Fleet linkHosts failed: ${e.message}")
                val failedAt = step?.removeSuffix("…")?.replaceFirstChar { it.lowercase() }
                problem = "Could not add computers while ${failedAt ?: "adding"}: ${e.message ?: e.javaClass.simpleName}"
            } finally {
                busy = false
                step = null
                rebuildStatus()
            }
        }
    }

    private fun followJoin(computer: Computer) {
        joinFollowJob?.cancel()
        joinFollowJob = scope.launch {
            val deadline = System.currentTimeMillis() + JOIN_PATIENCE_MS
            while (isActive && System.currentTimeMillis() < deadline) {
                val rec = record ?: return@launch
                if (rec.admitted) return@launch
                delay(JOIN_POLL_MS)
                val session = runCatching { sessionProvider(computer.device) }.getOrNull() ?: continue
                checkWithSession(computer, session.first, session.second)
                if (record?.admitted == true) return@launch
            }
        }
    }

    private suspend fun checkWithSession(
        computer: Computer,
        client: RemoteClient,
        bearer: String,
    ): Boolean {
        return try {
            val recBefore = record
            val api = client.getFleetStatus(recBefore?.memberId, bearer)
            val view = api.view
            if (view != null && view.fleet.isNotBlank()) {
                fleetsByDevice[computer.device] = view.fleet
                hostCountByDevice[computer.device] = view.hosts.count { it.runsSheprd }
            } else {
                fleetsByDevice.remove(computer.device)
                hostCountByDevice.remove(computer.device)
            }

            val recNow = record
            if (recNow == null) {
                if (view != null) latestApiStatus = api
                rebuildStatus()
                return view != null
            }
            if (view == null || !view.fleet.equals(recNow.fleetId, ignoreCase = true)) {
                rebuildStatus()
                return false
            }

            latestApiStatus = api
            if (!recNow.admitted && api.join.equals("member", ignoreCase = true)) {
                mutex.withLock {
                    val cur = record
                    if (cur != null && cur.memberId == recNow.memberId && !cur.admitted) {
                        val updated = cur.copy(admitted = true, throughDevice = computer.device)
                        saveRecord(updated)
                        record = updated
                    }
                }
                joinFollowJob?.cancel()
                joinFollowJob = null
            } else if (!recNow.admitted && api.join.equals("pending", ignoreCase = true)) {
                if (joinFollowJob?.isActive != true) followJoin(computer)
            }

            settleLinks(api, computer)
            updateLinkedRoutes(api)
            rebuildStatus()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.d(TAG, "${computer.name} fleet check skipped: ${e.message}")
            false
        }
    }

    private suspend fun settleLinks(
        api: FleetApiStatus,
        through: Computer,
        refusedHosts: Set<String> = emptySet(),
    ) {
        mutex.withLock {
            val rec = record ?: return@withLock
            if (rec.pendingLinks.isEmpty()) return@withLock
            val linkedSet = api.links.map { it.lowercase() }.toSet()
            val linkKeyMap = api.linkKeys.entries.associate { (k, v) -> k.lowercase() to v }
            val bundleKeys = bundleRelayKeys(rec)

            val remaining = ArrayList<PendingLink>()
            val newRevs = rec.routeRevs.toMutableMap()

            for (pending in rec.pendingLinks) {
                val lowerHost = pending.hostId.lowercase()
                val publishedKey = linkKeyMap[lowerHost]
                if (lowerHost in linkedSet && publishedKey == pending.publicKey65B64) {
                    val key65 = Base64Url.decode(pending.publicKey65B64)
                    val fp = Fingerprint.parse(lowerHost)
                    if (key65 != null && fp != null) {
                        val deviceId = FleetCodec.linkDeviceId(key65)
                        if (bundleKeys != null) {
                            runCatching { relayManager.saveKeys(deviceId, bundleKeys) }
                        }
                        val verified = api.verifiedRoute(lowerHost)
                        if (verified != null) newRevs[lowerHost] = verified.rev
                        val origins = (
                            api.originsOf(lowerHost) +
                                verified?.direct.orEmpty().map { "https://$it" }.filter { Computer.isDirectOrigin(it) }
                            ).distinct()
                        val computer = Computer(
                            device = deviceId,
                            name = pending.name,
                            origins = origins,
                            fingerprint = fp,
                            keyKind = pending.keyKind,
                            keyRef = pending.keyRef,
                            via = through.fingerprint.hex,
                            relay = verified?.relay,
                        )
                        onComputerLinked(computer)
                    }
                } else if (lowerHost in refusedHosts) {
                    DeviceKey.delete(pending.keyKind, pending.keyRef)
                } else {
                    remaining.add(pending)
                }
            }

            if (remaining != rec.pendingLinks || newRevs != rec.routeRevs) {
                val updated = rec.copy(pendingLinks = remaining, routeRevs = newRevs)
                saveRecord(updated)
                record = updated
            }
        }
    }

    private suspend fun updateLinkedRoutes(api: FleetApiStatus) {
        val rec = record ?: return
        val bundleKeys = bundleRelayKeys(rec)
        val linkedSet = api.links.map { it.lowercase() }.toSet()
        var revsChanged = false
        val newRevs = rec.routeRevs.toMutableMap()

        for (pc in computersProvider()) {
            if (pc.via == null || !pc.device.startsWith("fleet-")) continue
            val hostId = pc.fingerprint.hex.lowercase()
            if (hostId !in linkedSet) continue

            if (bundleKeys != null) {
                // Ensure relay keys match the fleet bundle key pair.
                runCatching { relayManager.saveKeys(pc.device, bundleKeys) }
            }

            val verified = api.verifiedRoute(hostId)
            val prevRev = newRevs[hostId] ?: -1L
            val nextRelay = if (verified != null && (pc.relay == null || verified.rev > prevRev)) {
                newRevs[hostId] = verified.rev
                revsChanged = true
                verified.relay
            } else {
                pc.relay
            }
            val candidateOrigins = (
                pc.origins +
                    api.originsOf(hostId) +
                    verified?.direct.orEmpty().map { "https://$it" }.filter { Computer.isDirectOrigin(it) }
                ).distinct()

            if (nextRelay != pc.relay || candidateOrigins != pc.origins) {
                onUpdateComputer(pc.device) { current ->
                    current.copy(relay = nextRelay ?: current.relay, origins = candidateOrigins)
                }
            }
        }

        if (revsChanged) {
            mutex.withLock {
                val cur = record ?: return@withLock
                val updated = cur.copy(routeRevs = newRevs)
                saveRecord(updated)
                record = updated
            }
        }
    }

    private fun bundleRelayKeys(rec: FleetRecord): RelayManager.LocalRelayKeys? {
        val dialRaw = Base64Url.decode(rec.relayDialPrivB64) ?: return null
        val tunnelRaw = Base64Url.decode(rec.relayTunnelPrivB64) ?: return null
        val dial = RelayProof.P256KeyPair.fromRaw(dialRaw) ?: return null
        if (tunnelRaw.size != Tunnel.X25519_LENGTH) return null
        return RelayManager.LocalRelayKeys(dial = dial, tunnel = Tunnel.X25519KeyPair(tunnelRaw))
    }

    private fun joinableComputer(): Computer? {
        if (record != null) return null
        return computersProvider().firstOrNull { it.via == null && fleetsByDevice.containsKey(it.device) }
    }

    private fun candidates(rec: FleetRecord): List<Computer> =
        selectSyncCandidates(
            computers = computersProvider(),
            fleetId = rec.fleetId,
            throughDevice = rec.throughDevice,
            knownHostIds = latestApiStatus?.view?.hosts?.map { it.id.lowercase() }?.toSet().orEmpty(),
            fleetsByDevice = fleetsByDevice,
        )

    private fun rebuildStatus() {
        val rec = record
        val api = latestApiStatus
        val computers = computersProvider()
        val heldFingerprints = computers.map { it.fingerprint.hex.lowercase() }.toSet()
        val linkedHostIds = api?.links?.map { it.lowercase() }?.toSet().orEmpty()

        val uiView = api?.view?.let { v ->
            FleetView(
                fleetId = v.fleet,
                members = v.members.map { m ->
                    FleetMember(
                        id = m.id,
                        name = m.name,
                        kind = m.kind,
                        active = true,
                        admittedBy = m.admittedBy,
                    )
                },
                hosts = v.hosts,
                seq = api.next?.seq ?: 0L,
            )
        }

        val apiView = api?.view
        val offers = if (rec?.admitted == true && apiView != null) {
            apiView.hosts.filter { host ->
                val lower = host.id.lowercase()
                host.runsSheprd && !host.held && lower !in linkedHostIds && lower !in heldFingerprints
            }
        } else {
            emptyList()
        }

        val joinable = joinableComputer()
        val through = rec?.let { r ->
            computers.firstOrNull { it.device == r.throughDevice } ?: candidates(r).firstOrNull()
        }

        _status.value = FleetStatus(
            admitted = rec?.admitted == true,
            pending = rec != null && !rec.admitted,
            view = uiView,
            error = problem,
            myMemberId = rec?.memberId,
            throughDevice = rec?.throughDevice,
            throughName = through?.name,
            joinableDevice = joinable?.device,
            joinableName = joinable?.name,
            joinableFleetId = joinable?.let { fleetsByDevice[it.device] },
            joinableHostCount = joinable?.let { hostCountByDevice[it.device] } ?: 0,
            linkedHostIds = linkedHostIds,
            offers = offers,
            busy = busy,
            step = step,
            offerDismissed = offerDismissed,
        )
    }

    private fun mergePendingLinks(existing: List<PendingLink>, added: List<PendingLink>): List<PendingLink> {
        val byHost = LinkedHashMap<String, PendingLink>()
        for (item in existing) byHost[item.hostId.lowercase()] = item
        for (item in added) byHost.putIfAbsent(item.hostId.lowercase(), item)
        return byHost.values.toList()
    }

    private fun requestMayHaveLanded(error: Exception): Boolean = when (error) {
        is RemoteStatusException -> error.statusCode >= 500 || error.statusCode == 408 || error.statusCode == 409
        else -> true
    }

    private fun defaultDeviceName(): String {
        val model = Build.MODEL?.trim().orEmpty()
        return if (model.isNotEmpty()) model else "Android"
    }

    // Encrypted persistence using Android Keystore AES-256-GCM (same pattern as RelayManager)

    private fun loadRecord(): FleetRecord? {
        if (!recordFile.exists()) return null
        val plaintext = unwrap(recordFile.readBytes())
        return SheprdJson.decodeFromString(FleetRecord.serializer(), plaintext.decodeToString())
    }

    private fun saveRecord(rec: FleetRecord) {
        val plaintext = SheprdJson.encodeToString(FleetRecord.serializer(), rec).encodeToByteArray()
        val wrapped = wrap(plaintext)
        val tmp = File(recordFile.parentFile, "${recordFile.name}.tmp")
        tmp.writeBytes(wrapped)
        if (!tmp.renameTo(recordFile)) {
            recordFile.writeBytes(wrapped)
            tmp.delete()
        }
    }

    private fun deleteRecord() {
        runCatching { if (recordFile.exists()) recordFile.delete() }
    }

    private fun wrappingKey(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        return (ks.getKey(WRAP_KEY_ALIAS, null) as? SecretKey) ?: run {
            val kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER)
            kg.init(
                KeyGenParameterSpec.Builder(
                    WRAP_KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            kg.generateKey()
        }
    }

    private fun wrap(plaintext: ByteArray): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, wrappingKey())
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(plaintext)
        return byteArrayOf(FORMAT_AES_GCM, iv.size.toByte()) + iv + ciphertext
    }

    private fun unwrap(blob: ByteArray): ByteArray {
        require(blob.size >= 3 && blob[0] == FORMAT_AES_GCM) { "Invalid fleet store format" }
        val ivLen = blob[1].toInt() and 0xFF
        require(blob.size > 2 + ivLen) { "Truncated fleet store blob" }
        val iv = blob.copyOfRange(2, 2 + ivLen)
        val ct = blob.copyOfRange(2 + ivLen, blob.size)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, wrappingKey(), GCMParameterSpec(128, iv))
        return cipher.doFinal(ct)
    }

    companion object {
        private const val TAG = "SheprdFleet"
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private const val WRAP_KEY_ALIAS = "sheprd_fleet_wrap_v1"
        private const val FORMAT_AES_GCM: Byte = 1
        private const val CHECK_INTERVAL_MS = 60_000L
        private const val JOIN_POLL_MS = 3_000L
        private const val JOIN_PATIENCE_MS = 10 * 60_000L

        /**
         * What the fleet card says after a link sync, or null when every [requested] host is linked.
         * A refusal or a link the fleet has not taken yet must never leave the card silent.
         */
        internal fun linkOutcomeProblem(
            refused: Int,
            requested: Set<String>,
            linked: Set<String>,
            computerName: String,
            reasons: List<String> = emptyList(),
        ): String? {
            val missing = requested.count { it !in linked }
            val why = reasons.joinToString("; ") { it.replaceFirstChar(Char::uppercase) }
            return when {
                missing == 0 -> null
                refused > 0 && why.isNotEmpty() -> "$computerName refused to add ${plural(missing)}: $why."
                refused > 0 -> "$computerName refused to add ${plural(missing)}. Try again, or check Sheprd → Settings → Fleet on $computerName."
                else -> "$computerName took the request but has not linked ${plural(missing)} yet. Tap Add again in a moment."
            }
        }

        private fun plural(count: Int): String = if (count == 1) "1 computer" else "$count computers"

        /**
         * Selects computers eligible to sync this phone's fleet state, ordered with [throughDevice]
         * first. Includes `fleet-*` computers even on cold start before [knownHostIds] is populated
         * so an offline introducer computer never blocks syncing with the rest of the fleet.
         */
        internal fun selectSyncCandidates(
            computers: List<Computer>,
            fleetId: String,
            throughDevice: String,
            knownHostIds: Set<String>,
            fleetsByDevice: Map<String, String>,
        ): List<Computer> {
            val inFleet = computers.filter { pc ->
                pc.fingerprint.hex.lowercase() in knownHostIds ||
                    pc.device.startsWith("fleet-") ||
                    (pc.via == null && (fleetsByDevice[pc.device].equals(fleetId, ignoreCase = true) || pc.device == throughDevice))
            }
            return inFleet.filter { it.device == throughDevice } + inFleet.filter { it.device != throughDevice }
        }
    }
}
