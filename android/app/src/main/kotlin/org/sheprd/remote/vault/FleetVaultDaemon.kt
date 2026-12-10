package org.sheprd.remote.vault

import org.sheprd.model.DemoData
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.net.UnauthorizedDeviceException
import org.sheprd.vault.VaultDeliverItem
import org.sheprd.vault.VaultDeliverReceipt
import org.sheprd.vault.VaultDeliverRequest
import org.sheprd.vault.VaultFormatException
import org.sheprd.vault.VaultRequest
import org.sheprd.vault.VaultWire
import java.io.IOException
import kotlin.coroutines.cancellation.CancellationException

/** [VaultDaemon] over each paired computer's authenticated `/api/v2` session. */
class FleetVaultDaemon(private val fleet: FleetController) : VaultDaemon {
    override suspend fun requests(device: String): List<VaultRequest> =
        call(device) { client, bearer -> client.vaultRequests(bearer).requests }

    override suspend fun deliver(device: String, items: List<VaultDeliverItem>): List<VaultDeliverReceipt> {
        require(items.size <= VaultWire.MAX_ITEMS) { "At most ${VaultWire.MAX_ITEMS} items per delivery" }
        return call(device) { client, bearer -> client.vaultDeliver(VaultDeliverRequest(items), bearer).receipts }
    }

    private suspend fun <T> call(device: String, block: suspend (RemoteClient, String) -> T): T {
        if (DemoData.owns(device)) throw VaultDaemonException.Unsupported()
        val machine = fleet.state.value.machines.firstOrNull { it.computer.device == device }
            ?: throw VaultDaemonException.Failed("This computer is no longer paired.")
        if (machine.status == MachineLinkState.REVOKED) throw VaultDaemonException.Failed("This phone was unpaired on ${machine.computer.name}.")
        val (client, bearer) = try {
            fleet.sessionFor(device)
        } catch (e: UnauthorizedDeviceException) {
            throw VaultDaemonException.Failed("This phone was unpaired on ${machine.computer.name}.", e)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // Every address failed: unreachable, refused, or a pin mismatch, as the computer's page details.
            throw VaultDaemonException.Offline(e)
        }
        return try {
            block(client, bearer)
        } catch (e: RemoteStatusException) {
            if (e.statusCode == 404) throw VaultDaemonException.Unsupported()
            throw VaultDaemonException.Failed(e.message ?: "The computer refused the request (HTTP ${e.statusCode}).", e)
        } catch (e: VaultFormatException) {
            throw VaultDaemonException.Failed("The computer's answer could not be read.", e)
        } catch (e: IOException) {
            throw VaultDaemonException.Offline(e)
        }
    }
}
