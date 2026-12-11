package org.sheprd.remote.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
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
) {
    val level: AnnouncementLevel get() = AnnouncementLevel.parse(levelName)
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

    /** Closed ids kept, so the list sent with each call stays small. */
    const val MAX_DISMISSED = 64

    /** The least time between two downloads. */
    const val REFRESH_INTERVAL_MILLIS = 60L * 60L * 1000L

    private val base64Url = Base64.getUrlEncoder().withoutPadding()

    /** The serial to keep after an answer: the newer of the kept one and the answer's. */
    fun nextKept(kept: Long?, serial: Long): Long =
        if (kept == null || serial > kept) serial else kept

    /** [dismissed] with [id] closed last, the oldest dropped past [MAX_DISMISSED]. */
    fun dismiss(dismissed: List<String>, id: String): List<String> =
        (dismissed - id + id).takeLast(MAX_DISMISSED)

    /** [dismissed] with [id] opened again, as Undo asks. */
    fun undo(dismissed: List<String>, id: String): List<String> = dismissed - id

    /** The version the file's ranges compare against: `20261209.1` of `20261209.1-debug`. */
    fun clientVersion(versionName: String): String = versionName.substringBefore('-').trim()

    /** The request for `FleetLogNative.call`, with byte fields in base64url. */
    fun request(
        files: AnnouncementFiles,
        nowSeconds: Long,
        kept: Long?,
        version: String,
        dismissed: List<String>,
    ): String = buildJsonObject {
        put("call", "current_announcement")
        put("file", base64Url.encodeToString(files.file))
        put("openpgp", files.openpgp?.let { JsonPrimitive(base64Url.encodeToString(it)) } ?: JsonNull)
        put("ed25519", files.ed25519?.let { JsonPrimitive(base64Url.encodeToString(it)) } ?: JsonNull)
        put("now", nowSeconds)
        put("kept", kept?.let { JsonPrimitive(it) } ?: JsonNull)
        put("platform", "android")
        put("version", version)
        put("dismissed", buildJsonArray { dismissed.forEach { add(JsonPrimitive(it)) } })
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
