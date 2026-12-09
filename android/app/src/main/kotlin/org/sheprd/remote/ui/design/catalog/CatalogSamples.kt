package org.sheprd.remote.ui.design.catalog

import org.sheprd.model.ChatItem
import org.sheprd.model.Computer
import org.sheprd.model.DemoData
import org.sheprd.model.Home
import org.sheprd.model.TranscriptStatus

/**
 * The made-up computers, workspaces and chats the catalog draws: the demo's
 * own (`DemoData`), plus one synthesized row for every state so each
 * component shows every case.
 */
internal object CatalogSamples {
    val studio: Computer get() = DemoData.studio
    val laptop: Computer get() = DemoData.laptop

    /** Statuses in the order lists rank them: needs you first. */
    val statuses: List<Home.AgentStatus> = listOf(
        Home.AgentStatus.BLOCKED,
        Home.AgentStatus.WORKING,
        Home.AgentStatus.DONE,
        Home.AgentStatus.IDLE,
        Home.AgentStatus.UNKNOWN,
    )

    /** The demo's chats on every computer, as Home lists them. */
    fun demoChats(nowMs: Long = System.currentTimeMillis()): List<ChatItem> =
        DemoData.computers.flatMap { computer ->
            val home = DemoData.home(computer.device, nowMs) ?: return@flatMap emptyList()
            home.workspaces.flatMap { ws -> ws.chats.map { ChatItem(computer, ws, it) } }
        }

    /** A demo chat asking a question, for the needs-you card. */
    fun askingChat(nowMs: Long = System.currentTimeMillis()): ChatItem? = demoChats(nowMs).firstOrNull { it.question != null }

    fun workspace(
        label: String,
        status: Home.AgentStatus,
        tone: Home.PullRequest.Tone? = null,
        labels: List<String>? = null,
        uncommitted: Boolean = false,
    ): Home.Workspace = Home.Workspace(
        id = "catalog-$label",
        label = label,
        labels = labels,
        branch = label,
        cwd = "/src/sheprd",
        pullRequest = tone?.let { Home.PullRequest(number = 400L + it.ordinal, url = "", tone = it) },
        uncommitted = uncommitted,
        chats = listOf(Home.ChatRow(pane = "p-$label", tab = "t-$label", title = label, agent = "claude", status = status)),
    )

    /** One chat per row state: needs you, working, done, idle with a summary, and read. */
    fun stateRows(nowMs: Long = System.currentTimeMillis()): List<ChatItem> = listOf(
        row("Approve migration plan", "Run the schema migration on staging first?", Home.AgentStatus.BLOCKED, unread = true, tone = Home.PullRequest.Tone.WAITING, nowMs = nowMs),
        row("Fix relay retry", "Running cargo nextest on sheprd-relay…", Home.AgentStatus.WORKING, labels = listOf("relay"), working = nowMs - 252_000L, nowMs = nowMs),
        row("Widget refresh", "Pushed fix/widget-refresh and opened the pull request.", Home.AgentStatus.DONE, unread = true, tone = Home.PullRequest.Tone.READY, computer = laptop, nowMs = nowMs),
        row("Docs pass", "Updated the README sections.", Home.AgentStatus.IDLE, summary = "Rewrote the pairing guide and fixed two links.", nowMs = nowMs),
        row("Explore tokens", "Read the design tokens file.", Home.AgentStatus.UNKNOWN, tone = Home.PullRequest.Tone.MERGED, nowMs = nowMs),
    )

    private fun row(
        title: String,
        last: String,
        status: Home.AgentStatus,
        nowMs: Long,
        unread: Boolean = false,
        tone: Home.PullRequest.Tone? = null,
        labels: List<String>? = null,
        working: Long? = null,
        summary: String? = null,
        computer: Computer = studio,
    ): ChatItem {
        val chat = Home.ChatRow(
            pane = "p-$title",
            tab = "t-$title",
            title = title,
            labels = labels,
            agent = "claude",
            status = status,
            unread = unread,
            summary = Home.Summary(
                connected = true,
                status = if (working != null) TranscriptStatus.Working else TranscriptStatus.Idle,
                lastText = last,
                rowSummary = summary?.let { Home.RowSummary.Ready(it) },
                turnStartedMs = working,
                lastTurnEndedMs = if (working == null) nowMs - 12 * 60_000L else null,
            ),
        )
        val ws = workspace(title.lowercase().replace(' ', '-'), status, tone).copy(chats = listOf(chat))
        return ChatItem(computer, ws, chat)
    }
}
