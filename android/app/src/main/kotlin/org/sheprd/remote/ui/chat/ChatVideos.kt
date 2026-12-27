package org.sheprd.remote.ui.chat

import android.content.Context
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.sheprd.model.BlockReader
import org.sheprd.model.ChatVideo
import org.sheprd.model.LibraryAuthor
import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryKind
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.net.VideoPath

/** One video in one reply. */
internal data class ChatVideoKey(val pane: PaneKey, val entry: Long, val video: ChatVideo)

/**
 * A video found on its computer. [streams] is false when the computer is too
 * old to send a part of a file: the video then downloads whole.
 */
internal data class ChatClip(val item: LibraryItem?, val path: VideoPath, val size: Long, val streams: Boolean)

internal data class ChatVideoStill(val image: Bitmap, val millis: Long)

/** Where a video stopped playing, and why. */
internal data class ChatVideoFailure(val problem: String, val millis: Long)

/**
 * The videos of the open chats, and the one that plays. The player lives here
 * rather than in its row, so it goes on while the row is scrolled away or the
 * phone turns. One plays at a time.
 */
internal object ChatVideos {
    var playing by mutableStateOf<ChatVideoPlayback?>(null)
        private set
    val clips = mutableStateMapOf<ChatVideoKey, ChatClip>()
    val stills = mutableStateMapOf<ChatVideoKey, ChatVideoStill>()

    /** Videos that failed while playing, back on their posters to try again. */
    val failures = mutableStateMapOf<ChatVideoKey, ChatVideoFailure>()

    /**
     * Finds the video on its computer. The Library takes a reply's files in
     * once the reply is whole, so a video just sent may need a moment.
     */
    suspend fun clip(key: ChatVideoKey, epoch: String?, fleet: FleetController): ChatClip {
        clips[key]?.let { return it }
        val device = key.pane.device
        val shared = key.video.shared
        val item = if (shared == null) {
            val request = epoch?.let { key.video.request(key.pane.pane, it, key.entry) } ?: throw IOException(MISSING)
            var found: LibraryItem? = null
            for (wait in listOf(0L, 1_000L, 2_000L, 4_000L)) {
                delay(wait)
                val (client, bearer) = fleet.sessionFor(device)
                found = client.chatVideo(request, bearer)
                if (found != null) break
            }
            found?.takeIf { it.isVideo && it.kind == LibraryKind.MEDIA && it.author == LibraryAuthor.AGENT } ?: throw IOException(MISSING)
        } else {
            null
        }
        val path = if (shared != null) VideoPath.Shared(shared.id) else VideoPath.Library(requireNotNull(item).id)
        val size = withContext(Dispatchers.IO) {
            val (client, bearer) = fleet.sessionFor(device)
            client.videoPart(path, 0, 2, bearer)?.second
        }
        return ChatClip(item, path, size ?: item?.size ?: 0, streams = size != null).also { clips[key] = it }
    }

    /** A frame from early in the video and its length, read from the few parts of the file that hold them. */
    suspend fun still(key: ChatVideoKey, clip: ChatClip, fleet: FleetController): ChatVideoStill? {
        stills[key]?.let { return it }
        if (!clip.streams) return null
        return withContext(Dispatchers.IO) {
            val source = stream(key.pane.device, clip, fleet)
            val reader = MediaMetadataRetriever()
            try {
                reader.setDataSource(source)
                val millis = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0
                // Not the very first frame, often black; the nearest whole one costs least.
                val early = minOf(millis / 10, 10_000) * 1_000
                reader.getScaledFrameAtTime(early, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, STILL, STILL)
                    ?.let { ChatVideoStill(it, millis) }
            } catch (_: RuntimeException) {
                // A format this phone does not read: the card stands without a picture.
                null
            } finally {
                reader.release()
                source.close()
            }
        }?.also { stills[key] = it }
    }

    /** Plays from the start, or from where it failed, in place of whatever played before. */
    fun play(context: Context, key: ChatVideoKey, clip: ChatClip, fleet: FleetController) {
        stop()
        val from = failures.remove(key)?.millis ?: 0
        playing = ChatVideoPlayback(context.applicationContext, key, stream(key.pane.device, clip, fleet), from, ::failed)
    }

    /** A failed player cannot go on: the next try finds the file again. */
    private fun failed(playback: ChatVideoPlayback, problem: String) {
        if (playing !== playback) return
        failures[playback.key] = ChatVideoFailure(problem, playback.millis)
        clips.remove(playback.key)
        stop()
    }

    private fun stream(device: String, clip: ChatClip, fleet: FleetController) = VideoStream(clip.size) { start, count ->
        val (client, bearer) = fleet.sessionFor(device)
        val (bytes, total) = client.videoPart(clip.path, start, count, bearer) ?: throw IOException("The computer sent the whole video")
        if (total != clip.size || bytes.size != count) throw IOException("This video changed on the computer.")
        bytes
    }

    fun stop() {
        playing?.close()
        playing = null
    }

    /** The chat is out of sight, though it may come back. */
    fun pause(pane: PaneKey) {
        playing?.takeIf { it.key.pane == pane }?.pause()
    }

    /** The person left the chat. */
    fun leave(pane: PaneKey) {
        if (playing?.key?.pane == pane) stop()
        clips.keys.removeAll { it.pane == pane }
        stills.keys.removeAll { it.pane == pane }
        failures.keys.removeAll { it.pane == pane }
    }

