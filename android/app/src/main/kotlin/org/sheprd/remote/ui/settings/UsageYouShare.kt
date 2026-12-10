package org.sheprd.remote.ui.settings

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.content.FileProvider
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.YouFormat
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.loadUsageYouCard
import org.sheprd.remote.net.RemoteStatusException
import java.io.File

private const val X_PACKAGE = "com.twitter.android"

/** Why sharing the You card did not open a share target. */
internal sealed interface YouShareFailure {
    /** The computer predates `/api/v2/usage/you/card` (HTTP 404). */
    data object TooOld : YouShareFailure

    data class Failed(val message: String) : YouShareFailure
}

/**
 * Fetches the computer-drawn card for [range] (or the bundled demo card),
 * writes it to the shared cache folder, and hands it to X when installed,
 * otherwise to the system share sheet. Returns null once a target opened.
 */
internal suspend fun shareYouCard(
    context: Context,
    fleet: FleetController,
    device: String,
    range: YouRange,
    summary: YouSummary,
): YouShareFailure? {
    val bytes = try {
        if (fleet.state.value.demoMode) {
            withContext(Dispatchers.IO) { context.resources.openRawResource(R.raw.you_card_demo).use { it.readBytes() } }
        } else {
            fleet.loadUsageYouCard(device, range, phoneUtcOffsetMinutes()).getOrThrow()
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: RemoteStatusException) {
        return if (e.statusCode == 404) YouShareFailure.TooOld else YouShareFailure.Failed(e.message ?: "Could not get the card")
    } catch (e: Exception) {
        return YouShareFailure.Failed(e.message ?: "Could not get the card")
    }
    val file = try {
        withContext(Dispatchers.IO) {
            val dir = File(context.cacheDir, "shared").apply { mkdirs() }
            File(dir, "sheprd-you-${range.wire}.png").apply { writeBytes(bytes) }
        }
    } catch (e: Exception) {
        return YouShareFailure.Failed("Could not save the card: ${e.message ?: "storage error"}")
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val send = Intent(Intent.ACTION_SEND).apply {
        type = "image/png"
        putExtra(Intent.EXTRA_STREAM, uri)
        putExtra(Intent.EXTRA_TEXT, YouFormat.shareText(summary, range))
        clipData = ClipData.newRawUri("", uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    if (isInstalled(context, X_PACKAGE)) {
        try {
            context.startActivity(Intent(send).setPackage(X_PACKAGE))
            return null
        } catch (_: ActivityNotFoundException) {
            // X is installed but does not take images this way; fall back to the share sheet.
        }
    }
    return try {
        context.startActivity(Intent.createChooser(send, "Share on X"))
        null
    } catch (e: ActivityNotFoundException) {
        YouShareFailure.Failed("No app can share the card")
    }
}

private fun isInstalled(context: Context, packageName: String): Boolean = try {
    context.packageManager.getPackageInfo(packageName, 0)
    true
} catch (_: PackageManager.NameNotFoundException) {
    false
}
