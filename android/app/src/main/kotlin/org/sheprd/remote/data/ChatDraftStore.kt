package org.sheprd.remote.data

import android.content.Context
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import android.util.Log
import java.io.File
import java.io.IOException
import java.security.KeyStore
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import org.sheprd.model.DemoData
import org.sheprd.model.DraftContext
import org.sheprd.model.PaneKey
import org.sheprd.model.SheprdJson
import org.sheprd.remote.ui.chat.ChatDraft
import org.sheprd.remote.ui.chat.ChatDraftMap
import org.sheprd.remote.ui.chat.ChatDrafts

/** Where a restart puts the pictures of restored drafts, for the composer to show and send. */
internal fun restoredPictures(context: Context) = File(context.cacheDir, "drafts")

/** [pictures] names this draft's own copies: a picker's grant does not outlive the process. */
@Serializable
private data class SavedDraft(
    val key: PaneKey,
    val text: String,
    val context: List<DraftContext> = emptyList(),
    val pictures: List<String> = emptyList(),
)

/** One encrypted file per draft and per picture. Not thread safe: [ChatDraftStore] takes turns. */
internal class ChatDraftDisk(
    private val dir: File,
    private val restored: File,
    private val secret: () -> SecretKey,
) {
    /** The copy kept of each picture, by the URI the composer holds. */
    private val copies = mutableMapOf<PaneKey, Map<Uri, String>>()

    /** The saved drafts. One that cannot be read stays on disk, in case the key comes back. */
    fun load(): Map<PaneKey, ChatDraft> {
        restored.deleteRecursively()
        val files = dir.listFiles().orEmpty()
        val drafts = mutableMapOf<PaneKey, ChatDraft>()
        val used = mutableSetOf<String>()
        var damaged = false
        for (file in files.filter { it.extension == DRAFT }) {
            try {
                val saved = SheprdJson.decodeFromString<SavedDraft>(open(file).decodeToString())
                used += saved.pictures
                val pictures = saved.pictures.mapNotNull { name -> restore(name)?.let { it to name } }.toMap()
                copies[saved.key] = pictures
                val draft = ChatDraft(saved.text, pictures.keys.toList(), saved.context)
                if (!draft.isEmpty) drafts[saved.key] = draft
            } catch (e: Exception) {
                damaged = true
                Log.w(TAG, "Cannot restore a chat draft", e)
            }
        }
        // A write cut short can leave a picture no draft names.
        if (!damaged) files.filter { it.extension == PICTURE && it.name !in used }.forEach { it.delete() }
        return drafts
    }

    private fun restore(name: String): Uri? = try {
        val bytes = open(File(dir, name))
        restored.mkdirs()
        Uri.fromFile(File(restored, name).apply { writeBytes(bytes) })
    } catch (e: Exception) {
        Log.w(TAG, "Cannot restore a draft's picture", e)
        null
    }

    /** Saves [draft], or removes it when empty, and returns its pictures not copied yet. */
    fun save(key: PaneKey, draft: ChatDraft): List<Uri> {
        val before = copies[key].orEmpty()
        val kept = before.filterKeys { it in draft.images }
        val file = File(dir, name(key))
        if (draft.isEmpty) {
            AtomicFile(file).delete()
            if (file.exists()) throw IOException("Cannot remove a sent draft")
            copies.remove(key)
        } else {
            val saved = SavedDraft(key, draft.text.take(MAX_TEXT), draft.context, draft.images.mapNotNull(kept::get))
            write(file, SheprdJson.encodeToString(saved).encodeToByteArray())
            copies[key] = kept
            trim()
        }
        (before.values - kept.values.toSet()).forEach { File(dir, it).delete() }
        return draft.images - kept.keys
    }

    /** Keeps [bytes] as [uri]'s copy; the next [save] names it in the draft. */
    fun copy(key: PaneKey, uri: Uri, bytes: ByteArray) {
        // Named for its computer, so [forget] finds it even when no draft can say so.
        val name = "${hash(key.device)}.${UUID.randomUUID()}.$PICTURE"
        write(File(dir, name), bytes)
        copies[key] = copies[key].orEmpty() + (uri to name)
    }

    /** Removes every draft and picture of [device], readable or not. */
    fun forget(device: String) {
        copies.keys.removeAll { it.device == device }
        val left = listOf(dir, restored).flatMap { it.listFiles().orEmpty().toList() }
            .filter { it.name.startsWith(hash(device) + ".") }
            .filterNot { it.delete() || !it.exists() }
        if (left.isNotEmpty()) throw IOException("Cannot remove a forgotten computer's drafts")
    }

    /** The least recently edited drafts go first; [load] drops their pictures. */
    private fun trim() {
        val files = dir.listFiles().orEmpty().filter { it.extension == DRAFT }
        if (files.size > MAX_DRAFTS) files.sortedBy { it.lastModified() }.dropLast(MAX_DRAFTS).forEach { it.delete() }
    }

    private fun open(file: File): ByteArray {
        if (file.length() > MAX_FILE) throw IOException("Draft file too large")
        val bytes = AtomicFile(file).readFully()
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, secret(), GCMParameterSpec(128, bytes, 0, IV))
        cipher.updateAAD(file.name.encodeToByteArray())
        return cipher.doFinal(bytes, IV, bytes.size - IV)
    }

    private fun write(target: File, bytes: ByteArray) {
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, secret())
        cipher.updateAAD(target.name.encodeToByteArray())
        val sealed = cipher.iv + cipher.doFinal(bytes)
        dir.mkdirs()
        val file = AtomicFile(target)
        val stream = file.startWrite()
        try {
            stream.write(sealed)
            file.finishWrite(stream)
        } catch (e: IOException) {
            file.failWrite(stream)
            throw e
        }
    }

    private fun name(key: PaneKey) = "${hash(key.device)}.${hash(key.pane)}.$DRAFT"

    private fun hash(value: String) = MessageDigest.getInstance("SHA-256").digest(value.encodeToByteArray())
        .joinToString("") { "%02x".format(it) }

    companion object {
        private const val TAG = "SheprdDrafts"
        private const val DRAFT = "draft"
        private const val PICTURE = "picture"
        private const val CIPHER = "AES/GCM/NoPadding"
        private const val IV = 12
        private const val MAX_TEXT = 256 * 1024
        private const val MAX_FILE = 4L * 1024 * 1024
        const val MAX_DRAFTS = 64
    }
}

