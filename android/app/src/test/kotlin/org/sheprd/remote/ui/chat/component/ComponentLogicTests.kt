package org.sheprd.remote.ui.chat.component

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.luau.Node
import org.sheprd.luau.Point
import org.sheprd.luau.Tone

class ComponentLogicTests {
    @Test
    fun lateEchoesLeaveWhatIsTyped() {
        val field = Field("")
        field.change("a")
        field.change("ab")
        field.change("abc")
        field.drew("a")
        assertEquals("abc", field.value)
        field.drew("abc")
        assertEquals("abc", field.value)
    }

    @Test
    fun aValueTheComponentChoseReplacesWhatIsTyped() {
        val field = Field("")
        field.change("abc")
        field.drew("ABC")
        assertEquals("ABC", field.value)
        // Its old echoes are forgotten, so it may choose the typed value too.
        field.drew("abc")
        assertEquals("abc", field.value)
    }

    @Test
    fun clearingAFieldAfterSendingIsTheComponentsChoice() {
        val field = Field("")
        field.change("note")
        field.drew("note")
        field.drew("")
        assertEquals("", field.value)
    }

    @Test
    fun columnsShareWhatTheirFloorsLeave() {
        val columns = listOf(ColumnRoom(50, 50, 0.5f), ColumnRoom(80, 300, 2f), ColumnRoom(60, 60, 1f))
        assertEquals(listOf(50, 190, 60), columnWidths(columns, room = 300, comfort = 120))
    }

    @Test
    fun columnsFillARoomierTable() {
        val columns = listOf(ColumnRoom(50, 50, 1f), ColumnRoom(50, 50, 3f))
        assertEquals(listOf(75, 125), columnWidths(columns, room = 200, comfort = 120))
    }

    @Test
    fun columnsWithoutRoomScrollAndNoneBreaks() {
        val columns = List(8) { ColumnRoom(60, 60, 1f) } + ColumnRoom(70, 400, 1f)
        assertEquals(List(8) { 60 } + 120, columnWidths(columns, room = 300, comfort = 120))
    }

    @Test
    fun longWordsBreakAfterTheirJoints() {
        assertEquals("assigned-​to-​me", breakable("assigned-to-me"))
        assertEquals("src/​main_​file", breakable("src/main_file"))
        assertEquals("- 4 --flag", breakable("- 4 --flag"))
    }

    @Test
    fun aFieldKeepsOneBoundedLine() {
        assertEquals("ab", bounded("a\nb‮"))
        assertEquals("👩‍💻", bounded("👩‍💻"))
        assertEquals(2048, bounded("x".repeat(5000)).length)
        // An emoji is kept whole or left out.
        assertEquals(512, bounded("🦊".repeat(600)).codePoints().count().toInt())
    }

    @Test
    fun slidersStepWithoutRoundingNoise() {
        val slider = Node.Slider(id = "x", value = 0.0, min = 0.0, max = 1.0, step = 0.05)
        var value = 0.0
        repeat(7) { value = snap(value + slider.step, slider) }
        assertEquals(0.35, value, 0.0)
        assertEquals(1.0, snap(7.0, slider), 0.0)
        assertEquals(0.0, snap(-7.0, slider), 0.0)
    }

    @Test
    fun valuesAreWrittenWithTheirUnit() {
        fun point(value: Double) = Point("a", value, Tone.ACCENT)
        assertEquals("11.5 min", written(point(11.5), "min"))
        assertEquals("82%", written(point(82.0), "%"))
        assertEquals("0.33", written(point(1.0 / 3), null))
        assertEquals("1000000", written(point(1e6), null))
    }

    @Test
    fun aResultJoinsTheDraft() {
        assertEquals("result", withResult(" ", "result"))
        assertEquals("draft\n\nresult", withResult("draft", "result"))
    }

    @Test
    fun iconsWithoutACounterpartAreNull() {
        assertNotNull(componentIcon("pull-request"))
        assertNull(componentIcon("no-such-icon"))
    }
}
