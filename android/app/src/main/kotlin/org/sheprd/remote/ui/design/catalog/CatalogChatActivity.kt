package org.sheprd.remote.ui.design.catalog

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import org.sheprd.model.ChatPullRequest
import org.sheprd.model.ChatRail
import org.sheprd.model.Home
import org.sheprd.model.RailAction
import org.sheprd.model.RailBadge
import org.sheprd.model.RailButton
import org.sheprd.model.RailCell
import org.sheprd.model.RailCheckItem
import org.sheprd.model.RailComponent
import org.sheprd.model.RailKvRow
import org.sheprd.model.RailListItem
import org.sheprd.model.RailMetric
import org.sheprd.model.RailPanel
import org.sheprd.model.RailPicks
import org.sheprd.model.RailTone
import org.sheprd.model.RailVerdict
import org.sheprd.remote.ui.chat.ActivityLine
import org.sheprd.remote.ui.chat.RailActions
import org.sheprd.remote.ui.chat.RailPanelView
import org.sheprd.remote.ui.chat.RailVerdictCard
import org.sheprd.remote.ui.chat.railIcon
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.settingsPositionFor

/** The chat activity sheet's parts: the verdict in each state, its lines, and every part of a panel. */
@Composable
internal fun ChatActivityPage() {
    var did by remember { mutableStateOf<String?>(null) }
    val actions = RailActions(
        openPullRequest = { did = "Opened #${it.number}" },
        openLink = { did = "Opened $it" },
        copy = { did = "Copied $it" },
        draft = { did = "Drafted: $it" },
        send = { did = "Sent: $it" },
    )
    did?.let { CatalogSection("What the last tap did") { Text(it, style = MaterialTheme.typography.bodySmall) } }
    val pull = ChatPullRequest(number = 7, repo = "acme/forecast")
    CatalogSection("RailVerdictCard · needs you") {
        listOfNotNull(
            RailVerdict.of(RailSamples.rail, pull, Home.PullRequest.Tone.ATTENTION),
            RailVerdict.of(RailSamples.rail, null, null),
        ).forEach { verdict ->
            RailVerdictCard(verdict, onPanel = { did = "Opened panel $it" }, onPullRequest = verdict.pull?.let { { did = "Opened #${it.number}" } })
        }
    }
    CatalogSection("ActivityLine · section, panel, panel with progress") {
        Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
            ActivityLine(Icons.Rounded.Terminal, Tokens.Status.done.current, "Shells", settingsPositionFor(0, 3), {}, summary = "2 running")
            val panel = RailSamples.tests
            ActivityLine(railIcon("chart"), MaterialTheme.colorScheme.primary, "Bundle size", settingsPositionFor(1, 3), {}, badge = RailBadge("-8%", RailTone.SUCCESS))
            ActivityLine(railIcon(panel.icon), MaterialTheme.colorScheme.primary, panel.title, settingsPositionFor(2, 3), {}, badge = panel.badge, progress = panel.belowHeader)
        }
    }
    var picks by remember { mutableStateOf(RailPicks()) }
    CatalogSection("RailPanelView · every part") {
        RailPanelView(RailSamples.tests, actions, picks, onPick = { picks = it(picks) }, owner = "nightly.luau")
    }
    CatalogSection("RailPanelView · empty") { RailPanelView(RailPanel("empty", "Nightly"), actions, RailPicks(), onPick = {}) }
}

/** Panels as an agent sends them, for the catalog and the pictures tests take. */
internal object RailSamples {
    val tests = RailPanel(
        id = "run-tests",
        title = "Tests",
        icon = "check",
        badge = RailBadge("2 failed", RailTone.DANGER),
        belowHeader = RailComponent.Progress(value = 212, max = 214, tone = RailTone.DANGER),
        body = listOf(
            RailComponent.Text("cargo test --workspace", RailTone.MUTED, bold = false, mono = true),
            RailComponent.Rows(
                "checks",
                listOf(
                    RailListItem("restores_tabs", dot = RailTone.DANGER, value = "failed", action = RailAction.Draft("Fix restores_tabs")),
                    RailListItem("keeps_order", "expected 3 tabs, found 2", RailTone.DANGER, "failed"),
                    RailListItem("212 others", dot = RailTone.SUCCESS, value = "passed", spark = 99),
                ),
            ),
            RailComponent.Progress(
                "Suites", 3, 4,
                segments = listOf(
                    RailComponent.Progress.Segment("passed", 2, RailTone.SUCCESS),
                    RailComponent.Progress.Segment("failed", 1, RailTone.DANGER),
                ),
            ),
            RailComponent.Score("Confidence", 4, 5, RailTone.SUCCESS, "Greptile"),
            RailComponent.StatStrip(listOf(RailBadge("3 agents", RailTone.ACCENT), RailBadge("1 blocked", RailTone.WARNING), RailBadge("merged", RailTone.PURPLE))),
            RailComponent.Grid(2, listOf(RailMetric("p95", "142 ms", "-8 ms", RailTone.SUCCESS), RailMetric("Size", "4 MB"))),
            RailComponent.Metric(RailMetric("Coverage", "87%")),
            RailComponent.Callout(RailTone.WARNING, "Slow", "The run took 4 min, twice the usual."),
            RailComponent.Checklist(
                listOf(
                    RailCheckItem("a", "Read the logs", checked = true),
                    RailCheckItem("b", "Checked on a phone", "Tick once done", interactive = true),
                ),
            ),
            RailComponent.Group("Later", RailBadge("1"), open = false, items = listOf(RailCheckItem("c", "Split the suite"))),
            RailComponent.Kv(listOf(RailKvRow("Branch", "main", mono = true, copy = true), RailKvRow("Run", "#481", url = "https://example.com/481"))),
            RailComponent.Choice("mode", listOf("All", "Failed"), "All"),
            RailComponent.Toggle("wrap", "Wrap lines", true),
            RailComponent.Table(listOf("Suite", "Result"), listOf(listOf(RailCell("unit"), RailCell("ok", RailTone.SUCCESS)), listOf(RailCell("ui"), RailCell("failed", RailTone.DANGER)))),
            RailComponent.Divider,
            RailComponent.Log(listOf(RailBadge("running 214 tests"), RailBadge("error: 2 failed", RailTone.DANGER))),
            RailComponent.Actions(
                listOf(
                    RailButton("Fix the tests", RailAction.Send("Fix restores_tabs and keeps_order, then run the suite again.")),
                    RailButton("Copy command", RailAction.Copy("cargo test --workspace")),
                    RailButton("Merge when ready", RailAction.MergePullRequest(ChatPullRequest(number = 7, repo = "acme/forecast")), conditional = true),
                ),
            ),
        ),
    )

    val rail = ChatRail(listOf(tests, RailPanel("size", "Bundle size", "chart", RailBadge("-8%", RailTone.SUCCESS))))
}
