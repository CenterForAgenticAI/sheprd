package org.sheprd.remote.vault

import org.sheprd.vault.VaultDeliverItem
import org.sheprd.vault.VaultDeliverReceipt
import org.sheprd.vault.VaultRequest

/** The vault routes of one paired computer's daemon, free of android.* so the card's model runs in plain JUnit. */
interface VaultDaemon {
    /** Pending secret requests on computer [device]. */
    suspend fun requests(device: String): List<VaultRequest>

    /** Delivers [items] to computer [device]; one receipt per item, in order. */
    suspend fun deliver(device: String, items: List<VaultDeliverItem>): List<VaultDeliverReceipt>
}

/** Why a vault call to a computer failed. Messages never hold a value. */
sealed class VaultDaemonException(message: String, cause: Throwable? = null) : Exception(message, cause) {
    /** The computer's daemon has no vault routes (HTTP 404): it predates them. */
    class Unsupported : VaultDaemonException("This computer has no vault routes")

    /** The computer could not be reached. */
    class Offline(cause: Throwable? = null) : VaultDaemonException("The computer is offline", cause)

    /** It answered with an error, or an answer the phone could not read. */
    class Failed(message: String, cause: Throwable? = null) : VaultDaemonException(message, cause)
}
