package org.sheprd.model

/** Deterministic token usage for the demo computers' Usage screen. */
object DemoUsageSummary {
    private const val HOUR_MS = 3_600_000L
    private const val DAY_MS = 86_400_000L

    private data class DemoAgent(
        val key: String,
        val weight: Double,
        val usdPerMillion: Double,
        val models: List<Pair<String, Double>>,
    )

    private data class Profile(
        val machines: List<Pair<UsageMachine, Double>>,
        val agents: List<DemoAgent>,
        val projects: List<Pair<String, Double>>,
        val tokensPerDay: Double,
        val sessionsPerDay: Int,
    )

    private val studio = Profile(
        machines = listOf(UsageMachine("demo-host-studio", "studio") to 0.72, UsageMachine("demo-host-build", "build-box") to 0.28),
        agents = listOf(
            DemoAgent("claude", 0.68, 0.36, listOf("claude-opus-5-5" to 0.7, "claude-sonnet-5" to 0.3)),
            DemoAgent("codex", 0.22, 0.27, listOf("gpt-5.5-codex" to 1.0)),
            DemoAgent("pi", 0.06, 0.42, listOf("gemini-3-pro" to 1.0)),
            DemoAgent("agy", 0.04, 0.0, listOf("agy-preview" to 1.0)),
        ),
        projects = listOf("herdr-gpui" to 0.55, "sheprd-site" to 0.2, "relay" to 0.15, "dotfiles" to 0.1),
        tokensPerDay = 12_000_000.0,
        sessionsPerDay = 5,
    )

    private val laptop = Profile(
        machines = listOf(UsageMachine("demo-host-air", "macbook-air") to 1.0),
        agents = listOf(
            DemoAgent("codex", 0.6, 0.27, listOf("gpt-5.5-codex" to 1.0)),
            DemoAgent("claude", 0.4, 0.36, listOf("claude-sonnet-5" to 1.0)),
        ),
        projects = listOf("notes" to 0.6, "herdr-gpui" to 0.4),
        tokensPerDay = 2_400_000.0,
        sessionsPerDay = 2,
    )

    private val titles = listOf(
        "Fix login redirect loop",
        "Speed up terminal rendering",
        "Add usage activity endpoint",
        "",
        "Refactor relay handshake",
        "Polish onboarding copy",
        "Investigate flaky CI job",
    )

