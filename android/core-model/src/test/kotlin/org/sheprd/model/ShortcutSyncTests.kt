package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ShortcutSyncTests {
    private val now = 1_000_000L
    private fun list(vararg items: Pair<String, String>, at: Long) =
        TextShortcuts(items.mapIndexed { i, (t, x) -> TextShortcut("id-$i", t, x) }, at)

    @Test
    fun wireUsesTitleAndTextAndReadsLegacyKeys() {
        val json = SheprdJson.encodeToString(TextShortcuts.serializer(), list(";c" to "continue", at = 5))
        assertTrue(json, json.contains("\"title\":\";c\"") && json.contains("\"text\":\"continue\""))
        val legacy = SheprdJson.decodeFromString(
            TextShortcuts.serializer(),
            """{"shortcuts":[{"id":"a","trigger":";c","expansion":"go"}],"updated_ms":3}""",
        )
        assertEquals(TextShortcut("a", ";c", "go"), legacy.shortcuts.single())
        val untitled = SheprdJson.decodeFromString(
            TextShortcuts.serializer(),
            """{"shortcuts":[{"id":"a","text":"go"}],"updated_ms":3}""",
        )
        assertEquals("", untitled.shortcuts.single().trigger)
        assertEquals("go" to null, untitled.expandWithMatch("go"))
    }

    @Test
    fun fetchesNewerCopyAndOffersOlder() {
        val sync = ShortcutSync(list(";a" to "alpha", at = 100))
        assertEquals(listOf<ShortcutSync.Action>(ShortcutSync.Action.Fetch("mac")), sync.home(200, "mac", now))
        val remote = list(";b" to "beta", at = 200)
        assertEquals(emptyList<ShortcutSync.Action>(), sync.fetched(remote, "mac", now))
        assertEquals(remote, sync.local)
        // Same report again: nothing more to do.
        assertEquals(emptyList<ShortcutSync.Action>(), sync.home(200, "mac", now))
        // An older computer is offered the copy kept here.
        assertEquals(listOf<ShortcutSync.Action>(ShortcutSync.Action.Offer(remote, "pc")), sync.home(50, "pc", now))
    }

    @Test
    fun localEditIsOfferedToOnlineComputers() {
        val sync = ShortcutSync(list(";a" to "alpha", at = 100))
        sync.home(100, "mac", now)
        val actions = sync.edit(listOf(TextShortcut("x", ";x", "ex")), now = now)
        val offer = actions.single() as ShortcutSync.Action.Offer
        assertEquals("mac", offer.device)
        assertEquals(now, offer.copy.updatedMs)
        assertEquals(emptyList<ShortcutSync.Action>(), sync.answered(offer.copy, offer.copy, "mac", now))
    }

    @Test
    fun ignoresImplausibleFutureTimes() {
        val sync = ShortcutSync(list(";a" to "alpha", at = 100))
        assertEquals(emptyList<ShortcutSync.Action>(), sync.home(now + ShortcutSync.MAX_AHEAD_MS + 1, "mac", now))
    }

    @Test
    fun boundedDropsUnusableShortcuts() {
        val bounded = TextShortcuts(
            listOf(
                TextShortcut("bad id", "t", "x"),
                TextShortcut("a", "  two\n words ", "keep"),
                TextShortcut("a", "dup", "dup"),
                TextShortcut("b", "blank", "   "),
            ),
            1,
        ).bounded()
        assertEquals(listOf(TextShortcut("a", "two words", "keep")), bounded.shortcuts)
    }
}
