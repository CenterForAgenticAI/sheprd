package org.sheprd.remote.ui.workspaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.RelayRecord
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState

class EmptyMachineStatusTests {
    private fun pc(
        device: String,
        origins: List<String> = listOf("https://10.0.0.2:7443"),
        relay: RelayRecord? = null,
        tags: List<String> = emptyList(),
    ): Computer = Computer(
        device = device,
        name = device,
        origins = origins,
        fingerprint = Fingerprint.parse("aa".repeat(32))!!,
        tags = tags,
        relay = relay,
    )

    private val cloud = pc(
        "do-vm",
        origins = emptyList(),
        relay = RelayRecord(route = "r", identity = "i", relays = listOf("https://203-0-113-10.sslip.io")),
    )

    @Test
    fun anOnlineComputerOffersANewWorkspace() {
        val status = EmptyMachineStatus.of(MachineState(cloud, status = MachineLinkState.ONLINE))
        assertEquals("No workspaces yet", status.title)
        assertEquals(EmptyMachineAction.NEW_WORKSPACE, status.action)
    }

    @Test
    fun anUnreachableComputerOpensItsDetailsWithItsDiagnostic() {
        val status = EmptyMachineStatus.of(
            MachineState(cloud, status = MachineLinkState.OFFLINE, diagnostic = "Relay refused the route"),
        )
        assertEquals("Offline", status.title)
        assertEquals("Relay refused the route", status.subtitle)
        assertEquals(EmptyMachineAction.OPEN_DETAILS, status.action)

        val connecting = EmptyMachineStatus.of(MachineState(cloud))
        assertEquals("Connecting…", connecting.title)
        assertEquals("Tap for connection details", connecting.subtitle)
    }

    @Test
    fun relayOnlyAndVouchedComputersAreServers() {
        assertTrue(cloud.isServer)
        assertTrue(pc("ssh-host").copy(via = "bb".repeat(32)).isServer)
        assertFalse(pc("laptop").isServer)
    }

    @Test
    fun allChipCannotCollideWithDesktopTags() {
        val keys = listOf(null, "tag-all", "all", "tag:all").map(::tagChipKey)
        assertEquals(keys.size, keys.distinct().size)
    }

    @Test
    fun aTagThatHidesANewComputerIsDropped() {
        val laptop = MachineState(pc("laptop", tags = listOf("home")))
        val before = setOf("laptop")

        assertFalse(tagHidesNewComputer("home", before, listOf(laptop)))
        assertTrue(tagHidesNewComputer("home", before, listOf(laptop, MachineState(cloud))))
        assertFalse(tagHidesNewComputer(null, before, listOf(laptop, MachineState(cloud))))
        val taggedCloud = MachineState(cloud.copy(tags = listOf("home")))
        assertFalse(tagHidesNewComputer("home", before, listOf(laptop, taggedCloud)))
    }
}
