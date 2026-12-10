package org.sheprd.remote.data

import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import org.sheprd.model.DemoData
import org.sheprd.model.DemoLibrary
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryPlaces
import org.sheprd.remote.net.RemoteStatusException

/** What asking the paired computers for an item's file came to. */
sealed interface LibraryFile {
    data class Ready(val file: File) : LibraryFile

    /** Its computer keeps no copy any more. */
    data object Purged : LibraryFile

    /** Every computer that answered says another one has it. */
    data object Elsewhere : LibraryFile
    data object Unreachable : LibraryFile
    data class Failed(val message: String) : LibraryFile
}

/**
 * The previews and files of Library items, from whichever paired computer
 * has them, kept on the phone within a bound. Ids are UUIDs (checked when a
 * listing is read), so they name the files.
 */
class LibraryFiles internal constructor(private val fleet: FleetController, private val library: LibraryController) {
    private val thumbs: File get() = File(fleet.repository.libraryCacheDir, "thumbs")
    private val files: File get() = File(fleet.repository.libraryCacheDir, "files")

    /** A screen of previews must not take every connection to a computer. */
    private val requests = Semaphore(4)
    private val downloads = ConcurrentHashMap<String, Mutex>()

    /** The item's preview, a picture file's bytes, from the phone or a computer that has it; null when none is to be had now. */
    suspend fun preview(entry: LibraryEntry): ByteArray? {
        val item = entry.item
        if (!item.hasThumb) return null
        return withContext(Dispatchers.IO) {
            if (DemoData.owns(item.host.id)) return@withContext DemoLibraryArt.png(item, PREVIEW_SIDE)
            val kept = File(thumbs, "${item.id}.jpg")
            readOrNull(kept) ?: requests.withPermit { download(entry) }?.also { store(kept, it) }
        }
    }

    private suspend fun download(entry: LibraryEntry): ByteArray? {
        for (device in entry.devices) {
            try {
                val (client, bearer) = fleet.sessionFor(device)
                client.libraryThumb(entry.id, bearer)?.let { return it }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Another computer that listed it may have the preview too.
            }
        }
        return null
    }

    /**
     * The item's file, asked of the computer it was sent on, then of the
     * others. [onProgress] hears the bytes read and the total, or -1.
     */
    suspend fun file(entry: LibraryEntry, onProgress: (Long, Long) -> Unit = { _, _ -> }): LibraryFile = withContext(Dispatchers.IO) {
        val item = entry.item
        val kept = File(File(files, item.id), fileName(item))
        downloads.getOrPut(item.id) { Mutex() }.withLock {
            if (kept.isFile) return@withLock LibraryFile.Ready(kept)
            if (item.purged) return@withLock LibraryFile.Purged
            if (DemoData.owns(item.host.id)) return@withLock demo(item, kept)
            var unreachable = false
            var refusal: String? = null
            val offline = fleet.state.value.machines.filter { it.status == MachineLinkState.OFFLINE }.mapTo(HashSet()) { it.computer.device }
            for (device in LibraryPlaces.sources(entry, library.places())) {
                if (device in offline) {
                    unreachable = true
                    continue
                }
                try {
                    val (client, bearer) = fleet.sessionFor(device)
                    client.downloadLibraryFile(item.id, kept, bearer, onProgress)
                    prune(files, MAX_FILES)
                    return@withLock LibraryFile.Ready(kept)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: RemoteStatusException) {
                    when (e.statusCode) {
                        410 -> return@withLock LibraryFile.Purged
                        404, 409 -> Unit
                        else -> refusal = e.message
                    }
                } catch (_: Exception) {
                    unreachable = true
                }
            }
            when {
                refusal != null -> LibraryFile.Failed(refusal)
                unreachable -> LibraryFile.Unreachable
                else -> LibraryFile.Elsewhere
            }
        }
    }

    private fun demo(item: LibraryItem, kept: File): LibraryFile = try {
        kept.parentFile?.mkdirs()
        val text = DemoLibrary.text(item)
        if (text != null) kept.writeText(text) else kept.writeBytes(DemoLibraryArt.png(item, 1080))
        LibraryFile.Ready(kept)
    } catch (e: IOException) {
        LibraryFile.Failed(e.message ?: "The file could not be written")
    }

    internal fun clearFiles() {
        files.deleteRecursively()
    }

    internal fun clearAll() {
        thumbs.deleteRecursively()
        clearFiles()
    }

    private fun readOrNull(file: File): ByteArray? = try {
        if (file.isFile) file.readBytes() else null
    } catch (_: IOException) {
        null
    }

    private fun store(file: File, bytes: ByteArray) {
        try {
            file.parentFile?.mkdirs()
            file.writeBytes(bytes)
            prune(thumbs, MAX_THUMBS)
        } catch (_: IOException) {
            // It is read again next time.
        }
    }

    /** Deletes the oldest files of [dir] until it holds at most [bound] bytes. */
    private fun prune(dir: File, bound: Long) {
        val kept = dir.walkTopDown().filter { it.isFile }.sortedByDescending { it.lastModified() }.toList()
        var total = 0L
        kept.forEachIndexed { index, file ->
            total += file.length()
            // The file just read stays, however large.
            if (index > 0 && total > bound) file.delete()
        }
    }

    companion object {
        /** A preview's longest side on the computers (`sheprd_library::thumb`). */
        const val PREVIEW_SIDE = 480
        private const val MAX_THUMBS = 48L * 1024 * 1024
        private const val MAX_FILES = 256L * 1024 * 1024

        /** The name to save the item's file under: its own, kept to characters every file system takes. */
        fun fileName(item: LibraryItem): String {
            val safe = item.name.orEmpty().map { if (it.isLetterOrDigit() || it in "._- ()") it else '_' }.joinToString("").trim().trimStart('.').takeLast(80)
            return safe.ifEmpty { if (item.mime == "text/html") "page.html" else item.kind.wire }
        }
    }
}
