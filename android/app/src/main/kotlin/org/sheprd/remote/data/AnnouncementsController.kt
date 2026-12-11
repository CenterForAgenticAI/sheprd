package org.sheprd.remote.data

import android.content.Context
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import okhttp3.OkHttpClient
import okhttp3.Request
import org.sheprd.model.SheprdJson
import java.io.IOException
import java.util.concurrent.TimeUnit

/** Where the newest accepted serial and the closed message ids are kept. */
interface AnnouncementStore {
    var kept: Long?
    var dismissed: List<String>
}

/** Downloads the announcements file and its signatures; null when none is published. */
fun interface AnnouncementSource {
    suspend fun download(): AnnouncementFiles?
}

/**
 * The maintainer's message pinned at the top of Home: downloaded at most
 * once an hour, checked by the Rust verifier behind [call], and closed by the
 * person until Undo. Any failure shows nothing and is only logged.
 */
class AnnouncementsController(
    private val scope: CoroutineScope,
    private val store: AnnouncementStore,
    private val source: AnnouncementSource,
    private val call: (String) -> String,
    private val version: String,
    private val nowMillis: () -> Long = System::currentTimeMillis,
    private val log: (String) -> Unit = {},
) {
    private val _message = MutableStateFlow<Announcement?>(null)

    /** The message Home shows now, or null. */
    val message: StateFlow<Announcement?> = _message.asStateFlow()

    private val _closed = MutableStateFlow<Announcement?>(null)

    /** The message just closed, which Undo brings back, or null. */
    val closed: StateFlow<Announcement?> = _closed.asStateFlow()

    private val lock = Any()
    private var lastAttempt: Long? = null
    private var fetched: Announcement? = null
    private var demo = false
    private var demoClosed = false

    /**
     * Downloads and checks the file off the main thread, unless one was
     * tried within the hour or demo mode is on. Returns the started job.
     */
    fun refresh(): Job? {
        val now = nowMillis()
        synchronized(lock) {
            if (demo) return null
            val last = lastAttempt
            if (last != null && now >= last && now - last < AnnouncementRules.REFRESH_INTERVAL_MILLIS) return null
            lastAttempt = now
        }
        return scope.launch {
            try {
                fetch(now)
            } catch (error: AnnouncementRefused) {
                log("announcements refused: ${error.message}")
                setFetched(null)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                // A download that failed keeps what is shown; the next try is within the hour.
                log("announcements download failed: $error")
            }
        }
    }

    private suspend fun fetch(now: Long) {
        val files = source.download()
        if (files == null) {
            log("no announcements published")
            setFetched(null)
            return
        }
        val kept = store.kept
        val request = AnnouncementRules.request(files, now / 1000L, kept, version, store.dismissed)
        val answer = AnnouncementRules.answer(call(request))
        store.kept = AnnouncementRules.nextKept(kept, answer.serial)
        // Closed while the download ran: the request still listed it open.
        setFetched(answer.message?.takeUnless { it.id in store.dismissed })
    }

    /** Shows the fixed demo message instead of the downloaded one while [on]. */
    fun setDemo(on: Boolean) = synchronized(lock) {
        if (demo == on) return@synchronized
        demo = on
        demoClosed = false
        _closed.value = null
        publish()
    }

    /** Hides the shown message and remembers its id, offering Undo. */
    fun close() = synchronized(lock) {
        val shown = _message.value ?: return@synchronized
        if (demo) {
            demoClosed = true
        } else {
            store.dismissed = AnnouncementRules.dismiss(store.dismissed, shown.id)
            fetched = null
        }
        _closed.value = shown
        publish()
    }

    /** Brings back the message just closed. */
    fun undo() = synchronized(lock) {
        val message = _closed.value ?: return@synchronized
        if (demo) {
            demoClosed = false
        } else {
            store.dismissed = AnnouncementRules.undo(store.dismissed, message.id)
            fetched = message
        }
        _closed.value = null
        publish()
    }

    /** Drops the Undo offer, once it has been shown long enough. */
    fun forgetUndo() {
        _closed.value = null
    }

    private fun setFetched(message: Announcement?) = synchronized(lock) {
        fetched = message
        publish()
    }

    private fun publish() {
        _message.value = when {
            demo -> AnnouncementRules.demo.takeUnless { demoClosed }
            else -> fetched
        }
    }
}

/** Keeps the serial and closed ids in the app's private preferences. */
class PrefsAnnouncementStore(context: Context) : AnnouncementStore {
    private val prefs = context.getSharedPreferences("sheprd_announcements", Context.MODE_PRIVATE)
    private val idsSerializer = ListSerializer(String.serializer())

    override var kept: Long?
        get() = if (prefs.contains(KEPT)) prefs.getLong(KEPT, 0L) else null
        set(value) {
            prefs.edit().apply { if (value == null) remove(KEPT) else putLong(KEPT, value) }.apply()
        }

    override var dismissed: List<String>
        get() = prefs.getString(DISMISSED, null)
            ?.let { runCatching { SheprdJson.decodeFromString(idsSerializer, it) }.getOrNull() }
            .orEmpty()
        set(value) {
            prefs.edit().putString(DISMISSED, SheprdJson.encodeToString(idsSerializer, value)).apply()
        }

    private companion object {
        const val KEPT = "kept_serial"
        const val DISMISSED = "dismissed_ids"
    }
}

/** Fetches `sheprd.org/announcements.json` and its signatures over HTTPS, each within its size cap. */
class HttpAnnouncementSource(
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .followSslRedirects(false)
        .build(),
) : AnnouncementSource {
    override suspend fun download(): AnnouncementFiles? = withContext(Dispatchers.IO) {
        val file = get(AnnouncementRules.URL, AnnouncementRules.MAX_FILE_BYTES) ?: return@withContext null
        AnnouncementFiles(
            file = file,
            openpgp = get(AnnouncementRules.OPENPGP_URL, AnnouncementRules.MAX_OPENPGP_BYTES),
            ed25519 = get(AnnouncementRules.ED25519_URL, AnnouncementRules.ED25519_BYTES),
        )
    }

    /** The body of [url], or null on 404; throws [IOException] on any other failure or past [max] bytes. */
    private fun get(url: String, max: Int): ByteArray? {
        val request = Request.Builder().url(url).build()
        client.newCall(request).execute().use { response ->
            if (response.code == 404) return null
            if (!response.isSuccessful) throw IOException("$url answered HTTP ${response.code}")
            val body = response.body ?: throw IOException("$url answered no body")
            if (body.contentLength() > max) throw IOException("$url is over $max bytes")
            val bytes = body.source()
            if (bytes.request(max + 1L)) throw IOException("$url is over $max bytes")
            return bytes.readByteArray()
        }
    }
}