    fun forDevice(device: String, range: UsageRange, host: String?, nowMs: Long = System.currentTimeMillis()): UsageSummary? {
        val profile = when (device) {
            DemoData.studio.device -> studio
            DemoData.laptop.device -> laptop
            else -> return null
        }
        val hourly = range == UsageRange.DAY
        val bucketMs = if (hourly) HOUR_MS else DAY_MS
        val count = when (range) {
            UsageRange.DAY -> 24
            UsageRange.WEEK -> 7
            UsageRange.MONTH -> 30
            UsageRange.QUARTER -> 90
        }
        val hostShare = host?.let { id -> profile.machines.firstOrNull { it.first.id == id }?.second ?: 0.0 } ?: 1.0
        val perBucket = profile.tokensPerDay * hostShare / (if (hourly) 24.0 else 1.0)
        val firstStart = (nowMs / bucketMs) * bucketMs - (count - 1) * bucketMs
        val random = Lcg(device.hashCode().toLong() * 31L + range.ordinal)

        val series = (0 until count).map { index ->
            val start = firstStart + index * bucketMs
            val quiet = if (hourly) index % 24 in 1..6 else index % 7 == 5
            val agents = if (quiet || perBucket <= 0.0) {
                emptyList()
            } else {
                profile.agents.map { agent ->
                    val tokens = (perBucket * agent.weight * (0.35 + random.next() * 1.3)).toLong()
                    UsageAgentAmount(agent.key, tokens, tokens * agent.usdPerMillion / 1_000_000.0)
                }
            }
            UsageSeriesPoint(start, agents)
        }

        val agentTotals = profile.agents.map { agent ->
            val tokens = series.sumOf { point -> point.agents.filter { it.agent == agent.key }.sumOf { it.tokens } }
            val cost = series.sumOf { point -> point.agents.filter { it.agent == agent.key }.sumOf { it.cost } }
            UsageShare(agent.key, agent.key, null, tokens, cost, priced = agent.usdPerMillion > 0.0)
        }
        val processed = agentTotals.sumOf { it.tokens }
        val totalCost = agentTotals.sumOf { it.cost }
        val active = series.count { it.agents.isNotEmpty() }.toLong()
        val totals = totalsFor(processed, totalCost, agentTotals.filter { !it.priced }.sumOf { it.tokens }, active * profile.sessionsPerDay, active)

        val models = profile.agents.flatMap { agent ->
            val share = agentTotals.first { it.key == agent.key }
            agent.models.map { (model, part) ->
                UsageShare(model, model, agent.key, (share.tokens * part).toLong(), share.cost * part, share.priced)
            }
        }
        val machines = profile.machines.map { it.first }
        val hosts = profile.machines.filter { host == null || it.first.id == host }.map { (machine, part) ->
            val scale = if (host == null) part else 1.0
            UsageShare(machine.id, machine.label, null, (processed * scale).toLong(), totalCost * scale, true)
        }
        val projects = profile.projects.map { (name, part) ->
            UsageShare(name, name, null, (processed * part).toLong(), totalCost * part, true)
        }
        val sessions = (0 until minOf(6, totals.sessions.toInt())).map { index ->
            val agent = profile.agents[index % profile.agents.size]
            val part = 0.18 / (index + 1)
            UsageSessionRow(
                id = "demo-session-$index",
                title = titles[index % titles.size].ifEmpty { null },
                agent = agent.key,
                host = hosts.firstOrNull()?.label,
                project = profile.projects[index % profile.projects.size].first,
                startedAt = nowMs - (index + 2) * HOUR_MS,
                updatedAt = nowMs - index * HOUR_MS,
                tokens = (processed * part).toLong(),
                cost = totalCost * part,
            )
        }

        return UsageSummary(
            range = range.wire,
            since = firstStart,
            until = firstStart + count * bucketMs,
            bucket = if (hourly) "hour" else "day",
            totals = totals,
            previous = totalsFor((processed * 0.89).toLong(), totalCost * 0.86, 0L, totals.sessions * 9 / 10, active),
            series = series,
            agents = agentTotals.sortedWith(compareByDescending<UsageShare> { it.cost }.thenByDescending { it.tokens }),
            models = models.sortedWith(compareByDescending<UsageShare> { it.cost }.thenByDescending { it.tokens }),
            hosts = hosts.sortedWith(compareByDescending<UsageShare> { it.cost }.thenByDescending { it.tokens }),
            projects = projects,
            sessions = sessions,
            machines = machines,
        )
    }

    private fun totalsFor(processed: Long, cost: Double, unpriced: Long, sessions: Long, active: Long): UsageTotals {
        val input = (processed * 0.0045).toLong()
        val write5m = (processed * 0.001).toLong()
        val write1h = (processed * 0.012).toLong()
        val output = (processed * 0.003).toLong()
        return UsageTotals(
            tokens = UsageTokenCounts(
                input = input,
                cacheWrite5m = write5m,
                cacheWrite1h = write1h,
                cacheRead = processed - input - write5m - write1h - output,
                output = output,
                reasoning = output / 8,
            ),
            processed = processed,
            cost = UsageCostBreakdown(
                input = cost * 0.055,
                cacheWrite = cost * 0.237,
                cacheRead = cost * 0.548,
                output = cost * 0.16,
            ),
            fastCost = cost * 0.021,
            fastPremium = cost * 0.0105,
            cacheSavings = cost * 0.548 * 9.0,
            unpriced = unpriced,
            sessions = sessions,
            active = active,
        )
    }

    /** A tiny deterministic generator so demo charts look the same on every visit. */
    private class Lcg(seed: Long) {
        private var state = seed xor 0x5DEECE66DL

        fun next(): Double {
            state = (state * 0x5DEECE66DL + 0xBL) and ((1L shl 48) - 1)
            return (state ushr 17).toDouble() / (1L shl 31).toDouble()
        }
    }
}
