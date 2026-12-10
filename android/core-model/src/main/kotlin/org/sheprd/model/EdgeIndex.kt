package org.sheprd.model

/**
 * The index on the edge of a long list: each section's letter, then a dot for
 * each row it shows, so a list of a few sections still has a mark per agent to
 * aim at. Dots past what fits are thinned evenly, as iOS's `EdgeIndex` does.
 */
object EdgeIndex {
    sealed interface Mark {
        data class Letter(val letter: String) : Mark

        /** One row, in its status's color. */
        data class Dot(val status: Home.AgentStatus) : Mark
    }

    /** A mark, and the id of the header or row a touch on it scrolls to. */
    data class Entry(val target: String, val mark: Mark)

    data class Row(val id: String, val status: Home.AgentStatus)

    /** A section as the index reads it; [rows] is empty while it is folded. */
    data class Part(val target: String, val title: String, val rows: List<Row>)

    /** How tall each mark is, in whatever unit the caller lays out in. */
    data class Metrics(val letter: Float, val dot: Float) {
        fun height(entry: Entry): Float = if (entry.mark is Mark.Letter) letter else dot

        fun total(entries: List<Entry>): Float = entries.fold(0f) { sum, entry -> sum + height(entry) }
    }

    /**
     * The entries for [parts], at most [capacity] when the letters leave room
     * for a dot per open section. Each keeps that one, and shares what is left
     * by its size, rounded down so the shares never add up past the room.
     */
    fun entries(parts: List<Part>, capacity: Int): List<Entry> {
        val rows = parts.sumOf { it.rows.size }
        val room = (capacity - parts.size).coerceAtLeast(0)
        val open = parts.count { it.rows.isNotEmpty() }
        val spare = (room - open).coerceAtLeast(0)
        return parts.flatMap { part ->
            val share = when {
                rows <= room || part.rows.isEmpty() -> part.rows.size
                // With one row in every open section there is nothing to share, hence the guard.
                else -> 1 + spare * (part.rows.size - 1) / (rows - open).coerceAtLeast(1)
            }
            listOf(Entry(part.target, Mark.Letter(part.title.take(1).uppercase().ifEmpty { "•" }))) +
                evenly(part.rows, share).map { Entry(it.id, Mark.Dot(it.status)) }
        }
    }

    /**
     * The entries that fit [height]. With more sections than it can give a dot
     * each, such as a list by workspace, only letters stay, thinned in turn.
     */
    fun fitting(parts: List<Part>, height: Float, metrics: Metrics): List<Entry> {
        val dots = ((height - parts.size * metrics.letter) / metrics.dot).toInt().coerceAtLeast(0)
        val all = entries(parts, parts.size + dots)
        if (metrics.total(all) <= height) return all
        val letters = all.filter { it.mark is Mark.Letter }
        return evenly(letters, minOf(letters.size, (height / metrics.letter).toInt().coerceAtLeast(0)))
    }

    /** The entry at [y] from the first one's top, or the nearest past either end. */
    fun at(entries: List<Entry>, y: Float, metrics: Metrics): Entry? {
        var bottom = 0f
        return entries.firstOrNull {
            bottom += metrics.height(it)
            y < bottom
        } ?: entries.lastOrNull()
    }

    /** [count] of [items], spread evenly from the first. */
    private fun <T> evenly(items: List<T>, count: Int): List<T> =
        if (count >= items.size) items else List(count) { items[it * items.size / count] }
}
