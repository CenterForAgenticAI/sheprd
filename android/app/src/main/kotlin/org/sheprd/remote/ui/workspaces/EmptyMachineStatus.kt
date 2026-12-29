package org.sheprd.remote.ui.workspaces

import org.sheprd.model.Computer
import org.sheprd.model.ComputerTags
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState

/** What tapping an empty computer's status row opens. */
internal enum class EmptyMachineAction {
    NEW_WORKSPACE,
    OPEN_DETAILS,
}

/**
 * The row under a computer with no workspaces yet, such as a server that just
 * deployed: what state it is in, and what a tap does about it.
 */
internal data class EmptyMachineStatus(
    val title: String,
    val subtitle: String,
    val action: EmptyMachineAction,
) {
    companion object {
        fun of(machine: MachineState): EmptyMachineStatus {
            val details = machine.diagnostic ?: "Tap for connection details"
            return when (machine.presentedStatus) {
                MachineLinkState.ONLINE -> EmptyMachineStatus(
                    title = "No workspaces yet",
                    subtitle = "Tap to open a chat or terminal",
                    action = EmptyMachineAction.NEW_WORKSPACE,
                )
                MachineLinkState.CONNECTING ->
                    EmptyMachineStatus("Connecting…", details, EmptyMachineAction.OPEN_DETAILS)
                MachineLinkState.OFFLINE ->
                    EmptyMachineStatus("Offline", details, EmptyMachineAction.OPEN_DETAILS)
                MachineLinkState.REVOKED ->
                    EmptyMachineStatus("Unpaired", "Tap for details", EmptyMachineAction.OPEN_DETAILS)
                MachineLinkState.OUTDATED ->
                    EmptyMachineStatus("Needs a newer Sheprd", "Tap for details", EmptyMachineAction.OPEN_DETAILS)
            }
        }
    }
}

/** Whether this is a server reached through another computer or only a relay, like a cloud VM. */
internal val Computer.isServer: Boolean
    get() = via != null || (origins.isEmpty() && relay != null)

/**
 * Whether the tag filter [tag] hides a computer missing from [before], such as
 * a server that just finished deploying, so Workspaces should drop the filter.
 */
internal fun tagHidesNewComputer(tag: String?, before: Set<String>, machines: List<MachineState>): Boolean =
    tag != null && machines.any { it.computer.device !in before && !ComputerTags.matches(it.computer.tags, tag) }

/** The All chip must never share a Compose key with a tag from a computer. */
internal fun tagChipKey(tag: String?): String = if (tag == null) "tag-all" else "tag:$tag"
