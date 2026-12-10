package org.sheprd.remote.data

import org.sheprd.model.DemoUsageSummary
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary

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
