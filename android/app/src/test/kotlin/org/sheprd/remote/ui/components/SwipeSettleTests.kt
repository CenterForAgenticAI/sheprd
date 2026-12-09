package org.sheprd.remote.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.remote.ui.components.SwipeSettle.Outcome

class SwipeSettleTests {
    private val leading = 200f
    private val trailing = 100f
    private val row = 1000f

    private fun settle(offset: Float, velocity: Float = 0f, lead: Float = leading, trail: Float = trailing) =
        SwipeSettle.outcome(offset, velocity, lead, trail, row)

    @Test
    fun `a short pull snaps back and past half the buttons opens them`() {
        assertEquals(Outcome.Closed, settle(60f))
        assertEquals(Outcome.OpenLeading, settle(120f))
        assertEquals(Outcome.Closed, settle(-40f))
        assertEquals(Outcome.OpenTrailing, settle(-60f))
    }

    @Test
    fun `a fling decides the side whatever the distance`() {
        assertEquals(Outcome.OpenLeading, settle(20f, velocity = 2000f))
        assertEquals(Outcome.Closed, settle(180f, velocity = -2000f))
        assertEquals(Outcome.OpenTrailing, settle(-10f, velocity = -2000f))
        assertEquals(Outcome.Closed, settle(-90f, velocity = 2000f))
    }

    @Test
    fun `a pull most of the row's width fires the edge action`() {
        assertEquals(Outcome.FireLeading, settle(650f))
        assertEquals(Outcome.FireTrailing, settle(-650f))
    }

    @Test
    fun `a side without buttons never opens or fires`() {
        assertEquals(Outcome.Closed, settle(650f, lead = 0f))
        assertEquals(Outcome.Closed, settle(-650f, trail = 0f))
        assertEquals(0f, SwipeSettle.clamp(300f, 0f, trailing, row), 0.001f)
        assertEquals(0f, SwipeSettle.clamp(-300f, leading, 0f, row), 0.001f)
        assertEquals(row, SwipeSettle.clamp(5000f, leading, trailing, row), 0.001f)
    }
}
