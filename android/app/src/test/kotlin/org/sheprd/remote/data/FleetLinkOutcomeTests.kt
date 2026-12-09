package org.sheprd.remote.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FleetLinkOutcomeTests {
    private val a = "aa".repeat(32)
    private val b = "bb".repeat(32)

    @Test
    fun `every requested host linked is not a problem`() {
        assertNull(FleetMembershipCoordinator.linkOutcomeProblem(0, setOf(a, b), setOf(a, b), "m4max"))
    }

    @Test
    fun `a refusal is reported even when the refused keys were discarded`() {
        // Regression: refused links dropped their pending keys, which hid the error and left the card unchanged.
        assertEquals(
            "m4max refused to add 2 computers. Try again, or check Sheprd → Settings → Fleet on m4max.",
            FleetMembershipCoordinator.linkOutcomeProblem(2, setOf(a, b), emptySet(), "m4max"),
        )
    }

    @Test
    fun `a link the fleet has not taken yet is reported`() {
        assertEquals(
            "m4max took the request but has not linked 1 computer yet. Tap Add again in a moment.",
            FleetMembershipCoordinator.linkOutcomeProblem(0, setOf(a, b), setOf(a), "m4max"),
        )
    }

    @Test
    fun `the computer's reasons are shown when it sends them`() {
        assertEquals(
            "m4max refused to add 2 computers: A fleet operation was signed too far in the future.",
            FleetMembershipCoordinator.linkOutcomeProblem(
                refused = 2,
                requested = setOf(a, b),
                linked = emptySet(),
                computerName = "m4max",
                reasons = listOf("a fleet operation was signed too far in the future"),
            ),
        )
    }
}
