package org.sheprd.remote.ui.navigation

import org.junit.Assert.assertEquals
import org.junit.Test

class PushMotionTests {
    @Test
    fun `a deeper screen pushes forward and a shallower one pops back`() {
        assertEquals(PushDirection.FORWARD, PushMotion.direction(fromDepth = 0, toDepth = 1))
        assertEquals(PushDirection.BACK, PushMotion.direction(fromDepth = 2, toDepth = 1))
    }

    @Test
    fun `a screen that left the stack counts as deepest, so its pop goes back`() {
        assertEquals(PushDirection.BACK, PushMotion.direction(fromDepth = null, toDepth = 3))
    }

    @Test
    fun `swapping screens at one depth, as a tab switch does, has no push motion`() {
        assertEquals(PushDirection.NONE, PushMotion.direction(fromDepth = 0, toDepth = 0))
    }
}
