package org.sheprd.remote.system

/**
 * The status bar chip text of the Android 16 Live Update while agents work. It never names a
 * chat or computer, because the chip shows even when the notification's details are private,
 * and stays short because the system truncates long chip text.
 */
internal fun liveUpdateChipText(workingCount: Int): String =
    if (workingCount > 1) "$workingCount busy" else "Working"
