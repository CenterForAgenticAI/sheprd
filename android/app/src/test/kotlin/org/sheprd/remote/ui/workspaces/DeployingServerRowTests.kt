package org.sheprd.remote.ui.workspaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.deploy.ServerDeployStep
import org.sheprd.remote.deploy.DeployTarget
import org.sheprd.remote.deploy.ServerDeployUiState

class DeployingServerRowTests {
    private val target = DeployTarget(name = "sheprd-nyc3-test", region = "nyc3", sizeSlug = "c-8")

    @Test
    fun listsServerFromTheFirstStep() {
        val ui = ServerDeployUiState(
            activeStep = ServerDeployStep.CreatingDroplet,
            elapsedSeconds = 3,
            target = target,
        )

        assertTrue(ui.showsInWorkspaces)
        val row = DeployingServerRow.from(ui)!!
        assertEquals("sheprd-nyc3-test", row.name)
        assertEquals("nyc3 · c-8", row.detail)
        assertEquals(ServerDeployStep.CreatingDroplet.title, row.title)
        assertEquals("DigitalOcean · Tap for live progress", row.subtitle)
        assertEquals("3s", row.elapsed)
        assertFalse(row.failed)
    }

    @Test
    fun showsTheServerAddressOnceItBoots() {
        val ui = ServerDeployUiState(
            activeStep = ServerDeployStep.BootingAndInstalling("203.0.113.10", "https://203-0-113-10.sslip.io"),
            target = target,
        )

        assertEquals("IP 203.0.113.10 · Tap for live progress", DeployingServerRow.from(ui)!!.subtitle)
    }

    @Test
    fun keepsAFailedDeployUntilDismissed() {
        val ui = ServerDeployUiState(target = target, failure = "Droplet limit reached")

        assertTrue(ui.showsInWorkspaces)
        val row = DeployingServerRow.from(ui)!!
        assertTrue(row.failed)
        assertEquals("Server setup failed", row.title)
        assertEquals("Droplet limit reached", row.subtitle)
        assertNull(row.progress)
        assertNull(row.elapsed)
    }

    @Test
    fun listsNothingWithoutADeploy() {
        assertFalse(ServerDeployUiState().showsInWorkspaces)
        assertNull(DeployingServerRow.from(ServerDeployUiState()))
        // A finished deploy clears its target; the paired computer takes over.
        assertNull(DeployingServerRow.from(ServerDeployUiState(completedServerName = "box")))
    }
}
