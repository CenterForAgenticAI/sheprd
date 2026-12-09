package org.sheprd.fleetlog

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.bouncycastle.asn1.x9.ECNamedCurveTable
import org.bouncycastle.crypto.params.ECDomainParameters
import org.bouncycastle.crypto.params.ECPublicKeyParameters
import org.bouncycastle.crypto.signers.ECDSASigner
import org.sheprd.model.Base64Url
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.RelayRecord
import java.io.ByteArrayOutputStream
import java.math.BigInteger
import java.security.MessageDigest

/**
 * Wire DTOs and canonical binary codec for Sheprd Fleet (`GET /api/v2/fleet`, `POST /api/v2/fleet/join`,
 * `POST /api/v2/fleet/sync`) and Vouched Hosts (`GET /api/v2/hosts`, `POST /api/v2/hosts/{host}/pair`),
 * matching `crates/sheprd-remote-control/src/control/fleet/` and `ios/SheprdRemoteCore/Sources/SheprdRemoteCore/Fleet/`.
 */
@Serializable
data class FleetApiStatus(
    val view: FleetApiView? = null,
    val heads: List<String> = emptyList(),
    val next: FleetNext? = null,
    val join: String? = null,
    val links: List<String> = emptyList(),
    @SerialName("link_keys") val linkKeys: Map<String, String> = emptyMap(),
    val reach: List<FleetReach> = emptyList(),
    val routes: List<FleetRoute> = emptyList(),
) {
    fun originsOf(hostId: String): List<String> =
        reach.firstOrNull { it.host.equals(hostId, ignoreCase = true) }
            ?.direct
            .orEmpty()
            .map { "https://$it" }
            .filter { Computer.isDirectOrigin(it) }

    fun verifiedRoute(hostId: String): VerifiedFleetRecord? =
        routes.firstOrNull { it.host.equals(hostId, ignoreCase = true) }
            ?.let { FleetCodec.verifyRoute(it) }
}

@Serializable
data class FleetApiView(
    val fleet: String,
    val me: String = "",
    val members: List<FleetApiMember> = emptyList(),
    val hosts: List<FleetApiHost> = emptyList(),
    val removed: Int = 0,
    val pending: Int = 0,
)

@Serializable
data class FleetApiMember(
    val id: String,
    val name: String,
    val kind: String = "computer",
    @SerialName("admitted_by") val admittedBy: String? = null,
)

@Serializable
data class FleetApiHost(
    val id: String,
    val name: String,
    val kind: String = "member",
    val user: String = "",
    @SerialName("added_by") val addedBy: String = "",
    val relays: List<String> = emptyList(),
    val held: Boolean = false,
) {
    /** True for computer members and Sheprd hosts (plain SSH `agent` hosts have no phone API). */
    val runsSheprd: Boolean get() = !kind.equals("agent", ignoreCase = true)
}

@Serializable
data class FleetNext(
    val fleet: String,
    val seq: Long,
    val parents: List<String> = emptyList(),
)

@Serializable
data class FleetReach(
    val host: String,
    val direct: List<String> = emptyList(),
)

@Serializable
data class FleetRoute(
    val host: String,
    val certificate: String,
    val key: String,
    val record: String,
    val signature: String,
)

data class VerifiedFleetRecord(
    val relay: RelayRecord,
    val rev: Long,
    val signedMs: Long,
    val direct: List<String>,
)

@Serializable
data class FleetJoinRequest(
    val bundle: String,
    val signature: String,
)

@Serializable
data class FleetJoined(
    val member: String,
    val state: String,
)

@Serializable
data class FleetSyncRequest(
    val fleet: String,
    val heads: List<String> = emptyList(),
    val ops: List<String> = emptyList(),
    val checkpoint: FleetCheckpoint? = null,
)

@Serializable
data class FleetCheckpoint(
    val op: String,
    val state: String,
    val admissions: List<String> = emptyList(),
    val links: List<String> = emptyList(),
    val rotations: List<String> = emptyList(),
    @SerialName("host_removals") val hostRemovals: List<String> = emptyList(),
    @SerialName("host_removal_keys") val hostRemovalKeys: List<String> = emptyList(),
)

@Serializable
data class FleetSyncApplied(
    val fleet: String,
    val heads: List<String> = emptyList(),
    val ops: List<String> = emptyList(),
    val refused: Int = 0,
    /** Why operations were refused, one line per rule that failed; empty from older computers. */
    val reasons: List<String> = emptyList(),
    val more: Boolean = false,
    val checkpoint: FleetCheckpoint? = null,
)

