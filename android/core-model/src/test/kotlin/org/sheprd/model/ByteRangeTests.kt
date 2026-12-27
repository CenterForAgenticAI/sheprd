package org.sheprd.model

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ByteRangeTests {
    @Test
    fun anAnswerSaysWhichPartItHolds() {
        assertEquals(ByteRange(2, 5, 160_000), ByteRange.parse("bytes 2-5/160000"))
        for (bad in listOf("bytes */10", "bytes 5-2/10", "bytes 0-10/10", "items 0-1/10", "bytes 0-1/*", "")) {
            assertNull(bad, ByteRange.parse(bad))
        }
    }

    @Test
    fun aPlayerReadsAcrossBlocksAndBackWithoutFetchingAgain() {
        val file = ByteArray(25) { it.toByte() }
        val fetched = mutableListOf<Long>()
        val reader = BlockReader(25, block = 10, kept = 2) { start, count ->
            fetched += start
            file.copyOfRange(start.toInt(), start.toInt() + count)
        }
        val out = ByteArray(25)
        var at = 0
        while (true) {
            val read = reader.read(at.toLong(), out, at, 7)
            if (read < 0) break
            at += read
        }
        assertArrayEquals(file, out)
        assertEquals(listOf(0L, 10L, 20L), fetched)
        reader.read(12, out, 0, 3)
        assertEquals(3, fetched.size)
        // Let go to make room, so it is fetched again.
        reader.read(0, out, 0, 1)
        assertEquals(listOf(0L, 10L, 20L, 0L), fetched)
        assertEquals(-1, reader.read(25, out, 0, 1))
    }

    @Test
    fun timesRead() {
        assertEquals(listOf("0:00", "0:05", "7:55", "1:02:09"), listOf(-4L, 5_900L, 475_300L, 3_729_000L).map(::videoTime))
    }
}
