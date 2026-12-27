package org.sheprd.model

/** The part of a file an HTTP 206 answer holds, [last] included: `bytes 0-1/4096`. */
data class ByteRange(val start: Long, val last: Long, val total: Long) {
    companion object {
        private val HEADER = Regex("""bytes (\d{1,18})-(\d{1,18})/(\d{1,18})""", RegexOption.IGNORE_CASE)

        fun parse(contentRange: String): ByteRange? {
            val (start, last, total) = HEADER.matchEntire(contentRange.trim())?.destructured ?: return null
            return ByteRange(start.toLong(), last.toLong(), total.toLong()).takeIf { it.start <= it.last && it.last < it.total }
        }
    }
}

/**
 * Reads a file of [size] bytes in blocks that [fetch] brings, keeping the
 * last few: a player asks for a little at a time, and goes back and forth
 * between a video's sound and picture. One thread at a time reads.
 */
class BlockReader(
    val size: Long,
    private val block: Int = 512 * 1024,
    private val kept: Int = 12,
    private val fetch: (start: Long, count: Int) -> ByteArray,
) {
    private val blocks = object : LinkedHashMap<Long, ByteArray>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: Map.Entry<Long, ByteArray>) = size > kept
    }

    /** Copies up to [count] bytes from [position]; answers how many, or -1 at the end. */
    @Synchronized
    fun read(position: Long, into: ByteArray, offset: Int, count: Int): Int {
        if (position < 0 || position >= size) return -1
        if (count <= 0) return 0
        val index = position / block
        val start = index * block
        val bytes = blocks[index] ?: fetch(start, minOf(block.toLong(), size - start).toInt()).also { blocks[index] = it }
        val from = (position - start).toInt()
        val copied = minOf(count, bytes.size - from)
        if (copied <= 0) return -1
        bytes.copyInto(into, offset, from, from + copied)
        return copied
    }
}

/** How a video's length and position read: `7:55`, or `1:02:09`. */
fun videoTime(millis: Long): String {
    val whole = maxOf(millis, 0) / 1000
    val hours = whole / 3600
    val minutes = whole / 60 % 60
    val tail = (whole % 60).toString().padStart(2, '0')
    return if (hours > 0) "$hours:${minutes.toString().padStart(2, '0')}:$tail" else "$minutes:$tail"
}
