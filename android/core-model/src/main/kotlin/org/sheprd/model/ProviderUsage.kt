package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Connected LLM providers and their plan usage windows on one computer,
 * decoded from `GET /api/v2/usage` and `POST /api/v2/usage/refresh`.
 */
@Serializable
data class ProviderUsage(
    val enabled: Boolean = true,
    @SerialName("updated_ms") val updatedMs: Long? = null,
    val busy: Boolean = false,
    val error: String? = null,
    val providers: List<ProviderReading> = emptyList(),
) {
    /** Providers ordered so overusing / tightest limits appear first. */
    fun sortedProviders(nowMs: Long = System.currentTimeMillis()): List<ProviderReading> =
        providers.withIndex().sortedWith(
            compareByDescending<IndexedValue<ProviderReading>> { it.value.isOverusing(nowMs) }
                .thenByDescending { it.value.urgency(nowMs) }
                .thenBy { it.index },
        ).map { it.value }
}

@Serializable
data class ProviderReading(
    val id: String,
    val name: String,
    val email: String? = null,
    val plan: String? = null,
    val windows: List<UsageWindow> = emptyList(),
    val balances: List<UsageBalance> = emptyList(),
    val error: String? = null,
    @SerialName("access_needed") val accessNeeded: Boolean = false,
    @SerialName("dashboard_url") val dashboardUrl: String? = null,
    @SerialName("status_url") val statusUrl: String? = null,
) {
    val hasNumbers: Boolean
        get() = windows.isNotEmpty() || balances.isNotEmpty()

    val tightestWindow: UsageWindow?
        get() = windows.maxByOrNull { it.clampedUsedPercent }

    fun isOverusing(nowMs: Long = System.currentTimeMillis()): Boolean =
        windows.any { it.isOverusing(nowMs) }

    fun urgency(nowMs: Long = System.currentTimeMillis()): Double {
        val maxUsed = tightestWindow?.clampedUsedPercent ?: 0.0
        val maxProjected = windows.mapNotNull { it.pace(nowMs)?.projectedPercent }.maxOrNull() ?: 0.0
        return max(maxUsed, min(maxProjected, 200.0))
    }

    fun status(nowMs: Long = System.currentTimeMillis()): ProviderHealthStatus = when {
        windows.any { it.clampedUsedPercent >= 100.0 } -> ProviderHealthStatus.RAN_OUT
        isOverusing(nowMs) -> ProviderHealthStatus.OVERUSING
        tightestWindow?.severity == UsageSeverity.WARNING -> ProviderHealthStatus.HIGH
        accessNeeded -> ProviderHealthStatus.KEYCHAIN_NEEDED
        !hasNumbers && error != null -> ProviderHealthStatus.ERROR
        else -> ProviderHealthStatus.HEALTHY
    }
}

enum class ProviderHealthStatus(val label: String) {
    HEALTHY("Connected"),
    HIGH("High"),
    OVERUSING("Overusing"),
    RAN_OUT("Ran out"),
    KEYCHAIN_NEEDED("Keychain"),
    ERROR("Error"),
}

enum class UsageSeverity {
    NORMAL,
    WARNING,
    CRITICAL;

    companion object {
        fun of(usedPercent: Double): UsageSeverity = when {
            usedPercent >= 80.0 -> CRITICAL
            usedPercent >= 60.0 -> WARNING
            else -> NORMAL
        }
    }
}

data class UsagePace(
    val expectedPercent: Double,
    val runsOutInSeconds: Double?,
    val margin: Double,
    val projectedPercent: Double,
) {
    val isOverusing: Boolean
        get() = runsOutInSeconds != null || margin <= -5.0

    fun describe(usedPercent: Double): String {
        if (usedPercent >= 100.0) return "Ran out"
        val standing = when {
            margin >= 0.5 -> "${margin.roundToInt()}% in reserve"
            margin <= -0.5 -> "${(-margin).roundToInt()}% in deficit"
            else -> "On pace"
        }
        val outlook = runsOutInSeconds?.let { "Runs out in ${UsageWindow.countdown(it)}" } ?: "Lasts until reset"
        return "$standing · $outlook"
    }
}

