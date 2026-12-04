package org.sheprd.model

import kotlinx.serialization.Serializable
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.Base64
import java.util.zip.DataFormatException

/**
 * `live_deflate.json`, written by the daemon's Rust tests
 * (`native/tests/deflate_fixture.rs`): the frames of one socket opened with
 * `?compress=deflate` (a `home`, its `home_changes`, and the `home` again),
 * and the messages they inflate to.
 */
class LiveInflaterTests {
    @Serializable
    data class Fixture(val frames: List<String>, val messages: List<String>)

    private fun fixture(): Fixture {
        val path = "ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/live_deflate.json"
        val file = listOf(File("../../$path"), File("../$path"), File(path)).firstOrNull { it.exists() }
            ?: error("$path not found from ${File(".").absolutePath}")
        return SheprdJson.decodeFromString(Fixture.serializer(), file.readText())
    }

    private fun frame(base64: String) = Base64.getDecoder().decode(base64)

    @Test
    fun inflatesEachFrameInOrderThroughOneStream() {
        val fixture = fixture()
        assertEquals(fixture.messages.size, fixture.frames.size)
        LiveInflater().use { inflater ->
            fixture.frames.zip(fixture.messages).forEach { (frame, message) ->
                assertEquals(message, inflater.inflate(frame(frame)))
            }
        }
    }

    @Test
    fun inflatedFramesReadAsHomes() {
        val live = LiveHome()
        LiveInflater().use { inflater ->
            fixture().frames.forEach { assertTrue(live.event(inflater.inflate(frame(it))) is LiveEvent.HomeEvent) }
        }
    }

    /** A frame out of order breaks the stream, as a lost frame would. */
    @Test
    fun aFrameReadOutOfOrderFails() {
        LiveInflater().use { inflater ->
            assertThrows(DataFormatException::class.java) { inflater.inflate(frame(fixture().frames[2])) }
        }
    }
}
