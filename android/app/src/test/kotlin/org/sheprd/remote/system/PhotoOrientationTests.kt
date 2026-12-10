package org.sheprd.remote.system

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PhotoOrientationTests {
    /** Where a point right of and below the centre of the stored photo lands, with y pointing down. */
    private fun land(orientation: Int, x: Int, y: Int): Pair<Int, Int> {
        val turn = photoTurn(orientation) ?: return x to y
        val (turnedX, turnedY) = when (turn.degrees) {
            0 -> x to y
            90 -> -y to x
            180 -> -x to -y
            270 -> y to -x
            else -> error("not a quarter turn")
        }
        return (if (turn.mirrored) -turnedX else turnedX) to turnedY
    }

    @Test
    fun `every EXIF orientation is drawn upright`() {
        val expected = mapOf(
            1 to (2 to 1), 2 to (-2 to 1), 3 to (-2 to -1), 4 to (2 to -1),
            5 to (1 to 2), 6 to (-1 to 2), 7 to (-1 to -2), 8 to (1 to -2),
        )
        for ((orientation, point) in expected) {
            assertEquals("orientation $orientation", point, land(orientation, 2, 1))
        }
    }

    @Test
    fun `a photo naming no orientation is left alone`() {
        assertNull(photoTurn(0))
        assertNull(photoTurn(1))
        assertNull(photoTurn(99))
    }
}
