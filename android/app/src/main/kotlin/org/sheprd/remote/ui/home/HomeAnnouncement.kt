package org.sheprd.remote.ui.home

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Report
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import kotlinx.coroutines.delay
import org.sheprd.remote.data.Announcement
import org.sheprd.remote.data.AnnouncementLevel
import org.sheprd.remote.data.AnnouncementsController
import org.sheprd.remote.ui.design.BannerCard
import org.sheprd.remote.ui.design.Toast
import org.sheprd.remote.ui.design.ToastLead
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.rememberReduceMotion

/** How long the Undo offer stays after a message is closed. */
private const val UNDO_MILLIS = 8_000L

/**
 * The announcement Home draws: the controller's message, held while its card
 * leaves so the exit can play, and whether the card is showing.
 */
@Stable
class ShownAnnouncement internal constructor() {
    var displayed: Announcement? by mutableStateOf(null)
        internal set
    internal val visibility = MutableTransitionState(false)
}

/** Follows [controller]'s message, keeping it drawn until its card has left. */
@Composable
fun rememberShownAnnouncement(controller: AnnouncementsController): ShownAnnouncement {
    val message by controller.message.collectAsState()
    val shown = remember { ShownAnnouncement() }
    LaunchedEffect(message) {
        message?.let { shown.displayed = it }
        shown.visibility.targetState = message != null
    }
    LaunchedEffect(shown) {
        snapshotFlow { shown.visibility.isIdle && !shown.visibility.currentState }
            .collect { gone -> if (gone) shown.displayed = null }
    }
    return shown
}

/**
 * The maintainer's message as a [BannerCard], tinted and drawn with a glyph
 * for its level, with its link as the one action and a close button.
 */
@Composable
fun HomeAnnouncement(
    shown: ShownAnnouncement,
    onOpenLink: (String) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val message = shown.displayed ?: return
    val still = rememberReduceMotion()
    AnimatedVisibility(
        visibleState = shown.visibility,
        enter = if (still) fadeIn(tween(Tokens.Motion.quickMillis)) else expandVertically(spring(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = Spring.StiffnessMediumLow)) + fadeIn(tween(Tokens.Motion.arriveMillis)),
        exit = if (still) fadeOut(tween(Tokens.Motion.quickMillis)) else shrinkVertically(tween(Tokens.Motion.arriveMillis)) + fadeOut(tween(Tokens.Motion.quickMillis)),
    ) {
        AnnouncementCard(message, onOpenLink, onClose, modifier)
    }
}

@Composable
internal fun AnnouncementCard(
    message: Announcement,
    onOpenLink: (String) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val style = levelStyle(message.level)
    val link = message.link
    BannerCard(
        icon = style.icon,
        tone = style.tone,
        title = message.title,
        body = message.body,
        modifier = modifier,
        actionLabel = link?.label,
        onAction = link?.let { { onOpenLink(it.url) } },
        onDismiss = onClose,
        dismissLabel = "Close message",
        iconLabel = style.spoken,
    )
}

/** "Message closed" with Undo, above the navigation, for a few seconds after a close. */
@Composable
fun AnnouncementUndoToast(controller: AnnouncementsController, modifier: Modifier = Modifier) {
    val closed by controller.closed.collectAsState()
    var last by remember { mutableStateOf<Announcement?>(null) }
    LaunchedEffect(closed) {
        val now = closed ?: return@LaunchedEffect
        last = now
        delay(UNDO_MILLIS)
        controller.forgetUndo()
    }
    val still = rememberReduceMotion()
    AnimatedVisibility(
        visible = closed != null,
        modifier = modifier,
        enter = if (still) fadeIn(tween(Tokens.Motion.quickMillis)) else slideInVertically(tween(Tokens.Motion.arriveMillis)) { it / 2 } + fadeIn(),
        exit = if (still) fadeOut(tween(Tokens.Motion.quickMillis)) else slideOutVertically(tween(Tokens.Motion.quickMillis)) { it / 2 } + fadeOut(),
    ) {
        Toast(
            title = "Message closed",
            lead = ToastLead.Glyph(Icons.Rounded.Close, MaterialTheme.colorScheme.onSurfaceVariant),
            modifier = Modifier.padding(horizontal = Tokens.Space.xl),
            detail = last?.title,
            actionLabel = "Undo",
            onAction = controller::undo,
        )
    }
}

private class LevelStyle(val icon: ImageVector, val tone: Color, val spoken: String)

@Composable
private fun levelStyle(level: AnnouncementLevel): LevelStyle = when (level) {
    AnnouncementLevel.INFO -> LevelStyle(Icons.Rounded.Info, MaterialTheme.colorScheme.primary, "Information")
    AnnouncementLevel.WARNING -> LevelStyle(Icons.Rounded.Warning, Tokens.Tone.held.current, "Warning")
    AnnouncementLevel.CRITICAL -> LevelStyle(Icons.Rounded.Report, MaterialTheme.colorScheme.error, "Critical")
}
