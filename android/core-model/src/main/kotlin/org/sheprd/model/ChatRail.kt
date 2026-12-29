package org.sheprd.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull

/**
 * The panels agents and automations put beside a chat, as the computer's
 * `chat_rail` message carries them (`sheprd_chat_protocol::rail`). Read
 * leniently: a part this app does not know is left out, never the rest.
 */
@Serializable(with = ChatRail.Serializer::class)
data class ChatRail(
    /** This chat's own. */
    val panels: List<RailPanel> = emptyList(),
    /** Shared by every chat in the worktree. */
    val worktreePanels: List<WorktreeRailPanel> = emptyList(),
) {
    val isEmpty: Boolean get() = panels.isEmpty() && worktreePanels.isEmpty()

    /** Every panel under a key of its own: a chat's and a worktree's may share an id. */
    val all: List<Keyed> by lazy(LazyThreadSafetyMode.PUBLICATION) {
        panels.map { Keyed("chat-${it.id}", it) } + worktreePanels.map { Keyed("worktree-${it.panel.id}", it.panel, it.owner) }
    }

    data class Keyed(val key: String, val panel: RailPanel, val owner: String? = null)

    object Serializer : KSerializer<ChatRail> {
        override val descriptor = JsonElement.serializer().descriptor
        override fun serialize(encoder: Encoder, value: ChatRail) = error("The rail is only read")
        override fun deserialize(decoder: Decoder): ChatRail {
            val rail = (decoder as? JsonDecoder)?.decodeJsonElement() as? JsonObject ?: return ChatRail()
            return ChatRail(rail.items("panels", ::panel), rail.items("worktree_panels") { shared ->
                WorktreeRailPanel(
                    panel = panel(requireNotNull(shared["panel"] as? JsonObject)),
                    automation = shared.text("source") == "automation",
                    owner = shared.text("owner"),
                )
            })
        }
    }
}

data class WorktreeRailPanel(val panel: RailPanel, val automation: Boolean = false, val owner: String? = null)

data class RailPanel(
    val id: String,
    val title: String,
    val icon: String? = null,
    val badge: RailBadge? = null,
    val pinned: Boolean = false,
    val belowHeader: RailComponent.Progress? = null,
    val body: List<RailComponent> = emptyList(),
)

enum class RailTone { NORMAL, MUTED, ACCENT, SUCCESS, WARNING, DANGER, PURPLE }

data class RailBadge(val text: String, val tone: RailTone = RailTone.NORMAL)

data class RailCheckItem(
    val id: String,
    val label: String,
    val detail: String? = null,
    val checked: Boolean = false,
    val interactive: Boolean = false,
    val badge: RailBadge? = null,
)

data class RailListItem(
    val title: String,
    val subtitle: String? = null,
    val dot: RailTone = RailTone.NORMAL,
    val value: String? = null,
    /** 0 to 100, as a small bar. */
    val spark: Int? = null,
    val badge: RailBadge? = null,
    val action: RailAction? = null,
    val mono: Boolean = false,
)

data class RailMetric(val label: String, val value: String, val delta: String? = null, val tone: RailTone = RailTone.NORMAL)

data class RailKvRow(
    val key: String,
    val value: String,
    val mono: Boolean = false,
    val copy: Boolean = false,
    val url: String? = null,
    val badge: RailBadge? = null,
)

/** What a tap may do, always the person's own. */
sealed interface RailAction {
    data class Draft(val prompt: String) : RailAction
    data class Send(val prompt: String) : RailAction
    data class OpenUrl(val url: String) : RailAction
    data class Copy(val text: String) : RailAction
    data class MergePullRequest(val pull: ChatPullRequest) : RailAction
}

/** [conditional]: shown only while a state of a pull request holds, which this app does not check. */
data class RailButton(val label: String, val action: RailAction, val tone: RailTone = RailTone.NORMAL, val conditional: Boolean = false)

data class RailCell(val text: String, val badge: RailTone? = null)

