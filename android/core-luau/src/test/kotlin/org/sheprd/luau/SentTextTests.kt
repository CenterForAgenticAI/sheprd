package org.sheprd.luau

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The desktop's own cases (`crates/sheprd-gpui/src/chat/widgets/luau/tests.rs`), and its JSON. */
class SentTextTests {
    private fun data(json: String) = sentText("", Json.parseToJsonElement(json)).lines()[2]

    @Test
    fun aResultReadsAsOnTheDesktop() {
        assertEquals("The component sent a result: \"Picked B\"", sentText("Picked B", null))
        assertEquals(
            "The component sent a result: \"Big\"\n(Its data, over 8 KB as JSON, was left out.)",
            sentText("Big", JsonPrimitive("x".repeat(8 * 1024))),
        )
        assertEquals("The component sent a result: \"Line break [2J\"", sentText("Line\nbreak\u001b[2J", null))
        assertEquals("The component sent a result\n````json\n\"```\"\n````", sentText("", JsonPrimitive("```")))
        assertEquals(
            "The component sent a result: \"Merge 2\"\n```json\n{\"how\":\"Merge\",\"list\":[1,2]}\n```",
            sentText("Merge 2", Json.parseToJsonElement("""{"list":[1,2],"how":"Merge"}""")),
        )
    }

    @Test
    fun theLimitCountsBytes() {
        // Two quotes, then two bytes each.
        assertTrue("left out" !in sentText("", JsonPrimitive("é".repeat(4095))))
        assertTrue("left out" in sentText("", JsonPrimitive("é".repeat(4096))))
    }

    @Test
    fun numbersAndKeysAreWrittenAsTheDesktopWritesThem() {
        assertEquals("[4,-3,1.5,0.1,0.00001,1e-7,1e21]", data("[4,-3,1.5,0.1,0.00001,1e-7,1e21]"))
        assertEquals("[1.2345e-7,1.2345e300,-2.5e20]", data("[1.2345e-7,1.2345e300,-2.5e20]"))
        assertEquals("{\"B\":1,\"a\":2,\"é\":3}", data("""{"é":3,"a":2,"B":1}"""))
    }

    @Test
    fun marksThatReorderTextAreLeftOut() {
        assertEquals("\"ab\"", data("\"a\\u202eb\""))
        assertEquals("The component sent a result: \"a b\"", sentText(" a\u2028\u202e b ", null))
    }

    @Test
    fun aLongLineIsCutBetweenCharacters() {
        assertEquals("ab…", oneLine("abcd", 3))
        assertEquals("a".repeat(300), oneLine("a".repeat(300), 300))
        assertEquals("👩‍💻👩‍💻…", oneLine("👩‍💻".repeat(4), 3))
    }
}
