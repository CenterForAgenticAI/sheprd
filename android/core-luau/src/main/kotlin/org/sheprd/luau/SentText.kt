package org.sheprd.luau

import java.math.BigDecimal
import java.text.BreakIterator
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.longOrNull

/** Bytes of a result's data, as JSON, that reach the message box; larger data is left out. */
private const val MAX_DATA = 8 * 1024

/** Characters a summary shows; the kit refuses a longer one. */
private const val MAX_SUMMARY = 300

/**
 * The message-box text for a result a component sent: written for the agent,
 * in English like its other prompts, with the summary on one line and the
 * data as JSON. The desktop writes the same (`sent_text` in
 * `crates/sheprd-gpui/src/chat/widgets/luau.rs`).
 */
internal fun sentText(summary: String, data: JsonElement?): String {
    val line = oneLine(summary, MAX_SUMMARY)
    val text = if (line.isEmpty()) "The component sent a result" else "The component sent a result: \"$line\""
    if (data == null || data == JsonNull) return text
    val json = safe(buildString { appendJson(data) })
    if (json.toByteArray().size > MAX_DATA) return "$text\n(Its data, over 8 KB as JSON, was left out.)"
    val longest = Regex("`+").findAll(json).maxOfOrNull { it.value.length } ?: 0
    val fence = "`".repeat(maxOf(longest, 2) + 1)
    return "$text\n${fence}json\n$json\n$fence"
}

/** Untrusted text on one line, without the characters [unsafe] names, cut to [limit] characters. */
fun oneLine(text: String, limit: Int): String {
    val spaced = buildString {
        text.codePoints().forEach { appendCodePoint(if (Character.isISOControl(it) || blank(it)) ' '.code else it) }
    }
    val line = safe(spaced).split(' ').filter { it.isNotEmpty() }.joinToString(" ")
    val characters = BreakIterator.getCharacterInstance().apply { setText(line) }
    val end = characters.next(limit)
    return if (end == BreakIterator.DONE || end == line.length) line else line.substring(0, characters.previous()) + "…"
}

/** Unicode's white space, which `Char.isWhitespace` does not quite match. */
private fun blank(c: Int): Boolean = Character.isSpaceChar(c) || c in 0x09..0x0D || c == 0x85

/** [text] without controls and the marks that reorder what a person reads. */
private fun safe(text: String): String = buildString(text.length) {
    text.codePoints().forEach { if (!unsafe(it)) appendCodePoint(it) }
}

private fun unsafe(c: Int): Boolean =
    Character.isISOControl(c) || c in 0x202A..0x202E || c in 0x2066..0x2069 || c == 0x200E || c == 0x200F ||
        c == 0x061C || c == 0x2028 || c == 0x2029

/** Compact JSON with its keys in order and its numbers written as the desktop writes them. */
private fun StringBuilder.appendJson(value: JsonElement) {
    when (value) {
        JsonNull -> append("null")
        is JsonPrimitive -> when {
            value.isString -> append(JsonPrimitive(value.content).toString())
            value.booleanOrNull != null || value.longOrNull != null -> append(value.content)
            else -> append(finite(value)?.let(::float) ?: "null")
        }
        is JsonArray -> {
            append('[')
            value.forEachIndexed { index, item ->
                if (index > 0) append(',')
                appendJson(item)
            }
            append(']')
        }
        is JsonObject -> {
            append('{')
            value.entries.sortedWith { a, b -> compareCodePoints(a.key, b.key) }.forEachIndexed { index, (key, item) ->
                if (index > 0) append(',')
                append(JsonPrimitive(key).toString())
                append(':')
                appendJson(item)
            }
            append('}')
        }
    }
}

/** UTF-8's order, as Rust's maps keep their keys. */
private fun compareCodePoints(a: String, b: String): Int {
    val left = a.codePoints().toArray()
    val right = b.codePoints().toArray()
    for (index in 0 until minOf(left.size, right.size)) {
        if (left[index] != right[index]) return left[index].compareTo(right[index])
    }
    return left.size.compareTo(right.size)
}

/** The shortest decimal of [value] as Rust writes it: plain up to 16 digits, then `1e21`. */
private fun float(value: Double): String {
    val decimal = BigDecimal(value.toString()).stripTrailingZeros()
    val digits = decimal.unscaledValue().abs().toString()
    val point = digits.length - decimal.scale()
    if (point in -4..16) return decimal.toPlainString().let { if ('.' in it) it else "$it.0" }
    val mantissa = if (digits.length == 1) digits else "${digits[0]}.${digits.substring(1)}"
    return (if (value < 0) "-" else "") + "${mantissa}e${point - 1}"
}
