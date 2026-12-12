package org.sheprd.remote.data

import org.sheprd.model.DemoUsageSummary
import org.sheprd.model.DemoYouSummary
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.model.YouCardDesign
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary

/** Reads [device]'s token and cost activity over [range], or the demo data in demo mode. */
suspend fun FleetController.loadUsageActivity(
    device: String,
    range: UsageRange,
    tzMinutes: Int,
    host: String?,
): Result<UsageSummary> = runCatching {
    if (state.value.demoMode) {
        return@runCatching DemoUsageSummary.forDevice(device, range, host) ?: UsageSummary(range = range.wire)
    }
    val (client, bearer) = sessionFor(device)
    client.usageActivity(bearer, range.wire, tzMinutes, host)
}

/** Reads your prompting habits on [device] over [range], or the demo data in demo mode. */
suspend fun FleetController.loadUsageYou(device: String, range: YouRange, tzMinutes: Int): Result<YouSummary> = runCatching {
    if (state.value.demoMode) {
        return@runCatching DemoYouSummary.forDevice(device, range) ?: YouSummary(range = range.wire)
    }
    val (client, bearer) = sessionFor(device)
    client.usageYou(bearer, range.wire, tzMinutes)
}

/** Fetches the computer-drawn You card for [range] in [design] as PNG bytes; demo mode has no computer to ask. */
suspend fun FleetController.loadUsageYouCard(device: String, range: YouRange, tzMinutes: Int, design: YouCardDesign): Result<ByteArray> =
    runCatching {
        val (client, bearer) = sessionFor(device)
        client.usageYouCard(bearer, range.wire, tzMinutes, design.wire)
    }
