package org.sheprd.remote.ui.chat

import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.sheprd.remote.system.prepareSharedImage

/** The most pictures one message takes. */
internal const val MAX_CHAT_PICTURES = 4

/** [current] with [added] after it, each once, up to what one message takes. */
internal fun <T> withPictures(current: List<T>, added: List<T>): List<T> =
    (current + added).distinct().take(MAX_CHAT_PICTURES)

/** Copies [input] to [file], or returns false and leaves no file when it holds more than [limit] bytes. */
@Throws(IOException::class)
internal fun copyBounded(input: InputStream, file: File, limit: Int): Boolean {
    var whole = false
    try {
        file.outputStream().use { output ->
            val buffer = ByteArray(64 * 1024)
            var total = 0
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                total += read
                if (total > limit) return false
                output.write(buffer, 0, read)
            }
        }
        whole = true
        return true
    } finally {
        if (!whole) file.delete()
    }
}

/** The clipboard's pictures, for the composer's Paste Photo. */
internal object ClipboardPictures {
    /** Under the daemon's `MAX_UPLOAD`; anything larger is shrunk. */
    private const val MAX_BYTES = 3_200_000

    /** What the daemon takes as it is; anything else is made a JPEG. */
    private val SENDABLE = setOf("image/jpeg", "image/png", "image/gif", "image/webp")
    private val mutex = Mutex()
    private var cleared = false
    private val cleanup = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** Whether a picture is copied. Reads only the clip's description, so Android shows no paste notice. */
    fun available(context: Context): Boolean =
        context.getSystemService(ClipboardManager::class.java)?.primaryClipDescription?.hasMimeType("image/*") == true

    /**
     * The copied pictures, up to [limit], as files of our own: the clipboard's URIs stop
     * being readable once something else is copied, which may be before the message is sent.
     * Hand them to [discard] once no message needs them.
     */
    @Throws(IOException::class)
    suspend fun paste(context: Context, limit: Int): List<Uri> {
        val files = mutableListOf<File>()
        var kept = false
        try {
            withContext(Dispatchers.IO) { copyInto(files, context, limit) }
            kept = true
            return files.map { Uri.fromFile(it) }
        } finally {
            // Out here so a paste cancelled just as it finished leaves no files either.
            if (!kept) delete(files)
        }
    }

    /** Deletes those of [pictures] that [paste] made; photos picked from the library are left alone. */
    fun discard(context: Context, pictures: List<Uri>) {
        val directory = directory(context)
        delete(pictures.filter { it.scheme == "file" }.mapNotNull { it.path }.map(::File).filter { it.parentFile == directory })
    }

    private fun delete(files: List<File>) {
        if (files.isNotEmpty()) cleanup.launch { files.forEach { it.delete() } }
    }

    private fun directory(context: Context) = File(context.cacheDir, "pasted")

    private suspend fun copyInto(files: MutableList<File>, context: Context, limit: Int) {
        val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
            ?: throw IOException("There is no photo to paste")
        val resolver = context.contentResolver
        val directory = directory(context)
        mutex.withLock {
            // Drafts last as long as the process, so files from an earlier one are unused.
            if (!cleared) directory.deleteRecursively()
            cleared = true
            directory.mkdirs()
        }
        val pictures = (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
            .filter { uri ->
                // A provider that names no type is trusted to match the clip's own description.
                (resolver.getType(uri) ?: "image/*").startsWith("image/")
            }
            .take(limit)
        if (pictures.isEmpty()) throw IOException("There is no photo to paste")
        for (uri in pictures) {
            currentCoroutineContext().ensureActive()
            val file = File(directory, UUID.randomUUID().toString())
            files += file
            try {
                val input = resolver.openInputStream(uri) ?: throw IOException("Could not read the copied photo")
                val whole = input.use { resolver.getType(uri) in SENDABLE && copyBounded(it, file, MAX_BYTES) }
                if (!whole) {
                    val shrunk = prepareSharedImage(context, uri) ?: throw IOException("Could not read the copied photo")
                    file.writeBytes(shrunk.jpegBytes)
                }
            } catch (e: SecurityException) {
                throw IOException("Could not read the copied photo", e)
            }
        }
    }
}