/** One part of a panel's body. */
sealed interface RailComponent {
    data class Text(val text: String, val tone: RailTone, val bold: Boolean, val mono: Boolean) : RailComponent
    data class Progress(
        val label: String? = null,
        val value: Long? = null,
        val max: Long = 100,
        val caption: String? = null,
        val tone: RailTone = RailTone.NORMAL,
        val segments: List<Segment> = emptyList(),
        val indeterminate: Boolean = false,
    ) : RailComponent {
        data class Segment(val label: String, val value: Long, val tone: RailTone)
    }
    data class Score(val label: String?, val value: Int, val max: Int, val tone: RailTone, val hint: String?) : RailComponent
    data class StatStrip(val items: List<RailBadge>) : RailComponent
    data class Checklist(val items: List<RailCheckItem>) : RailComponent
    data class Rows(val id: String?, val items: List<RailListItem>) : RailComponent
    data class Grid(val cols: Int, val items: List<RailMetric>) : RailComponent
    data class Metric(val metric: RailMetric) : RailComponent
    data class Kv(val rows: List<RailKvRow>) : RailComponent
    data class Callout(val tone: RailTone, val title: String?, val text: String) : RailComponent
    data class Group(
        val title: String,
        val badge: RailBadge?,
        val open: Boolean,
        val items: List<RailCheckItem>,
        val id: String? = null,
    ) : RailComponent {
        /** Names its fold, as on the desktop. */
        val key: String get() = id ?: title
    }
    data class Choice(val id: String, val options: List<String>, val value: String?) : RailComponent
    data class Toggle(val id: String, val label: String, val value: Boolean) : RailComponent
    data class Actions(val buttons: List<RailButton>) : RailComponent
    data class Table(val columns: List<String>, val rows: List<List<RailCell>>) : RailComponent
    data class Log(val lines: List<RailBadge>) : RailComponent
    data object Divider : RailComponent
}

private fun JsonObject.text(name: String): String? = (get(name) as? JsonPrimitive)?.contentOrNull

private fun JsonObject.need(name: String): String = requireNotNull(text(name)) { "no $name" }

private fun JsonObject.flag(name: String): Boolean = (get(name) as? JsonPrimitive)?.booleanOrNull ?: false

private fun JsonObject.number(name: String): Long? = (get(name) as? JsonPrimitive)?.longOrNull

/** Absent is normal, and so is one a later version adds. */
private fun JsonObject.tone(name: String = "tone"): RailTone {
    val word = text(name) ?: return RailTone.NORMAL
    return RailTone.entries.firstOrNull { it.name.lowercase() == word } ?: RailTone.NORMAL
}

/** Each object of the list [name] that reads; the others are left out. */
private fun <T> JsonObject.items(name: String, read: (JsonObject) -> T): List<T> =
    (get(name) as? JsonArray).orEmpty().mapNotNull { item -> (item as? JsonObject)?.let { runCatching { read(it) }.getOrNull() } }

private fun <T> JsonObject.part(name: String, read: (JsonObject) -> T): T? =
    (get(name) as? JsonObject)?.let { runCatching { read(it) }.getOrNull() }

private fun panel(json: JsonObject) = RailPanel(
    id = json.need("id"),
    title = json.need("title"),
    icon = json.text("icon"),
    badge = json.part("badge", ::badge),
    pinned = json.flag("pinned"),
    belowHeader = json.part("below_header", ::progress),
    body = json.items("body", ::component),
)

private fun badge(json: JsonObject) = RailBadge(json.need("text"), json.tone())

private fun progress(json: JsonObject) = RailComponent.Progress(
    label = json.text("label"),
    value = json.number("value"),
    max = json.number("max") ?: 100,
    caption = json.text("caption"),
    tone = json.tone(),
    segments = json.items("segments") { RailComponent.Progress.Segment(it.need("label"), requireNotNull(it.number("value")), it.tone()) },
    indeterminate = json.flag("indeterminate"),
)

private fun metric(json: JsonObject) = RailMetric(json.need("label"), json.need("value"), json.text("delta"), json.tone())

private fun check(json: JsonObject) = RailCheckItem(
    json.need("id"), json.need("label"), json.text("detail"), json.flag("checked"), json.flag("interactive"), json.part("badge", ::badge),
)

private val PULL = Regex("https://github\\.com/([A-Za-z0-9-]+/[A-Za-z0-9._-]+)/pull/([1-9][0-9]{0,8})")

private fun action(json: JsonObject): RailAction = when (val kind = json.need("kind")) {
    "draft" -> RailAction.Draft(json.need("prompt"))
    "send" -> RailAction.Send(json.need("prompt"))
    "open_url" -> RailAction.OpenUrl(json.need("url").also { require(it.startsWith("https://")) })
    "copy" -> RailAction.Copy(json.need("text"))
    "merge_pull_request" -> {
        val url = json.need("url")
        val (repo, number) = requireNotNull(PULL.matchEntire(url)).destructured
        RailAction.MergePullRequest(ChatPullRequest(number = number.toLong(), repo = repo, url = url))
    }
    else -> error("unknown action $kind")
}

private fun listItem(json: JsonObject) = RailListItem(
    title = json.need("title"),
    subtitle = json.text("subtitle"),
    dot = json.tone("dot"),
    value = json.text("value"),
    spark = json.number("spark")?.toInt()?.coerceIn(0, 100),
    badge = json.part("badge", ::badge),
    action = (json["action"] as? JsonObject)?.let { runCatching { action(it) }.getOrNull() },
    mono = json.flag("mono"),
)

