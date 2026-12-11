package org.sheprd.remote.ui.chat

import org.sheprd.model.AgentRoute
import org.sheprd.model.ScreenLink
import org.sheprd.remote.data.MachineState

/** Where a [ScreenLink] tapped in a chat leads: a screen to open, or why there is none. */
internal sealed interface ChatLinkOpening {
    data class Opens(val route: AgentRoute) : ChatLinkOpening
    data class Refused(val message: String) : ChatLinkOpening

    companion object {
        /** [link] as tapped in a chat on [device]. */
        fun of(link: ScreenLink, device: String, machines: List<MachineState>): ChatLinkOpening {
            val computer = link.computer(device, machines.map { it.computer })
                ?: return Refused("That is on a computer this phone is not paired with.")
            val home = machines.firstOrNull { it.computer.device == computer.device }?.home
                ?: return Refused("${computer.name} is not connected yet.")
            return AgentRoute.of(link.screen, computer.device, home)?.let(::Opens)
                ?: Refused("That is no longer on ${computer.name}.")
        }
    }
}
