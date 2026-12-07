package org.sheprd.remote.ui.components

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.fleetlog.FleetApiHost
import org.sheprd.fleetlog.FleetStatus

class FleetOfferCardTests {
    @Test
    fun `hidden in demo mode or when dismissed`() {
        val joinable = FleetStatus(joinableDevice = "dev-1", joinableName = "m4max")
        assertTrue(joinable.shouldShowOfferCard(demoMode = false))
        assertFalse(joinable.shouldShowOfferCard(demoMode = true))
        assertFalse(joinable.copy(offerDismissed = true).shouldShowOfferCard(demoMode = false))
    }

    @Test
    fun `shown while pending approval`() {
        val pending = FleetStatus(pending = true, throughName = "m4max")
        assertTrue(pending.shouldShowOfferCard(demoMode = false))
    }

    @Test
    fun `shown when admitted with unlinked offers and hidden once all hosts are added`() {
        val offer = FleetApiHost(id = "a".repeat(64), name = "studio", kind = "member")
        val withOffers = FleetStatus(admitted = true, offers = listOf(offer))
        assertTrue(withOffers.shouldShowOfferCard(demoMode = false))

        val allAdded = FleetStatus(admitted = true, offers = emptyList())
        assertFalse(allAdded.shouldShowOfferCard(demoMode = false))
    }

    @Test
    fun `hidden when no fleet is detected`() {
        assertFalse(FleetStatus().shouldShowOfferCard(demoMode = false))
    }
}