    private const val STILL = 1080
    private const val MISSING = "Couldn’t find this video in the computer’s Library."
}

/** A video that stays on its computer, read a block at a time as Android's player asks. */
internal class VideoStream(size: Long, fetch: suspend (start: Long, count: Int) -> ByteArray) : MediaDataSource() {
    private val job = Job()
    private val reader = BlockReader(size) { start, count -> patiently { fetch(start, count) } }

    /** Whether the last read failed: the player may take that for the end of the video. */
    @Volatile
    var broken = false
        private set

    override fun getSize() = reader.size

    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (!job.isActive) return -1
        broken = true
        return reader.read(position, buffer, offset, size).also { broken = false }
    }

    override fun close() = job.cancel()

    /**
     * Tries again while the phone finds another way to the computer, as when
     * it leaves Wi-Fi; what is buffered plays on meanwhile. Runs on the
     * player's own thread, which only takes an [IOException].
     */
    private fun patiently(body: suspend () -> ByteArray): ByteArray = try {
        runBlocking(job + Dispatchers.IO) {
            for (wait in listOf(1_000L, 2_000L, 4_000L)) {
                try {
                    return@runBlocking body()
                } catch (gone: RemoteStatusException) {
                    throw gone
                } catch (_: IOException) {
                    delay(wait)
                }
            }
            body()
        }
    } catch (failed: IOException) {
        throw failed
    } catch (failed: Exception) {
        throw IOException(failed)
    }
}

/** The video that plays: what its row and the full screen show and control. */
internal class ChatVideoPlayback(
    context: Context,
    val key: ChatVideoKey,
    private val stream: VideoStream,
    from: Long = 0,
    private val onFailure: (ChatVideoPlayback, String) -> Unit,
) {
    var millis by mutableStateOf(from)
        private set
    var length by mutableStateOf(0L)
        private set
    var isPlaying by mutableStateOf(true)
        private set
    /** Whether it waits for more of the file. */
    var isWaiting by mutableStateOf(true)
        private set
    var isFullScreen by mutableStateOf(false)

    private val scope: CoroutineScope = MainScope()
    private val audio = context.getSystemService(AudioManager::class.java)
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(MOVIE)
        // A call, dictation, or another app's sound.
        .setOnAudioFocusChangeListener { change -> if (change < 0) pause() }
        .build()
    private var prepared = false
    private var closed = false
    private var scrubbing = false
    private var surface: Surface? = null
    private val player = MediaPlayer()

    init {
        player.setAudioAttributes(MOVIE)
        player.setScreenOnWhilePlaying(true)
        player.setOnPreparedListener {
            prepared = true
            isWaiting = false
            length = it.duration.toLong().coerceAtLeast(0)
            if (from > 0) it.seekTo(from, MediaPlayer.SEEK_CLOSEST)
            if (isPlaying) play()
        }
        player.setOnInfoListener { _, what, _ ->
            when (what) {
                MediaPlayer.MEDIA_INFO_BUFFERING_START -> isWaiting = true
                MediaPlayer.MEDIA_INFO_BUFFERING_END, MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START -> isWaiting = false
            }
            false
        }
        player.setOnCompletionListener {
            if (stream.broken) {
                fail()
                return@setOnCompletionListener
            }
            // Back at the start, ready to play again.
            pause()
            millis = 0
            player.seekTo(0, MediaPlayer.SEEK_CLOSEST)
        }
        player.setOnErrorListener { _, _, _ ->
            fail()
            true
        }
        player.setDataSource(stream)
        player.prepareAsync()
        scope.launch {
            while (isActive) {
                if (prepared && !scrubbing && isPlaying) millis = player.currentPosition.toLong()
                delay(250)
            }
        }
    }

    private fun fail() {
        prepared = false
        isPlaying = false
        isWaiting = false
        audio.abandonAudioFocusRequest(focus)
        onFailure(this, "Couldn’t play this video. The computer may be offline, or its format unsupported.")
    }

    fun play() {
        if (closed) return
        isPlaying = true
        if (!prepared) return
        audio.requestAudioFocus(focus)
        player.start()
    }

    fun pause() {
        if (closed) return
        isPlaying = false
        if (prepared && player.isPlaying) player.pause()
        audio.abandonAudioFocusRequest(focus)
    }

    fun toggle() = if (isPlaying) pause() else play()

    /** Follows the person's finger along the bar. */
    fun scrub(to: Long) {
        scrubbing = true
        millis = to
    }

    fun scrubbed() {
        scrubbing = false
        if (prepared) player.seekTo(millis, MediaPlayer.SEEK_CLOSEST)
    }

    /** Draws on [next] from now on; the row and the full screen take turns. */
    fun show(next: Surface) {
        if (closed) return
        surface = next
        player.setSurface(next)
    }

    /** [gone] is about to go. Sound goes on without a picture. */
    fun hide(gone: Surface) {
        if (surface !== gone || closed) return
        surface = null
        player.setSurface(null)
    }

    fun close() {
        if (closed) return
        pause()
        closed = true
        prepared = false
        scope.coroutineContext[Job]?.cancel()
        // First, as the player's thread may wait on the network.
        stream.close()
        // Releasing waits for that thread.
        Thread({ player.release() }, "video-release").start()
    }

    private companion object {
        val MOVIE: AudioAttributes = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
            .build()
    }
}
