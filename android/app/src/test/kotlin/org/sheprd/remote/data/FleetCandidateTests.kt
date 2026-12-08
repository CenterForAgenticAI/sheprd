package org.sheprd.remote.data

import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint

class FleetCandidateTests {
    private fun pc(device: String, name: String, hexByte: String, via: String? = null): Computer =
        Computer(
            device = device,
            name = name,
            origins = listOf("https://10.0.0.2:7443"),
            fingerprint = Fingerprint.parse(hexByte.repeat(32))!!,
            via = via,
        )

    @Test
    fun `cold start includes fleet-linked computers even before fleet view is loaded`() {
        val introducer = pc("direct-m4max", "m4max", "aa", via = null)
        val linkedStudio = pc("fleet-0123456789abcdef", "studio", "bb", via = introducer.fingerprint.hex)
        val unrelatedVouched = pc("vouched-host", "devbox", "cc", via = introducer.fingerprint.hex)
        val unrelatedDirect = pc("direct-other", "other", "dd", via = null)

        val candidates = FleetMembershipCoordinator.selectSyncCandidates(
            computers = listOf(unrelatedDirect, linkedStudio, unrelatedVouched, introducer),
            fleetId = "11".repeat(32),
            throughDevice = introducer.device,
            knownHostIds = emptySet(),
            fleetsByDevice = emptyMap(),
        )

        assertEquals(listOf("direct-m4max", "fleet-0123456789abcdef"), candidates.map { it.device })
    }

    @Test
    fun `throughDevice is always ordered first`() {
        val fleetId = "11".repeat(32)
        val first = pc("direct-1", "m4max", "aa")
        val second = pc("direct-2", "studio", "bb")

        val candidates = FleetMembershipCoordinator.selectSyncCandidates(
            computers = listOf(first, second),
            fleetId = fleetId,
            throughDevice = second.device,
            knownHostIds = setOf(first.fingerprint.hex.lowercase(), second.fingerprint.hex.lowercase()),
            fleetsByDevice = mapOf(first.device to fleetId, second.device to fleetId),
        )

        assertEquals(listOf("direct-2", "direct-1"), candidates.map { it.device })
    }
}
