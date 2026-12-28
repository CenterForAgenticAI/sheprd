package org.sheprd.luau

import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonClassDiscriminator
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@Serializable
enum class Tone {
    @SerialName("normal") NORMAL,
    @SerialName("muted") MUTED,
    @SerialName("accent") ACCENT,
    @SerialName("success") SUCCESS,
    @SerialName("warning") WARNING,
    @SerialName("danger") DANGER,
    @SerialName("attention") ATTENTION,
}

@Serializable
enum class Align {
    @SerialName("stretch") STRETCH,
    @SerialName("start") START,
    @SerialName("center") CENTER,
    @SerialName("end") END,
}

@Serializable
enum class Gap {
    @SerialName("none") NONE,
    @SerialName("small") SMALL,
    @SerialName("normal") NORMAL,
    @SerialName("large") LARGE,
}

/** How a card and everything in it looks. */
@Serializable
enum class Look {
    @SerialName("quiet") QUIET,
    @SerialName("card") CARD,
    @SerialName("tiles") TILES,
    @SerialName("instrument") INSTRUMENT,
}

@Serializable
enum class TextScale {
    @SerialName("small") SMALL,
    @SerialName("normal") NORMAL,
    @SerialName("large") LARGE,
}

@Serializable
enum class TextWeight {
    @SerialName("normal") NORMAL,
    @SerialName("bold") BOLD,
}

@Serializable
enum class ChartKind {
    @SerialName("bar") BAR,
    @SerialName("column") COLUMN,
    @SerialName("line") LINE,
}

/** What a tap on an element does: [msg] goes to `update`, [url] opens. */
interface Tappable {
    val msg: JsonElement?
    val url: String?
    val disabled: Boolean
}

/**
 * One element of a component's view. `kit.luau` checked it and filled its
 * defaults in, so it draws without being checked again; a field absent here
 * was left out by the component.
 */
@Serializable
sealed interface Node {
    /** A row's or a column's fields, which are the same. */
    interface Container : Tappable {
        val gap: Gap
        val align: Align
        val label: String?
        val expanded: Boolean?
        val children: List<Node>
    }

    @Serializable
    @SerialName("row")
    data class Row(
        override val gap: Gap,
        override val align: Align,
        val id: String? = null,
        override val label: String? = null,
        override val expanded: Boolean? = null,
        override val children: List<Node>,
        override val msg: JsonElement? = null,
        override val url: String? = null,
        override val disabled: Boolean = false,
    ) : Node, Container

    @Serializable
    @SerialName("column")
    data class Column(
        override val gap: Gap,
        override val align: Align,
        val id: String? = null,
        override val label: String? = null,
        override val expanded: Boolean? = null,
        override val children: List<Node>,
        override val msg: JsonElement? = null,
        override val url: String? = null,
        override val disabled: Boolean = false,
    ) : Node, Container

    @Serializable
    @SerialName("list")
    data class Items(val children: List<Node>) : Node

    @Serializable
    @SerialName("spacer")
    data object Spacer : Node

    @Serializable
    @SerialName("divider")
    data object Divider : Node

    @Serializable
    @SerialName("text")
    data class Text(
        val text: String,
        val tone: Tone,
        val size: TextScale,
        val weight: TextWeight,
        val truncate: Boolean,
        val strike: Boolean,
    ) : Node

    @Serializable
    @SerialName("icon")
    data class Icon(val name: String, val tone: Tone) : Node

    @Serializable
    @SerialName("badge")
    data class Badge(val text: String, val tone: Tone) : Node

    @Serializable
    @SerialName("button")
    data class Button(
        val label: String? = null,
        val icon: String? = null,
        val tone: Tone,
        val filled: Boolean,
        override val disabled: Boolean,
        val id: String? = null,
        val spoken: String? = null,
        override val msg: JsonElement? = null,
        override val url: String? = null,
    ) : Node, Tappable

    @Serializable
    @SerialName("toggle")
    data class Toggle(val label: String, val on: Boolean, val msg: JsonElement, val id: String? = null) : Node

    @Serializable
    @SerialName("link")
    data class Link(val label: String, val url: String) : Node

    @Serializable
    @SerialName("progress")
    data class Progress(val tone: Tone, val value: Double? = null) : Node

    @Serializable
    @SerialName("meter")
    data class Meter(val value: Double, val label: String? = null, val tone: Tone) : Node

    @Serializable
    @SerialName("tooltip")
    data class Tooltip(val text: String, val children: List<Node>) : Node

    @Serializable
    @SerialName("card")
    data class Card(
        val title: String? = null,
        val icon: String? = null,
        val look: Look,
        val children: List<Node>,
        val footer: List<Node>,
    ) : Node

    @Serializable
    @SerialName("metric")
    data class Metric(val value: String, val label: String, val tone: Tone) : Node

    @Serializable
    @SerialName("table")
    data class Table(val columns: List<TableColumn>, val rows: List<TableRow>) : Node

    @Serializable
    @SerialName("chart")
    data class Chart(
        val kind: ChartKind,
        val label: String? = null,
        val unit: String? = null,
        val tone: Tone,
        val points: List<Point>,
    ) : Node

    @Serializable
    @SerialName("diagram")
    data class Diagram(val language: String, val source: String) : Node

    @Serializable
    @SerialName("code")
    data class Code(val text: String, val language: String? = null) : Node

    @Serializable
    @SerialName("input")
    data class Input(
        val id: String,
        val label: String? = null,
        /** What the field shows; without one it keeps what is typed. */
        val value: String? = null,
        val placeholder: String,
    ) : Node

    /** A select's or tabs' fields, which are the same. */
    interface Choice {
        val id: String
        val label: String?
        val value: String
        val options: List<String>
    }

    @Serializable
    @SerialName("select")
    data class Select(
        override val id: String,
        override val label: String? = null,
        override val value: String,
        override val options: List<String>,
    ) : Node, Choice

    @Serializable
    @SerialName("tabs")
    data class Tabs(
        override val id: String,
        override val label: String? = null,
        override val value: String,
        override val options: List<String>,
    ) : Node, Choice

    @Serializable
    @SerialName("slider")
    data class Slider(
        val id: String,
        val label: String? = null,
        val value: Double,
        val min: Double,
        val max: Double,
        val step: Double,
    ) : Node
}

@Serializable
data class TableColumn(val title: String, val align: Align, val width: Double)

/** A row, which a tap sends when it has a [msg]; [selected] draws a check box. */
@Serializable
data class TableRow(val cells: List<Node>, val msg: JsonElement? = null, val selected: Boolean? = null)

@Serializable
data class Point(val label: String, val value: Double, val tone: Tone)

/** What `update` asks the app for. */
@OptIn(ExperimentalSerializationApi::class)
@Serializable
@JsonClassDiscriminator("effect")
sealed interface Effect {
    /** Text for the chat's message box, which the person sends. */
    @Serializable
    @SerialName("send")
    data class Send(val summary: String, val data: JsonElement? = null) : Effect

    /** A command to run where the chat runs, without its agent. */
    @Serializable
    @SerialName("shell")
    data class Shell(val line: String) : Effect

    /** Hands [msg] to `update` after [after] seconds. */
    @Serializable
    @SerialName("timer")
    data class Timer(val after: Double, val msg: JsonElement? = null) : Effect
}

/** The message a control sends `update` when it takes [value]. */
fun changed(id: String, value: JsonPrimitive): JsonElement = JsonObject(mapOf("id" to JsonPrimitive(id), "value" to value))