private fun component(json: JsonObject): RailComponent = when (val type = json.need("type")) {
    "text" -> RailComponent.Text(json.need("text"), json.tone(), json.flag("bold"), json.flag("mono"))
    "progress" -> progress(json)
    "score" -> RailComponent.Score(
        json.text("label"), requireNotNull(json.number("value")).toInt(), (json.number("max") ?: 5L).toInt(), json.tone(), json.text("hint"),
    )
    "stat_strip" -> RailComponent.StatStrip(json.items("items") { RailBadge(it.need("label"), it.tone()) })
    "checklist" -> RailComponent.Checklist(json.items("items", ::check))
    "list" -> RailComponent.Rows(json.text("id"), json.items("items", ::listItem))
    "grid" -> RailComponent.Grid((json.number("cols") ?: 2).toInt().coerceIn(1, 4), json.items("items", ::metric))
    "metric" -> RailComponent.Metric(metric(json))
    "kv" -> RailComponent.Kv(json.items("rows") {
        RailKvRow(
            it.need("key"), it.need("value"), it.flag("mono"), it.flag("copy"),
            it.text("url")?.takeIf { url -> url.startsWith("https://") }, it.part("badge", ::badge),
        )
    })
    "callout" -> RailComponent.Callout(json.tone(), json.text("title"), json.need("text"))
    "group" -> RailComponent.Group(json.need("title"), json.part("badge", ::badge), json.flag("open"), json.items("items", ::check), json.text("id"))
    "choice" -> RailComponent.Choice(json.need("id"), strings(json, "options"), json.text("value"))
    "toggle" -> RailComponent.Toggle(json.need("id"), json.need("label"), json.flag("value"))
    "actions" -> RailComponent.Actions(json.items("buttons") {
        RailButton(
            it.need("label"), action(it["action"] as JsonObject), it.tone(),
            // Any `when` at all, one this app cannot read included.
            conditional = it["when"].let { conditions -> conditions != null && conditions != JsonArray(emptyList()) },
        )
    })
    "table" -> RailComponent.Table(
        strings(json, "columns"),
        (json["rows"] as? JsonArray).orEmpty().mapNotNull { row -> (row as? JsonArray)?.map(::cell) },
    )
    "log" -> RailComponent.Log(json.items("lines") { RailBadge(it.need("text"), it.tone()) })
    "divider" -> RailComponent.Divider
    else -> error("unknown component $type")
}

private fun strings(json: JsonObject, name: String): List<String> =
    (json[name] as? JsonArray).orEmpty().mapNotNull { (it as? JsonPrimitive)?.contentOrNull }

/** A cell that does not read stays empty, so the others keep their columns. */
private fun cell(json: JsonElement): RailCell = when (json) {
    is JsonPrimitive -> RailCell(json.contentOrNull.orEmpty())
    is JsonObject -> runCatching { badge(json) }.getOrNull()?.let { RailCell(it.text, it.tone) } ?: RailCell("")
    else -> RailCell("")
}

/**
 * What the activity sheet leads with: how much needs the person, then each
 * thing that does. There is none when nothing is known to need them.
 */
data class RailVerdict(val headline: String, val rows: List<Row>, val pull: ChatPullRequest? = null) {
    /** [panel]: the key of the panel the row is from; null for the pull request's. */
    data class Row(val title: String, val detail: String?, val panel: String? = null)

    companion object {
        /** The id `sheprd chat rail run` gives its list of checks. */
        private const val CHECKS = "checks"

        fun of(rail: ChatRail, pull: ChatPullRequest?, tone: Home.PullRequest.Tone?): RailVerdict? {
            val failed = rail.all.flatMap { keyed ->
                keyed.panel.body.filterIsInstance<RailComponent.Rows>().filter { it.id == CHECKS }.flatMap { list ->
                    list.items.filter { it.dot == RailTone.DANGER }
                        .map { Row(it.title, it.value ?: it.subtitle ?: keyed.panel.title, keyed.key) }
                }
            }
            val shown = pull?.takeIf { tone != null && tone != Home.PullRequest.Tone.OTHER }
            val rows = if (shown != null && tone == Home.PullRequest.Tone.ATTENTION) {
                listOf(Row("Pull request #${shown.number}", tone.label)) + failed
            } else {
                failed
            }
            return when (rows.size) {
                0 -> null
                1 -> RailVerdict("1 thing to fix", rows, shown)
                else -> RailVerdict("${rows.size} things to fix", rows, shown)
            }
        }
    }
}
