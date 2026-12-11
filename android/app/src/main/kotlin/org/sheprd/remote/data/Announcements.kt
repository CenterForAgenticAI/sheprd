package org.sheprd.remote.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import org.sheprd.model.SheprdJson
import java.util.Base64

/** How much a maintainer's message matters; drawn with its own glyph, never by color alone. */
enum class AnnouncementLevel {
    INFO,
    WARNING,
    CRITICAL,
    ;

    companion object {
        fun parse(text: String): AnnouncementLevel = when (text) {
            "warning" -> WARNING
            "critical" -> CRITICAL
            else -> INFO
        }
    }
}

@Serializable
data class AnnouncementLink(val label: String, val url: String)

/** The one message Home shows, as `current_announcement` chose it. */
@Serializable
data class Announcement(
    val id: String,
    @SerialName("level") val levelName: String = "info",
    val title: String,
    val body: String = "",
    val link: AnnouncementLink? = null,
    val published: Long = 0L,
    /** When it stops showing, in Unix seconds: its own expiry or the file's, whichever is first. */
    val expires: Long = Long.MAX_VALUE,
) {
    val level: AnnouncementLevel get() = AnnouncementLevel.parse(levelName)

    /** Its place in the order messages show in, kept once it is closed. */
    val place: AnnouncementClosed get() = AnnouncementClosed(published, id)

    /** Whether it has stopped showing at [nowMillis]. */
    fun expired(nowMillis: Long): Boolean = expires != Long.MAX_VALUE && nowMillis / 1000L >= expires
}

/**
 * The place of the newest message the person closed: `published`, then `id`,
 * as `sheprd_announcements::Closed` orders them. Neither it nor an older
 * message shows again, even once it expires or leaves the file.
 */
@Serializable
data class AnnouncementClosed(val published: Long, val id: String) : Comparable<AnnouncementClosed> {
    override fun compareTo(other: AnnouncementClosed): Int =
        compareValuesBy(this, other, AnnouncementClosed::published, AnnouncementClosed::id)
}

/** A verified file's stamp and the message to show, if any. */
@Serializable
data class AnnouncementAnswer(
    val serial: Long,
    val expires: Long = 0L,
    val message: Announcement? = null,
)

/** The downloaded file and whichever of its signatures were published. */
class AnnouncementFiles(
    val file: ByteArray,
    val openpgp: ByteArray?,
    val ed25519: ByteArray?,
)

/** Why no message came back: the call refused the file, or its answer did not read. */
class AnnouncementRefused(message: String) : Exception(message)

/** The pure rules around the `current_announcement` call, apart from storage and the network. */
object AnnouncementRules {
    const val URL = "https://sheprd.org/announcements.json"
    const val OPENPGP_URL = "$URL.asc"
    const val ED25519_URL = "$URL.sig"
    const val MAX_FILE_BYTES = 64 * 1024
    const val MAX_OPENPGP_BYTES = 16 * 1024
    const val ED25519_BYTES = 64

    /** The least time between two downloads. */
    const val REFRESH_INTERVAL_MILLIS = 60L * 60L * 1000L

    private val base64Url = Base64.getUrlEncoder().withoutPadding()

    /** The serial to keep after an answer: the newer of the kept one and the answer's. */
    fun nextKept(kept: Long?, serial: Long): Long =
        if (kept == null || serial > kept) serial else kept

    /** What is kept after closing [message]: the newer of [closed] and its place. */
    fun close(closed: AnnouncementClosed?, message: Announcement): AnnouncementClosed =
        message.place.let { place -> if (closed == null || place > closed) place else closed }

    /** Whether [message] is the closed one or older. */
    fun hides(closed: AnnouncementClosed?, message: Announcement): Boolean =
        closed != null && message.place <= closed

    /** The version the file's ranges compare against: `20261209.1` of `20261209.1-debug`. */
    fun clientVersion(versionName: String): String = versionName.substringBefore('-').trim()

    /** The request for `FleetLogNative.call`, with byte fields in base64url. */
    fun request(
        files: AnnouncementFiles,
        nowSeconds: Long,
        kept: Long?,
        version: String,
        closed: AnnouncementClosed?,
    ): String = buildJsonObject {
        put("call", "current_announcement")
        put("file", base64Url.encodeToString(files.file))
        put("openpgp", files.openpgp?.let { JsonPrimitive(base64Url.encodeToString(it)) } ?: JsonNull)
        put("ed25519", files.ed25519?.let { JsonPrimitive(base64Url.encodeToString(it)) } ?: JsonNull)
        put("now", nowSeconds)
        put("kept", kept?.let { JsonPrimitive(it) } ?: JsonNull)
        put("platform", "android")
        put("version", version)
        put("closed", closed?.let { SheprdJson.encodeToJsonElement(it) } ?: JsonNull)
    }.toString()

    /** Reads the call's `{"ok": …}` answer; throws [AnnouncementRefused] on `{"error": …}` or bad JSON. */
    fun answer(json: String): AnnouncementAnswer {
        val root = runCatching { SheprdJson.parseToJsonElement(json).jsonObject }
            .getOrElse { throw AnnouncementRefused("unreadable answer") }
        (root["error"] as? JsonObject)?.let { throw AnnouncementRefused(it.toString()) }
        val ok = root["ok"] ?: throw AnnouncementRefused("answer without ok")
        return runCatching { SheprdJson.decodeFromJsonElement<AnnouncementAnswer>(ok) }
            .getOrElse { throw AnnouncementRefused("unreadable answer: ${it.message}") }
    }

    /** What demo mode shows, with no download, for screenshots. */
    val demo = Announcement(
        id = "demo-welcome",
        levelName = "info",
        title = "Sheprd 20261209.1 is out",
        body = "Herdr 2 tabs now survive closing a workspace, and Windows updates install again.",
        link = AnnouncementLink("Release notes", "https://github.com/sheprd-labs/sheprd/releases"),
        published = 0L,
    )
}
