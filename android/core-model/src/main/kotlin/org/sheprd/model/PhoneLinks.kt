package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.text.Normalizer
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

/**
 * How this app reaches one paired computer, as an agent on a computer asks
 * with `sheprd phone links` (`control::phone::Link` there): only how it
 * connects, never what the computer shows.
 */
@Serializable
data class PhoneLink(
    val name: String,
    /** Empty, and left out, for a computer other than the asking one. */
    val device: String = "",
    /** online, connecting, offline, relay_banned, revoked, or outdated. */
    val status: String,
    val reason: String? = null,
    /** The host the live socket is open at, or `relay`. */
    val address: String? = null,
    @SerialName("seen_ms") val seenMs: Long? = null,
    val attempts: List<PhoneAttempt> = emptyList(),
    val log: List<String> = emptyList(),
) {
    /**
     * The link as another computer's agents may see it: no device id,
     * address, or log (whose failures name hosts), each try by its kind of
     * address alone, as iOS does.
     */
    fun redacted(): PhoneLink = copy(
        device = "",
        address = address?.let { if (it == "relay") it else "direct" },
        attempts = attempts.map { it.copy(address = "", reason = it.reason?.let(::category)) },
        log = emptyList(),
        // A reason in free text may name a host: only fixed words leave.
        reason = when (status) {
            "relay_banned" -> "A relay banned this phone's network address"
            "offline" -> reason?.let(::offlineCategory) ?: "Connection failed"
            else -> null
        },
    )

    companion object {
        /** The fixed words a failure may go out as to another computer. */
        val CATEGORIES = setOf(
            "Timed out", "Refused", "Name not found", "No network", "Connection lost", "Certificate refused",
            AddressAttempt.ANOTHER_COMPUTER,
        )

        fun category(reason: String): String = if (reason in CATEGORIES) reason else "Failed"

        private val OFFLINE_FIXED = setOf("The connection closed", "The connection failed")
        private val TRIED = Regex("""No address answered \(\d+ tried\)""")

        /** An offline reason as it may go out to another computer: a fixed phrase, matched whole, else a neutral word. */
        fun offlineCategory(reason: String): String =
            if (reason in OFFLINE_FIXED || TRIED.matches(reason)) reason else "Connection failed"
    }
}

/** How one address's latest try went (`control::phone::Attempt`). */
@Serializable
data class PhoneAttempt(
    /** Its host, or `relay`; empty, and left out, for another computer's. */
    val address: String = "",
    val kind: String = "",
    /** trying, answered, or failed; absent before it was tried. */
    val result: String? = null,
    val reason: String? = null,
) {
    companion object {
        /** [address]'s entry for its latest try, [attempt]; none yet when null. */
        fun of(address: String, kind: String, attempt: AddressAttempt?) = PhoneAttempt(
            address = address,
            kind = kind,
            result = when (attempt) {
                null -> null
                AddressAttempt.Trying -> "trying"
                AddressAttempt.Answered -> "answered"
                is AddressAttempt.Failed -> "failed"
            },
            reason = (attempt as? AddressAttempt.Failed)?.reason,
        )
    }
}

object PhoneLinks {
    /** The most lines a link's log keeps, and the longest line. */
    const val MAX_LOG_LINES = 12
    const val MAX_LINE_LENGTH = 160

    /**
     * The most bytes of the whole `driven` message: the computer closes a
     * socket on a message over 4 KiB.
     */
    const val MAX_BYTES = 3000

    /** Whether [query] names this computer: its device id exactly, or its name in any case or accent. */
    fun named(query: String, name: String, device: String): Boolean =
        device == query || fold(name) == fold(query)

    private fun fold(text: String): String =
        Normalizer.normalize(text.trim(), Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").lowercase()

    /** [computer]'s addresses in the order the phone tries them, then its relay, with each one's latest try. */
    fun attempts(computer: Computer, activeOrigin: String?, tried: AddressAttempts): List<PhoneAttempt> {
        val direct = computer.sessionOrigins(activeOrigin).mapNotNull { origin ->
            val kind = OriginKind.of(origin)
            val host = OriginKind.host(origin)
            if (kind == OriginKind.LOOPBACK || host == null) null else PhoneAttempt.of(host, kind.label, tried[origin])
        }
        val relay = computer.relay?.let { PhoneAttempt.of("relay", "Relay", tried[AddressAttempts.RELAY]) }
        return direct + listOfNotNull(relay)
    }

    /** The outcome carrying [links]. */
    fun outcome(links: List<PhoneLink>): JsonObject = buildJsonObject {
        put("outcome", "links")
        put("links", SheprdJson.encodeToJsonElement(ListSerializer(PhoneLink.serializer()), links))
    }

    /** The whole `driven` message for drive [id] answered with [links], in bytes. */
    fun encodedSize(id: Long, links: List<PhoneLink>): Int =
        LiveRequest.Driven(id, outcome(links)).toJsonObject().toString().encodeToByteArray().size

    /**
     * [links] cut so their `driven` answer fits [maxBytes]: logs go first,
     * then the tries of computers online, then everyone's, then the last
     * computers.
     */
    fun fit(id: Long, links: List<PhoneLink>, maxBytes: Int = MAX_BYTES): List<PhoneLink> {
        var cut = links.map { link ->
            link.copy(log = link.log.takeLast(MAX_LOG_LINES).map { it.take(MAX_LINE_LENGTH) })
        }
        val steps = ArrayDeque<(PhoneLink) -> PhoneLink>(
            listOf(
                { it.copy(log = emptyList()) },
                { if (it.status == "online") it.copy(attempts = emptyList()) else it },
                { it.copy(attempts = emptyList()) },
            ),
        )
        while (encodedSize(id, cut) > maxBytes) {
            val step = steps.removeFirstOrNull()
            cut = when {
                step != null -> cut.map(step)
                cut.isEmpty() -> break
                else -> cut.dropLast(1)
            }
        }
        return cut
    }
}

/** Each computer's latest link events, oldest first, for [PhoneLink.log]. */
class LinkLog(
    private val zone: () -> ZoneId = ZoneId::systemDefault,
    private val now: () -> Long = System::currentTimeMillis,
) {
    private val lines = HashMap<String, ArrayDeque<String>>()
    private val stamp = DateTimeFormatter.ofPattern("HH:mm:ss")

    @Synchronized
    fun add(device: String, line: String) {
        val time = stamp.format(Instant.ofEpochMilli(now()).atZone(zone()))
        val ring = lines.getOrPut(device) { ArrayDeque() }
        ring.addLast("$time $line".take(PhoneLinks.MAX_LINE_LENGTH))
        while (ring.size > PhoneLinks.MAX_LOG_LINES) ring.removeFirst()
    }

    @Synchronized
    fun lines(device: String): List<String> = lines[device]?.toList().orEmpty()

    @Synchronized
    fun forget(device: String) {
        lines.remove(device)
    }

    companion object {
        /** Each failed address of [tried] in a few words, for the log when a link goes offline. */
        fun failures(tried: AddressAttempts?): List<String> = tried?.byKey.orEmpty().mapNotNull { (key, attempt) ->
            val failed = attempt as? AddressAttempt.Failed ?: return@mapNotNull null
            val address = if (key == AddressAttempts.RELAY) "relay" else OriginKind.host(key) ?: key
            "$address: ${failed.reason}"
        }
    }
}