@Serializable
data class UsageWindow(
    val kind: String = "named",
    val label: String,
    @SerialName("used_percent") val usedPercent: Double,
    @SerialName("resets_at_ms") val resetsAtMs: Long? = null,
    @SerialName("length_seconds") val lengthSeconds: Long? = null,
) {
    val clampedUsedPercent: Double
        get() = if (usedPercent.isFinite()) usedPercent.coerceIn(0.0, 100.0) else 0.0

    val percentUsed: Int
        get() = clampedUsedPercent.roundToInt()

    val percentLeft: Int
        get() = (100 - percentUsed.coerceAtMost(100)).coerceAtLeast(0)

    val severity: UsageSeverity
        get() = UsageSeverity.of(clampedUsedPercent)

    fun resetsInSeconds(nowMs: Long = System.currentTimeMillis()): Double? {
        val at = resetsAtMs ?: return null
        return max(0.0, (at - nowMs) / 1000.0)
    }

    /** Matches `sheprd_usage::model::Window::pace(now)`. */
    fun pace(nowMs: Long = System.currentTimeMillis()): UsagePace? {
        val lenSec = lengthSeconds?.takeIf { it > 0 }?.toDouble() ?: return null
        val resets = resetsAtMs ?: return null
        val left = (resets - nowMs) / 1000.0
        if (left <= 0.0 || left > lenSec) return null
        val elapsed = lenSec - left
        if (elapsed < lenSec / 100.0) return null
        val expected = (elapsed / lenSec) * 100.0
        val used = clampedUsedPercent
        val runsOut = if (used > 0.0) {
            val rate = used / elapsed
            val full = (100.0 - used) / rate
            if (full < left) max(0.0, full) else null
        } else {
            null
        }
        val projected = if (expected > 0.0) (used / expected) * 100.0 else used
        return UsagePace(
            expectedPercent = expected,
            runsOutInSeconds = runsOut,
            margin = expected - used,
            projectedPercent = projected,
        )
    }

    fun isOverusing(nowMs: Long = System.currentTimeMillis()): Boolean =
        clampedUsedPercent >= 80.0 || pace(nowMs)?.isOverusing == true

    companion object {
        fun countdown(seconds: Double): String {
            val totalMinutes = ceil(max(0.0, seconds) / 60.0).toLong()
            val days = totalMinutes / 1440L
            val hours = (totalMinutes / 60L) % 24L
            val minutes = totalMinutes % 60L
            return when {
                days > 0L -> "${days}d ${hours}h"
                hours > 0L -> "${hours}h ${minutes}m"
                else -> "${minutes}m"
            }
        }
    }
}

@Serializable
data class UsageBalance(
    val label: String,
    val text: String,
    @SerialName("remaining_percent") val remainingPercent: Double? = null,
)

data class ProviderUsageSummary(
    val connected: Int,
    val overusing: Int,
    val highestUsedPercent: Int?,
) {
    val settingsValue: String?
        get() = when {
            connected <= 0 -> null
            overusing > 0 -> "$overusing overusing"
            connected == 1 -> "1 connected"
            else -> "$connected connected"
        }

    companion object {
        /** Totals across computers, counting an account signed in on several of them once. */
        fun of(snapshots: Collection<ProviderUsage>, nowMs: Long = System.currentTimeMillis()): ProviderUsageSummary {
            val all = ProviderAccounts.merge(snapshots.toList()).map { it.reading }
            return ProviderUsageSummary(
                connected = all.count { it.hasNumbers || it.accessNeeded },
                overusing = all.count { it.isOverusing(nowMs) },
                highestUsedPercent = all.mapNotNull { it.tightestWindow?.percentUsed }.maxOrNull(),
            )
        }
    }
}

object DemoProviderUsage {
    fun forDevice(device: String, nowMs: Long = System.currentTimeMillis()): ProviderUsage? {
        val hourMs = 3_600_000L
        val dayMs = 86_400_000L
        return when (device) {
            DemoData.studio.device -> ProviderUsage(
                enabled = true,
                updatedMs = nowMs - 120_000L,
                providers = listOf(
                    ProviderReading(
                        id = "claude",
                        name = "Claude",
                        email = "dev@sheprd.example",
                        plan = "Max",
                        windows = listOf(
                            UsageWindow("session", "Session", 76.0, nowMs + 2 * hourMs + 18 * 60_000L, 5 * 3600L),
                            UsageWindow("weekly", "Weekly", 84.0, nowMs + 3 * dayMs + 6 * hourMs, 7 * 86_400L),
                            UsageWindow("named", "Opus", 62.0, nowMs + 3 * dayMs + 6 * hourMs, 7 * 86_400L),
                        ),
                        dashboardUrl = "https://claude.ai/settings/usage",
                        statusUrl = "https://status.anthropic.com",
                    ),
                    ProviderReading(
                        id = "codex",
                        name = "Codex",
                        email = "dev@sheprd.example",
                        plan = "Pro",
                        windows = listOf(
                            UsageWindow("session", "Session", 18.0, nowMs + 3 * hourMs + 42 * 60_000L, 5 * 3600L),
                            UsageWindow("weekly", "Weekly", 41.0, nowMs + 2 * dayMs + 14 * hourMs, 7 * 86_400L),
                        ),
                        dashboardUrl = "https://chatgpt.com/codex/settings/usage",
                        statusUrl = "https://status.openai.com",
                    ),
                    ProviderReading(
                        id = "openrouter",
                        name = "OpenRouter",
                        plan = "Credits",
                        balances = listOf(UsageBalance("Balance", "$34.80 of $50.00", 69.6)),
                        dashboardUrl = "https://openrouter.ai/activity",
                    ),
                ),
            )
            DemoData.laptop.device -> ProviderUsage(
                enabled = true,
                updatedMs = nowMs - 240_000L,
                providers = listOf(
                    ProviderReading(
                        id = "gemini",
                        name = "Gemini",
                        email = "dev@sheprd.example",
                        plan = "AI Pro",
                        windows = listOf(
                            UsageWindow("daily", "Daily", 35.0, nowMs + 9 * hourMs, 86_400L),
                        ),
                    ),
                ),
            )
            else -> null
        }
    }
}
