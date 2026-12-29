package org.sheprd.remote.ui.account

import org.sheprd.model.PaneKey
import org.sheprd.model.ProviderAccounts
import org.sheprd.model.ProviderReading
import org.sheprd.model.nested
import org.sheprd.model.ProviderUsage
import org.sheprd.model.UsageWindow
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.GitHubLeaseInfo
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.design.AccountLink
import org.sheprd.remote.ui.design.AccountPerson
import org.sheprd.remote.ui.settings.SettingsFormatting

/**
 * How the paired computers are doing together: one that needs a look outweighs the
 * others. One merely offline, asleep or carried away, needs no look; it grays the dot
 * only when no computer is reachable.
 */
internal fun accountLink(machines: List<MachineState>): AccountLink {
    val links = machines.map { it.presentedStatus }
    return when {
        links.any { it == MachineLinkState.REVOKED || it == MachineLinkState.OUTDATED } -> AccountLink.ATTENTION
        links.any { it == MachineLinkState.CONNECTING } -> AccountLink.CONNECTING
        links.isEmpty() || links.any { it == MachineLinkState.ONLINE } -> AccountLink.CONNECTED
        else -> AccountLink.OFFLINE
    }
}

/**
 * What the avatar's exclamation mark is about, counted by reason:
 * "1 unpaired · 2 need an update". Null when no computer needs a look; one merely offline does not.
 */
internal fun troubleLine(machines: List<MachineState>): String? {
    val counts = machines.groupingBy { it.presentedStatus }.eachCount()
    fun count(status: MachineLinkState) = counts[status] ?: 0
    val update = count(MachineLinkState.OUTDATED)
    val parts = listOfNotNull(
        count(MachineLinkState.REVOKED).takeIf { it > 0 }?.let { "$it unpaired" },
        update.takeIf { it > 0 }?.let { "$it ${if (it == 1) "needs" else "need"} an update" },
    )
    return parts.takeIf { it.isNotEmpty() }?.joinToString(" · ")
}

/** A computer's line in the account sheet: its agents while it is reachable, else what is wrong with it. */
internal fun computerLine(machine: MachineState): String {
    val status = machine.presentedStatus
    if (status != MachineLinkState.ONLINE) return SettingsFormatting.machineStatusLabel(status)
    val cpu = machine.home?.load?.let { " · ${it.cpu}% CPU" }.orEmpty()
    val waiting = machine.home?.waiting ?: 0
    val working = machine.home?.working ?: 0
    return when {
        waiting > 0 -> "$waiting waiting$cpu"
        working > 0 -> "$working working$cpu"
        else -> "Idle$cpu"
    }
}

/** Every account with a plan limit, the closest to running out first, an account on several computers counted once. */
internal fun tightestAccounts(snapshots: List<ProviderUsage>, nowMs: Long): List<ProviderReading> =
    ProviderAccounts.merge(snapshots)
        .map { it.reading }
        .filter { it.tightestWindow != null }
        .sortedByDescending { it.urgency(nowMs) }

/** GitHub's login rules, with the suffix of a managed account. */
private val gitHubLogin = Regex("[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})(?:_[A-Za-z0-9]+)?")

/**
 * Who the GitHub account in use belongs to: the one signed in on this phone, else
 * the one a computer lent, else one a computer offers to lend. Null with no GitHub
 * connection, and without a login while a connection has not named its account.
 * Only github.com serves pictures to anyone, so an account elsewhere has none.
 */
internal fun accountPerson(settings: UserSettings, machines: List<MachineState>, lease: GitHubLeaseInfo?): AccountPerson? {
    val host = settings.githubHost.ifBlank { "github.com" }
    val signedIn = settings.githubToken.isNotBlank()
    val lent = lease?.takeIf { it.host.equals(host, ignoreCase = true) }
    val offered = machines.flatMap { it.home?.githubHosts.orEmpty() }.filter { it.host.equals(host, ignoreCase = true) }
    if (!signedIn && lent == null && offered.isEmpty()) return null
    val login = (listOf(settings.githubLogin.takeIf { signedIn }, lent?.login) + offered.map { it.login })
        .firstOrNull { !it.isNullOrBlank() }
    val pictured = login != null && host.equals("github.com", ignoreCase = true) && gitHubLogin.matches(login)
    return AccountPerson(login, photo = if (pictured) "https://github.com/$login.png?size=192" else null)
}

/** Where a plan limit stands: "62% used · resets in 2h 18m". */
internal fun usageLine(window: UsageWindow, nowMs: Long): String {
    val reset = window.resetsInSeconds(nowMs)?.takeIf { it > 0 }?.let { " · resets in ${UsageWindow.countdown(it)}" }.orEmpty()
    return "${window.percentUsed}% used$reset"
}

/** The panes with a reply no one read, by computer. A managed agent replies to its caller, not to the person. */
internal fun unreadPanes(state: FleetUiState): Map<String, List<String>> {
    val keys = state.chatItems.nested().filter { it.unread }.map { it.key } + state.agentTerminals.filter { it.unread }.mapNotNull { item ->
        item.agent?.pane?.let { PaneKey(item.computer.device, it) }
    }
    return keys.distinct().groupBy({ it.device }, { it.pane })
}
