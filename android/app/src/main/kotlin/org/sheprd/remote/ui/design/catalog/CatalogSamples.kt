package org.sheprd.remote.ui.design.catalog

import org.sheprd.model.AgentRole
import org.sheprd.model.ChatItem
import org.sheprd.model.Computer
import org.sheprd.model.DemoData
import org.sheprd.model.Home
import org.sheprd.model.RoleBrief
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

    /** The roles Sheprd ships, as a computer lists them. */
    val roles: List<RoleBrief> = listOf(
        RoleBrief("builder", "Builder", "hammer", "orange", "You are the builder: you turn what is asked into working, tested code."),
        RoleBrief("reviewer", "Reviewer", "eye", "blue", "You are the reviewer: you find what is wrong with a change before it ships.", modes = listOf("read-only")),
        RoleBrief("security-auditor", "Security auditor", "shield", "teal", "You are the security auditor: you look for ways this code could be abused, so that they can be fixed.", modes = listOf("read-only")),
        RoleBrief("planner", "Planner", "map", "purple", "You are the planner: you work out how something should be done before anyone builds it.", modes = listOf("plan")),
        RoleBrief("debugger", "Debugger", "bug", "pink", "You are the debugger: you find out why something fails, then fix the cause."),
    )
    val auditor: AgentRole = roles[2].role

    /** Rows of agents acting in a role. */
    fun roleRows(nowMs: Long = System.currentTimeMillis()): List<ChatItem> = listOf(
        row("Rate limits for login", "Reading the login handler…", Home.AgentStatus.WORKING, working = nowMs - 62_000L, nowMs = nowMs) to roles[2],
        row("Move to the new router", "Three steps, each on its own branch.", Home.AgentStatus.IDLE, unread = true, nowMs = nowMs) to roles[3],
    ).map { (item, brief) -> item.copy(chat = item.chat.copy(summary = item.chat.summary?.copy(role = brief.role))) }

    /** One chat for each way its row's status line reads. */
    fun statusRows(nowMs: Long = System.currentTimeMillis()): List<ChatItem> {
        val minute = 60_000L
        fun chat(
            title: String,
            last: String,
            standing: Home.Standing,
            unread: Boolean = false,
            endedMinutes: Long? = null,
            status: TranscriptStatus = TranscriptStatus.Idle,
            startedMs: Long? = null,
            running: Int = 0,
            tone: Home.PullRequest.Tone? = null,
        ): ChatItem {
            val base = row(title, last, Home.AgentStatus.IDLE, nowMs, unread = unread, tone = tone)
            val summary = base.chat.summary?.copy(
                status = status,
                standing = standing,
                turnStartedMs = startedMs,
                lastTurnEndedMs = endedMinutes?.let { nowMs - it * minute },
                running = running,
            )
            return base.copy(chat = base.chat.copy(summary = summary))
        }
        return listOf(
            chat("Speed up remote chat attach", "Running cargo test -p sheprd-acp", Home.Standing.WORKING, status = TranscriptStatus.Working, startedMs = nowMs - 252_000L),
            chat("Release checklist", "Publish to all channels or beta only?", Home.Standing.ASKING, unread = true, endedMinutes = 2),
            chat("Fix the Windows installer", "Gemini needs you to sign in", Home.Standing.SIGN_IN, unread = true, endedMinutes = 6),
            chat(
                "Edge index on tablets",
                "Moved the strip beside the list.",
                Home.Standing.FAILED,
                unread = true,
                endedMinutes = 11,
                status = TranscriptStatus.Failed("the agent stopped answering and its process is gone", restarts = true),
            ),
            chat("Docs site preview", "npm run dev", Home.Standing.IDLE, endedMinutes = 18, running = 1),
            chat("Unread dots on tablets", "Done: both rows now share one edge.", Home.Standing.IDLE, unread = true, endedMinutes = 3, tone = Home.PullRequest.Tone.READY),
            chat("Benchmark the relay", "Started the long run in the background.", Home.Standing.IDLE, unread = true, endedMinutes = 5, running = 2),
            chat("Review the fleet change", "Starting Claude", Home.Standing.STARTING, status = TranscriptStatus.Starting),
            chat("Tidy crate map", "Updated three descriptions.", Home.Standing.IDLE, endedMinutes = 120),
        )
    }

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