/** Keeps [drafts] on disk, so a message being written survives the app being closed or killed. */
internal class ChatDraftStore(
    private val disk: ChatDraftDisk,
    private val scope: CoroutineScope,
    private val drafts: ChatDraftMap,
    private val readPicture: suspend (Uri) -> ByteArray,
) {
    constructor(context: Context) : this(
        ChatDraftDisk(File(context.noBackupFilesDir, "chat-drafts"), restoredPictures(context), ::deviceKey),
        CoroutineScope(SupervisorJob() + Dispatchers.IO),
        ChatDrafts,
        { uri -> readPictures(context, listOf(uri)).single() },
    )

    private val lock = Mutex()
    private val dirty = ConcurrentHashMap.newKeySet<PaneKey>()
    /** Drafts whose last save failed, tried again with the next save of any draft. */
    private val failed = ConcurrentHashMap.newKeySet<PaneKey>()
    /** Forgotten computers whose drafts are still to be removed. */
    private val forgotten = ConcurrentHashMap.newKeySet<String>()
    /** Pictures being read, so typing does not read them again. */
    private val reading = ConcurrentHashMap.newKeySet<Pair<PaneKey, Uri>>()
    /** Pictures that could not be kept, tried again at the next [flush] rather than while typing. */
    private val unread = ConcurrentHashMap.newKeySet<Pair<PaneKey, Uri>>()

    /** Reads the saved drafts back, and saves each change from now on. Call on the main thread. */
    fun start() {
        drafts.onChange = ::changed
        drafts.onForget = { device ->
            forgotten += device
            scope.launch { save() }
        }
        scope.launch {
            val saved = guarded { disk.load() }.orEmpty()
            withContext(Dispatchers.Main) { drafts.restore(saved) }
        }
    }

    private fun changed(key: PaneKey) {
        if (DemoData.owns(key.device)) return
        val scheduled = !dirty.add(key)
        // A sent message must not come back as a draft, so its removal does not wait.
        val sent = drafts[key].isEmpty
        if (scheduled && !sent) return
        scope.launch {
            if (!sent) delay(SAVE_DELAY_MS)
            save()
        }
    }

    /** Saves what was typed in the last moment, as when the app leaves the screen. */
    fun flush() {
        val again = unread.toList()
        unread.removeAll(again.toSet())
        failed += again.map { it.first }
        scope.launch { save() }
    }

    private suspend fun save() {
        for (device in forgotten.toList()) guarded {
            disk.forget(device)
            forgotten -= device
        }
        for (key in dirty + failed) {
            val missing = guarded {
                // Before the draft is read, so a change made meanwhile is saved again.
                val edited = dirty.remove(key)
                if (failed.remove(key) || edited) disk.save(key, drafts[key]) else emptyList()
            }
            if (missing == null) failed += key
            // Apart from the lock: a cloud photo may take long, and words must not wait for it.
            for (uri in missing.orEmpty()) {
                val picture = key to uri
                if (picture !in unread && reading.add(picture)) scope.launch { copy(key, uri) }
            }
        }
    }

    private suspend fun copy(key: PaneKey, uri: Uri) {
        try {
            val bytes = readPicture(uri)
            val kept = guarded {
                if (uri in drafts[key].images) {
                    disk.copy(key, uri, bytes)
                    // Names the copy in the draft, at once or with the next save.
                    failed += key
                }
            }
            if (kept == null) unread += key to uri
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(TAG, "Cannot keep a draft's picture", e)
            unread += key to uri
        } finally {
            reading.remove(key to uri)
        }
        if (key in failed) save()
    }

    private suspend fun <T> guarded(work: () -> T): T? = lock.withLock {
        try {
            work()
        } catch (e: Exception) {
            Log.w(TAG, "Cannot reach the saved chat drafts", e)
            null
        }
    }

    private companion object {
        const val TAG = "SheprdDrafts"
        const val SAVE_DELAY_MS = 500L
    }
}

private fun deviceKey(): SecretKey {
    val alias = "sheprd-chat-drafts-v1"
    val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (keys.getKey(alias, null) as? SecretKey)?.let { return it }
    val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
}
