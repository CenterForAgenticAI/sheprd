package org.sheprd.remote

import android.media.MediaMetadataRetriever
import android.os.SystemClock
import android.view.TextureView
import android.view.ViewGroup
import android.widget.VideoView
import androidx.core.view.descendants
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.ChatVideo
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.model.MarkdownBlock
import org.sheprd.model.PaneKey
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.chat.ChatListItem
import org.sheprd.remote.ui.chat.ChatVideoKey
import org.sheprd.remote.ui.chat.ChatVideoPlayback
import org.sheprd.remote.ui.chat.VideoStream
import org.sheprd.remote.ui.chat.flattenChatTurns
import org.sheprd.remote.ui.chat.moviePictureListener
import org.sheprd.remote.ui.components.VideoActivity
import org.sheprd.remote.ui.components.openLocalFile
import org.sheprd.remote.ui.settings.ReplayEncoder

class VideoPlaybackTest {
    @Test fun chatMoviePlaysAndSeeksBetweenKeyframes() {
        val rows = flattenChatTurns(
            listOf(
                Entry(1, EntryKind.User("Make a video")),
                Entry(2, EntryKind.Agent("[Watch](</Movies/short demo.mp4>)\n\nA short clip.")),
            ),
            promptsOnly = false,
        )
        val video = rows.filterIsInstance<ChatListItem.MarkdownRow>().mapNotNull { it.video }.single()
        assertEquals("short demo.mp4", video.name)

        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val cover = context.resources.openRawResource(R.raw.you_card_demo_replay).use { it.readBytes() }
        val file = File.createTempFile("clip", ".mp4", context.cacheDir)
        try {
            ReplayEncoder.encode(file, frame = { cover }, checkActive = {})
            ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                val monitor = instrumentation.addMonitor(VideoActivity::class.java.name, null, false)
                scenario.onActivity { assertTrue(openLocalFile(it, file, video.name)) }
                val activity = requireNotNull(instrumentation.waitForMonitorWithTimeout(monitor, 10_000))
                try {
                    lateinit var player: VideoView
                    instrumentation.runOnMainSync {
                        player = (activity.window.decorView as ViewGroup).descendants.filterIsInstance<VideoView>().single()
                    }
                    val deadline = SystemClock.elapsedRealtime() + 10_000
                    var started = false
                    while (!started && SystemClock.elapsedRealtime() < deadline) {
                        instrumentation.runOnMainSync { started = player.isPlaying && player.currentPosition > 0 }
                        if (!started) Thread.sleep(50)
                    }
                    assertTrue("Playback did not start", started)
                    // The encoder puts a keyframe every second. Wait for actual
                    // playback, since a pending seek can echo the requested time.
                    instrumentation.runOnMainSync { player.seekTo(2750) }
                    Thread.sleep(350)
                    instrumentation.runOnMainSync {
                        assertTrue("Resumed at ${player.currentPosition} ms", player.currentPosition >= 2700)
                    }
                } finally {
                    instrumentation.runOnMainSync { activity.finish() }
                }
            }
        } finally {
            file.delete()
        }
    }

    @Test fun aVideoStreamsInPartsAndSeeks() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val cover = context.resources.openRawResource(R.raw.you_card_demo_replay).use { it.readBytes() }
        val file = File.createTempFile("stream", ".mp4", context.cacheDir)
        ReplayEncoder.encode(file, frame = { cover }, checkActive = {})
        val bytes = file.readBytes()
        file.delete()
        var failures = 1
        var limit = Int.MAX_VALUE
        val stream = {
            VideoStream(bytes.size.toLong()) { start, count ->
                if (failures-- > 0) throw IOException("The phone changed networks")
                if (start + count > limit) throw RemoteStatusException(404, "gone")
                bytes.copyOfRange(start.toInt(), start.toInt() + count)
            }
        }
        val reader = MediaMetadataRetriever()
        reader.setDataSource(stream())
        val length = requireNotNull(reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)).toLong()
        assertTrue("$length ms", length > 2000)
        assertTrue(reader.getScaledFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, 320, 320) != null)
        reader.release()

        val video = requireNotNull(ChatVideo.from(MarkdownBlock.Paragraph("[Clip](/tmp/clip.mp4)")))
        lateinit var playback: ChatVideoPlayback
        val key = ChatVideoKey(PaneKey("d", "p"), 1, video)
        var problem: String? = null
        fun start(from: Long = 0) = instrumentation.runOnMainSync {
            playback = ChatVideoPlayback(context, key, stream(), from) { _, why -> problem = why }
        }
        start()
        fun await(what: String, done: () -> Boolean) {
            val deadline = SystemClock.elapsedRealtime() + 10_000
            var now = false
            while (!now && SystemClock.elapsedRealtime() < deadline) {
                instrumentation.runOnMainSync { now = done() }
                if (!now) Thread.sleep(50)
            }
            assertTrue("$what: ${playback.millis} of ${playback.length} ms, $problem", now)
        }
        val scenario = ActivityScenario.launch(MainActivity::class.java)
        try {
            // The picture's view comes after the player, as in a chat.
            fun show() = scenario.onActivity { activity ->
                val picture = TextureView(activity)
                picture.surfaceTextureListener = moviePictureListener(playback)
                activity.addContentView(picture, ViewGroup.LayoutParams(320, 320))
            }
            show()
            await("Playback did not start") { playback.isPlaying && playback.millis > 0 && playback.length == length }
            instrumentation.runOnMainSync {
                playback.scrub(length - 800)
                playback.scrubbed()
            }
            await("Did not play on from there") { playback.millis > length - 700 }
            await("Did not go back to the start") { !playback.isPlaying && playback.millis == 0L }
            instrumentation.runOnMainSync { playback.close() }
            // The computer goes away, and a new try plays on from there.
            limit = 0
            start()
            await("Did not say it failed") { problem != null && !playback.isPlaying }
            instrumentation.runOnMainSync { playback.close() }
            limit = Int.MAX_VALUE
            problem = null
            start(from = length - 1500)
            show()
            await("Did not start where it failed") { playback.length == length && playback.isPlaying && playback.millis > length - 1450 }
            assertEquals(null, problem)
        } finally {
            instrumentation.runOnMainSync { playback.close() }
            scenario.close()
        }
    }
}
