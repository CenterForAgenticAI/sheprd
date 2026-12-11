package org.sheprd.remote.data

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.sheprd.model.AskAgent
import org.sheprd.model.DemoData
import org.sheprd.model.NewOptions
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.RecentWorkspace

/**
 * Starts the agent chat that looks for what a search missed ([AskAgent]). It outlives the screen
 * that asked, so leaving the search does not lose a chat its computer is already making.
 */
class AgentFinder(
    private val scope: CoroutineScope,
    private val options: suspend (device: String) -> Result<NewOptions>,
    /** The agent the New Workspace form would start with. */
    private val agent: (NewOptions) -> String,
    /** False when the computer is too old for background creation. */
    private val start: suspend (device: String, request: NewWorkspaceRequest, origin: String) -> Result<Boolean>,
    /** Makes it while the caller waits, for such a computer. */
    private val create: suspend (device: String, request: NewWorkspaceRequest, origin: String) -> Result<Unit>,
) {
    /** The search being handed to a computer, or, with an [error], the last one that was not. */
    data class Attempt(val query: String, val error: String? = null)

    private val _attempt = MutableStateFlow<Attempt?>(null)
    val attempt: StateFlow<Attempt?> = _attempt.asStateFlow()

    /** Asks an agent on [device] to look for [query]; nothing while another search is being handed over. */
    fun ask(query: String, device: String, origin: String, places: () -> String) {
        val asked = Attempt(query.trim())
        synchronized(this) {
            if (_attempt.value?.let { it.error == null } == true) return
            _attempt.value = asked
        }
        scope.launch {
            val error = try {
                send(asked.query, device, origin, places)
                null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                e.message ?: "The agent could not be started."
            }
            _attempt.value = error?.let { asked.copy(error = it) }
        }
    }

    private suspend fun send(query: String, device: String, origin: String, places: () -> String) {
        val offered = options(device).getOrThrow()
        val home = offered.home?.takeIf { it.isNotBlank() }
            ?: error("This computer's Sheprd is too old to ask an agent. Update it and try again.")
        val request = AskAgent.request(query, home, agent(offered), places())
        if (!start(device, request, origin).getOrThrow()) create(device, request, origin).getOrThrow()
    }

    /** What the search for a query shows of its finder chat. */
    data class Status(val starting: Boolean = false, val error: String? = null)

    companion object {
        /**
         * The computer to ask from: the one the list is [filtered] to, else the one the last
         * workspace was made on, else the first; null when none is connected.
         */
        fun computer(filtered: String?, recent: RecentWorkspace.Made?, machines: List<MachineState>): String? {
            val connected = machines.map { it.takeIf { m -> m.status == MachineLinkState.ONLINE }?.computer?.device }
                .filterNotNull()
                .filterNot(DemoData::owns)
            return listOf(filtered, recent?.device).firstOrNull { it != null && it in connected } ?: connected.firstOrNull()
        }

        /** Where the chat for [query] stands: being handed over, being made by its computer, or why it failed. */
        fun status(query: String, attempt: Attempt?, creations: List<PendingCreation>): Status {
            if (attempt != null && attempt.error == null) return Status(starting = true)
            val prompt = AskAgent.prompt(query)
            val made = creations.lastOrNull { it.request.find != null && it.request.prompt == prompt }
            return when (val outcome = made?.outcome) {
                is CreationOutcome.Failed -> Status(error = outcome.message)
                // Made, and about to open by itself unless it is offered in its toast instead.
                is CreationOutcome.Ready -> Status(starting = !made.offered)
                null -> if (made != null) Status(starting = true) else Status(error = attempt?.takeIf { it.query == query.trim() }?.error)
            }
        }
    }
}
