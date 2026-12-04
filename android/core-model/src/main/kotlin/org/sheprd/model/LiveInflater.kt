package org.sheprd.model

import java.io.ByteArrayOutputStream
import java.util.zip.DataFormatException
import java.util.zip.Inflater

/**
 * Inflates the binary frames of a live socket opened with `?compress=deflate`
 * (`docs/ios-app-plan.md`, "The v2 wire, exactly"). The daemon writes all of
 * one socket's frames as a single raw DEFLATE stream, each ending in a sync
 * flush, so one inflater per socket reads every frame whole as it arrives, in
 * order. A frame it cannot read leaves the stream broken: the socket must
 * close.
 */
class LiveInflater : AutoCloseable {
    private val inflater = Inflater(true)
    private var closed = false

    /** The message [frame] carries. */
    @Synchronized
    @Throws(DataFormatException::class)
    fun inflate(frame: ByteArray): String {
        if (closed) throw DataFormatException("the inflater is closed")
        inflater.setInput(frame)
        val message = ByteArrayOutputStream(frame.size * 4)
        val chunk = ByteArray(CHUNK_BYTES)
        while (true) {
            val produced = inflater.inflate(chunk)
            message.write(chunk, 0, produced)
            if (message.size() > MAX_MESSAGE_BYTES) throw DataFormatException("a live message inflates past its limit")
            // The daemon never ends the stream; later frames could not be read.
            if (inflater.finished()) throw DataFormatException("the live stream ended")
            if (inflater.needsDictionary()) throw DataFormatException("the live stream asks for a dictionary")
            // A full chunk may leave more to come out.
            if (produced < chunk.size && inflater.needsInput()) break
        }
        return String(message.toByteArray(), Charsets.UTF_8)
    }

    @Synchronized
    override fun close() {
        if (!closed) {
            closed = true
            inflater.end()
        }
    }

    companion object {
        /** The most one frame may inflate to, well above the largest chat snapshot the daemon sends. */
        const val MAX_MESSAGE_BYTES = 64 shl 20
        private const val CHUNK_BYTES = 64 shl 10
    }
}
