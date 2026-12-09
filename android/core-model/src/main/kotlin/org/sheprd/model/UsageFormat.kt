package org.sheprd.model

import java.text.NumberFormat
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs

/** Number formatting shared by the Usage screen and its tests. */
object UsageFormat {
    private val tokenUnits = listOf(1e3 to "K", 1e6 to "M", 1e9 to "B", 1e12 to "T")

    /** Tokens with three significant digits: `364B`, `4.05B`, `118M`, `12K`, `950`. */
    fun tokens(count: Long): String {
        val sign = if (count < 0L) "-" else ""
        val magnitude = abs(count.toDouble())
        if (magnitude < 1_000.0) return "$sign${abs(count)}"
        var index = tokenUnits.indexOfLast { magnitude >= it.first }
        var text = threeSignificant(magnitude / tokenUnits[index].first)
        if (text == "1000" && index < tokenUnits.lastIndex) {
            index += 1
            text = threeSignificant(magnitude / tokenUnits[index].first)
        }
        return "$sign$text${tokenUnits[index].second}"
    }

    /** Full dollars with cents and grouping: `$114,841.73`. */
    fun cost(usd: Double): String {
        val format = NumberFormat.getCurrencyInstance(Locale.US).apply {
            minimumFractionDigits = 2
            maximumFractionDigits = 2
        }
        return format.format(if (usd.isFinite()) usd else 0.0)
    }

    /** Short dollars for tight spaces: `$22.70`, `$114.8k`, `$1.2M`. */
    fun costCompact(usd: Double): String {
        val value = if (usd.isFinite()) usd else 0.0
        val sign = if (value < 0.0) "-" else ""
        val magnitude = abs(value)
        return when {
            magnitude < 1_000.0 -> cost(value)
            magnitude < 999_950.0 -> "$sign\$${oneDecimal(magnitude / 1_000.0)}k"
            else -> "$sign\$${oneDecimal(magnitude / 1_000_000.0)}M"
        }
    }

    /** A 0–100 share: `0%`, `<0.1%`, `4.5%`, `87%`. */
    fun percent(value: Double): String = when {
        !value.isFinite() || value <= 0.0 -> "0%"
        value < 0.1 -> "<0.1%"
        value < 10.0 -> "${oneDecimal(value)}%"
        else -> "${Math.round(value)}%"
    }

    /** A multiple such as `11×` or `2.5×`. */
    fun multiple(value: Double): String =
        if (value >= 10.0) "${Math.round(value)}×" else "${oneDecimal(value)}×"

    /** One decimal place without a trailing `.0`. */
    fun oneDecimal(value: Double): String =
        String.format(Locale.ROOT, "%.1f", value).removeSuffix(".0")

    /** A bucket's start as `Dec 8` (days) or `14:00` (hours) in [zone]. */
    fun bucketLabel(startMs: Long, hourly: Boolean, zone: ZoneId = ZoneId.systemDefault()): String {
        val pattern = if (hourly) "HH:mm" else "MMM d"
        return DateTimeFormatter.ofPattern(pattern, Locale.US).format(Instant.ofEpochMilli(startMs).atZone(zone))
    }

    /** A bucket's start with its day for the detail line: `Mon, Dec 8` or `Mon 14:00`. */
    fun bucketDetail(startMs: Long, hourly: Boolean, zone: ZoneId = ZoneId.systemDefault()): String {
        val pattern = if (hourly) "EEE HH:mm" else "EEE, MMM d"
        return DateTimeFormatter.ofPattern(pattern, Locale.US).format(Instant.ofEpochMilli(startMs).atZone(zone))
    }

    private fun threeSignificant(value: Double): String {
        val decimals = when {
            value < 10.0 -> 2
            value < 100.0 -> 1
            else -> 0
        }
        val text = String.format(Locale.ROOT, "%.${decimals}f", value)
        return if (text.contains('.')) text.trimEnd('0').trimEnd('.') else text
    }
}

/** Display names and colors for the agents in usage breakdowns. */
object UsageAgents {
    private data class Style(val name: String, val lightArgb: Long, val darkArgb: Long)

    private val known = mapOf(
        "claude" to Style("Claude Code", 0xFFD9825B, 0xFFD9825B),
        "codex" to Style("Codex", 0xFF3D3B37, 0xFFE4E2DC),
        "pi" to Style("Pi", 0xFF5B8DEF, 0xFF5B8DEF),
        "omp" to Style("omp", 0xFF2E9E7E, 0xFF4CC29E),
        "opencode" to Style("OpenCode", 0xFFC98A1B, 0xFFE0A93B),
        "agy" to Style("Antigravity", 0xFF9A8EE0, 0xFF9A8EE0),
    )

    fun displayName(agent: String): String =
        known[agent]?.name ?: agent.replaceFirstChar { if (it.isLowerCase()) it.titlecase(Locale.ROOT) else it.toString() }

    /** The agent's ARGB color, or null for an unknown agent (drawn in a neutral color). */
    fun colorArgb(agent: String, dark: Boolean): Long? =
        known[agent]?.let { if (dark) it.darkArgb else it.lightArgb }
}