/** One vouched host from `GET /api/v2/hosts` (`crates/sheprd-remote-control/src/web/hosts.rs`). */
@Serializable(with = HostLink.Serializer::class)
data class HostLink(
    val host: String,
    val name: String,
    val state: HostState,
) {
    object Serializer : KSerializer<HostLink> {
        override val descriptor: SerialDescriptor = JsonObject.serializer().descriptor

        override fun serialize(encoder: Encoder, value: HostLink) {
            error("HostLink serialization is not needed")
        }

        override fun deserialize(decoder: Decoder): HostLink {
            val obj = (decoder as JsonDecoder).decodeJsonElement().jsonObject
            val host = obj["host"]?.jsonPrimitive?.contentOrNull.orEmpty()
            val name = obj["name"]?.jsonPrimitive?.contentOrNull.orEmpty()
            return HostLink(host = host, name = name, state = HostState.fromJson(obj))
        }
    }
}

sealed class HostState {
    data object Offered : HostState()
    data object Allowed : HostState()
    data object Asking : HostState()
    data object Pending : HostState()
    data class Paired(
        val device: String,
        val computer: String,
        val fingerprint: Fingerprint,
        val origins: List<String>,
    ) : HostState()
    data class Failed(val reason: String) : HostState()

    val summary: String
        get() = when (this) {
            Offered -> "Not allowed yet — tap Pair to request on computer"
            Allowed -> "Allowed — pairing…"
            Asking -> "Waiting for Allow on computer"
            Pending -> "Pairing…"
            is Paired -> "Paired"
            is Failed -> reason.ifBlank { "Pairing failed" }
        }

    companion object {
        fun fromJson(obj: JsonObject): HostState = when (obj["state"]?.jsonPrimitive?.contentOrNull) {
            "offered" -> Offered
            "allowed" -> Allowed
            "asking" -> Asking
            "pending" -> Pending
            "paired" -> {
                val device = obj["device"]?.jsonPrimitive?.contentOrNull.orEmpty()
                val computer = obj["computer"]?.jsonPrimitive?.contentOrNull.orEmpty()
                val fpRaw = obj["fingerprint"]?.jsonPrimitive?.contentOrNull.orEmpty()
                val fp = Fingerprint.parse(fpRaw) ?: error("Invalid host fingerprint: $fpRaw")
                val origins = obj["origins"]?.jsonArray
                    ?.mapNotNull { it.jsonPrimitive.contentOrNull }
                    .orEmpty()
                Paired(device = device, computer = computer, fingerprint = fp, origins = origins)
            }
            "failed" -> Failed(obj["reason"]?.jsonPrimitive?.contentOrNull.orEmpty())
            else -> Failed("Unknown host state")
        }
    }
}

@Serializable
data class HostsResponse(
    val hosts: List<HostLink> = emptyList(),
)

@Serializable
data class HostPairRequest(
    @SerialName("public_key") val publicKey: String,
)

data class SignedFleetOp(
    val idHex: String,
    val idBytes: ByteArray,
    val encoded: ByteArray,
    val base64Url: String,
)

/**
 * Canonical binary encoder/decoder matching `crates/sheprd-remote-control/src/control/fleet/{wire,body,op}.rs`
 * and `ios/SheprdRemoteCore/Sources/SheprdRemoteCore/Fleet/{FleetWire,FleetBody,FleetOp}.swift`.
 */
object FleetCodec {
    private val DOMAIN = "sheprd-fleet-v1".toByteArray(Charsets.UTF_8)
    private const val VERSION: Byte = 1
    private const val KIND_PHONE: Byte = 2
    private const val TAG_REMOVE: Byte = 3
    private const val TAG_HOST_REMOVE: Byte = 8
    private const val TAG_LINK: Byte = 9
    private const val MAX_NAME_BYTES = 64
    private const val MAX_OP_BYTES = 16 * 1024
    private const val MAX_PARENTS = 16
    private const val MAX_RELAYS = 16
    private const val MAX_DIRECT = 8
    private const val MAX_HOST_KEYS = 4
    private const val MAX_FIELD = 2048
    private const val MAX_ADDRESS = 128
    private const val MAX_HOST_KEY = 1024

    private val P256_DOMAIN: ECDomainParameters by lazy {
        val spec = ECNamedCurveTable.getByName("secp256r1")
        ECDomainParameters(spec.curve, spec.g, spec.n, spec.h)
    }

    fun sha256(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

    fun toHex(bytes: ByteArray): String = buildString(bytes.size * 2) {
        for (b in bytes) {
            val v = b.toInt() and 0xFF
            append(HEX[v ushr 4])
            append(HEX[v and 0x0F])
        }
    }

    fun fromHex(hex: String): ByteArray? {
        if (hex.length % 2 != 0) return null
        val out = ByteArray(hex.length / 2)
        for (i in out.indices) {
            val hi = hexDigit(hex[i * 2])
            val lo = hexDigit(hex[i * 2 + 1])
            if (hi < 0 || lo < 0) return null
            out[i] = ((hi shl 4) or lo).toByte()
        }
        return out
    }

    fun fromHex32(hex: String): ByteArray? = fromHex(hex)?.takeIf { it.size == 32 }

    /** Member ID = lowercase hex SHA-256 of the member's 33-byte SEC1 compressed fleet P-256 public key. */
    fun memberIdHex(compressedKey33: ByteArray): String {
        require(compressedKey33.size == 33) { "Expected 33-byte compressed P-256 public key" }
        return toHex(sha256(compressedKey33))
    }

    /** Device ID a host assigns to a linked phone's 65-byte uncompressed P-256 device key (`fleet::links::device_id`). */
    fun linkDeviceId(uncompressedKey65: ByteArray): String {
        require(uncompressedKey65.size == 65 && uncompressedKey65[0] == 0x04.toByte()) {
            "Expected 65-byte uncompressed P-256 public key"
        }
        return "fleet-" + toHex(sha256(uncompressedKey65).copyOf(16))
    }

    fun sanitizeMemberName(raw: String): String {
        val clean = raw.filter { !it.isISOControl() }.trim()
        if (clean.isEmpty()) return "Android"
        val bytes = clean.toByteArray(Charsets.UTF_8)
        if (bytes.size <= MAX_NAME_BYTES) return clean
        var end = clean.length
        while (end > 0 && clean.substring(0, end).toByteArray(Charsets.UTF_8).size > MAX_NAME_BYTES) {
            end--
        }
        return clean.substring(0, end).trim().ifEmpty { "Android" }
    }

    /** Canonical binary encoding of a phone member's bundle (`Fleet.phoneBundle`). */
    fun encodePhoneBundle(
        fleetPublicKeyCompressed33: ByteArray,
        name: String,
        relayDialCompressed33: ByteArray,
        relayTunnel32: ByteArray,
    ): ByteArray {
        require(fleetPublicKeyCompressed33.size == 33) { "Fleet key must be 33-byte compressed P-256" }
        require(relayDialCompressed33.size == 33) { "Dial key must be 33-byte compressed P-256" }
        require(relayTunnel32.size == 32) { "Tunnel key must be 32-byte X25519" }
        val w = Writer()
        w.raw(fleetPublicKeyCompressed33)
        w.u8(KIND_PHONE)
        w.text(sanitizeMemberName(name))
        w.raw(relayDialCompressed33)
        w.raw(relayTunnel32)
        w.u8(0) // ssh = None
        w.u8(0) // host = None
        return w.toByteArray()
    }

    /** Canonical message signed by the joining phone (`"sheprd-fleet-v1/join" || fleet32 || bundleBytes`). */
    fun joinMessage(fleetId32: ByteArray, bundleBytes: ByteArray): ByteArray {
        require(fleetId32.size == 32) { "Fleet id must be 32 bytes" }
        val w = Writer()
        w.raw(DOMAIN)
        w.raw("/join".toByteArray(Charsets.UTF_8))
        w.raw(fleetId32)
        w.raw(bundleBytes)
        return w.toByteArray()
    }

    /** Builds and signs a `Body.Link(host, deviceKey65)` operation. */
    fun buildSignedLinkOp(
        fleetId32: ByteArray,
        signerId32: ByteArray,
        seq: Long,
        issuedMs: Long,
        parents: List<ByteArray>,
        hostId32: ByteArray,
        deviceKey65: ByteArray,
        sign: (ByteArray) -> ByteArray,
    ): SignedFleetOp {
        require(hostId32.size == 32) { "Host id must be 32 bytes" }
        require(deviceKey65.size == 65 && deviceKey65[0] == 0x04.toByte()) { "Device key must be 65-byte uncompressed P-256" }
        val body = Writer().apply {
            u8(TAG_LINK)
            raw(hostId32)
            bytes(deviceKey65)
        }.toByteArray()
        return buildSignedOp(fleetId32, signerId32, seq, issuedMs, parents, body, sign)
    }

    /** Builds and signs a `Body.Remove(member, [], [], reason)` operation (reason: 1=lost, 2=retired, 3=compromised, 4=left). */
    fun buildSignedRemoveMemberOp(
        fleetId32: ByteArray,
        signerId32: ByteArray,
        seq: Long,
        issuedMs: Long,
        parents: List<ByteArray>,
        memberId32: ByteArray,
        reasonCode: Byte,
        sign: (ByteArray) -> ByteArray,
    ): SignedFleetOp {
        require(memberId32.size == 32)
        val body = Writer().apply {
            u8(TAG_REMOVE)
            raw(memberId32)
            u16(0) // also_members
            u16(0) // also_hosts
            u8(reasonCode)
        }.toByteArray()
        return buildSignedOp(fleetId32, signerId32, seq, issuedMs, parents, body, sign)
    }

    /** Builds and signs a `Body.HostRemove(host)` operation. */
    fun buildSignedRemoveHostOp(
        fleetId32: ByteArray,
        signerId32: ByteArray,
        seq: Long,
        issuedMs: Long,
        parents: List<ByteArray>,
        hostId32: ByteArray,
        sign: (ByteArray) -> ByteArray,
    ): SignedFleetOp {
        require(hostId32.size == 32)
        val body = Writer().apply {
            u8(TAG_HOST_REMOVE)
            raw(hostId32)
        }.toByteArray()
        return buildSignedOp(fleetId32, signerId32, seq, issuedMs, parents, body, sign)
    }

    private fun buildSignedOp(
        fleetId32: ByteArray,
        signerId32: ByteArray,
        seq: Long,
        issuedMs: Long,
        parents: List<ByteArray>,
        bodyBytes: ByteArray,
        sign: (ByteArray) -> ByteArray,
    ): SignedFleetOp {
        require(fleetId32.size == 32 && signerId32.size == 32)
        require(parents.isNotEmpty() && parents.size <= MAX_PARENTS)
        val sortedParents = parents
            .map {
                require(it.size == 32) { "Parent id must be 32 bytes" }
                it
            }
            .sortedWith(::compareBytesUnsigned)
            .fold(ArrayList<ByteArray>(parents.size)) { acc, item ->
                if (acc.isEmpty() || !acc.last().contentEquals(item)) acc.add(item)
                acc
            }
        val w = Writer()
        w.raw(DOMAIN)
        w.u8(VERSION)
        w.raw(fleetId32)
        w.raw(signerId32)
        w.u64(seq)
        w.u64(issuedMs)
        w.u8(sortedParents.size.toByte())
        for (p in sortedParents) w.raw(p)
        w.raw(bodyBytes)
        val signedBytes = w.toByteArray()
        require(signedBytes.size + 64 <= MAX_OP_BYTES) { "Fleet op exceeds max size" }
        val sig = sign(signedBytes)
        require(sig.size == 64) { "Expected 64-byte P1363 ECDSA signature" }
        val encoded = signedBytes + sig
        val idBytes = sha256(signedBytes)
        return SignedFleetOp(
            idHex = toHex(idBytes),
            idBytes = idBytes,
            encoded = encoded,
            base64Url = Base64Url.encode(encoded),
        )
    }

    /**
     * Verifies a host's CA-signed [FleetRoute] against its pinned [FleetRoute.host] SHA-256 fingerprint,
     * matching `FleetRoute.verified()` in `FleetAPI.swift`.
     */
    fun verifyRoute(route: FleetRoute): VerifiedFleetRecord? {
        val hostId = fromHex32(route.host) ?: return null
        val cert = Base64Url.decode(route.certificate) ?: return null
        val key = Base64Url.decode(route.key) ?: return null
        val message = Base64Url.decode(route.record) ?: return null
        val sig = Base64Url.decode(route.signature) ?: return null

        if (key.size != 65 || key[0] != 0x04.toByte() || sig.size != 64) return null
        if (!sha256(cert).contentEquals(hostId)) return null
        if (!containsSubarray(cert, key)) return null
        if (!verifyP256Signature(key, message, sig)) return null

        val prefix = DOMAIN + "/self".toByteArray(Charsets.UTF_8)
        if (message.size <= prefix.size || !message.copyOf(prefix.size).contentEquals(prefix)) return null
        val payload = message.copyOfRange(prefix.size, message.size)
        val parsed = parseSelfRecord(payload) ?: return null
        if (!parsed.host.contentEquals(hostId)) return null
        if (parsed.relays.isEmpty()) return null
        return VerifiedFleetRecord(
            relay = RelayRecord(
                route = parsed.route,
                identity = parsed.identity,
                relays = parsed.relays,
            ),
            rev = parsed.rev,
            signedMs = parsed.signedMs,
            direct = parsed.direct,
        )
    }

    internal data class ParsedSelfRecord(
        val host: ByteArray,
        val rev: Long,
        val route: String,
        val relays: List<String>,
        val identity: String,
        val direct: List<String>,
        val sshHostKeys: List<String>,
        val signedMs: Long,
    )

    internal fun parseSelfRecord(bytes: ByteArray): ParsedSelfRecord? = runCatching {
        val r = Reader(bytes)
        val host = r.raw(32)
        val rev = r.u64()
        val route = r.text(MAX_FIELD)
        val relays = r.texts(MAX_RELAYS, MAX_FIELD)
        val identity = r.text(MAX_FIELD)
        val direct = r.texts(MAX_DIRECT, MAX_ADDRESS)
        val sshHostKeys = r.texts(MAX_HOST_KEYS, MAX_HOST_KEY)
        val signedMs = r.u64()
        r.finish()
        ParsedSelfRecord(host, rev, route, relays, identity, direct, sshHostKeys, signedMs)
    }.getOrNull()

    private fun verifyP256Signature(uncompressedKey65: ByteArray, message: ByteArray, sig64: ByteArray): Boolean =
        runCatching {
            val point = P256_DOMAIN.curve.decodePoint(uncompressedKey65)
            val pubParams = ECPublicKeyParameters(point, P256_DOMAIN)
            val digest = sha256(message)
            val r = BigInteger(1, sig64.copyOfRange(0, 32))
            val s = BigInteger(1, sig64.copyOfRange(32, 64))
            val verifier = ECDSASigner()
            verifier.init(false, pubParams)
            verifier.verifySignature(digest, r, s)
        }.getOrDefault(false)

    private fun containsSubarray(haystack: ByteArray, needle: ByteArray): Boolean {
        if (needle.isEmpty() || needle.size > haystack.size) return false
        outer@ for (i in 0..(haystack.size - needle.size)) {
            for (j in needle.indices) {
                if (haystack[i + j] != needle[j]) continue@outer
            }
            return true
        }
        return false
    }

    private fun compareBytesUnsigned(a: ByteArray, b: ByteArray): Int {
        val len = minOf(a.size, b.size)
        for (i in 0 until len) {
            val diff = (a[i].toInt() and 0xFF) - (b[i].toInt() and 0xFF)
            if (diff != 0) return diff
        }
        return a.size - b.size
    }

    private fun hexDigit(c: Char): Int = when (c) {
        in '0'..'9' -> c - '0'
        in 'a'..'f' -> c - 'a' + 10
        in 'A'..'F' -> c - 'A' + 10
        else -> -1
    }

    private const val HEX = "0123456789abcdef"

    internal class Writer {
        private val out = ByteArrayOutputStream()
        fun raw(bytes: ByteArray) = out.write(bytes)
        fun u8(v: Byte) = out.write(v.toInt() and 0xFF)
        fun u16(v: Int) {
            require(v in 0..0xFFFF)
            out.write((v ushr 8) and 0xFF)
            out.write(v and 0xFF)
        }
        fun u64(v: Long) {
            for (shift in 56 downTo 0 step 8) {
                out.write(((v ushr shift) and 0xFFL).toInt())
            }
        }
        fun bytes(data: ByteArray) {
            u16(data.size)
            raw(data)
        }
        fun text(s: String) = bytes(s.toByteArray(Charsets.UTF_8))
        fun toByteArray(): ByteArray = out.toByteArray()
    }

    internal class Reader(private val data: ByteArray) {
        private var pos = 0
        fun raw(len: Int): ByteArray {
            if (len < 0 || pos + len > data.size) error("Truncated fleet record")
            val slice = data.copyOfRange(pos, pos + len)
            pos += len
            return slice
        }
        fun u16(): Int {
            val b = raw(2)
            return ((b[0].toInt() and 0xFF) shl 8) or (b[1].toInt() and 0xFF)
        }
        fun u64(): Long {
            val b = raw(8)
            var v = 0L
            for (i in 0 until 8) {
                v = (v shl 8) or (b[i].toLong() and 0xFFL)
            }
            return v
        }
        fun text(maxLen: Int): String {
            val len = u16()
            if (len > maxLen) error("Field exceeds max length")
            return raw(len).decodeToString()
        }
        fun texts(maxCount: Int, maxLen: Int): List<String> {
            val n = u16()
            if (n > maxCount) error("List exceeds max count")
            return List(n) { text(maxLen) }
        }
        fun finish() {
            if (pos != data.size) error("Trailing bytes in fleet record")
        }
    }
}
