package org.sheprd.remote.ui.design

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.formatByteSize
import org.sheprd.model.videoTime

/** A video's width over its height in a chat: a phone's recording keeps bars at its sides. */
fun videoCardRatio(width: Int?, height: Int?): Float =
    if (width == null || height == null || width <= 0 || height <= 0) 16f / 9 else (width.toFloat() / height).coerceIn(0.9f, 3f)

/**
 * A video at rest: a frame of it under its name and length, played by a tap.
 * While the frame loads, or without one, it stands on a plain fill.
 */
@Composable
fun VideoPosterCard(
    title: String,
    onPlay: () -> Unit,
    modifier: Modifier = Modifier,
    detail: String? = null,
    size: Long? = null,
    image: ImageBitmap? = null,
    lengthMillis: Long? = null,
    opening: Boolean = false,
    problem: String? = null,
) {
    val line = listOfNotNull(detail, size?.takeIf { it > 0 }?.let(::formatByteSize)).joinToString(" · ").ifEmpty { null }
    val length = lengthMillis?.takeIf { it > 0 }?.let(::videoTime)
    val spoken = listOfNotNull("Video, $title", problem, length, line).joinToString(", ")
    val label = if (problem == null) "Play" else "Try again"
    Box(
        modifier
            .fillMaxWidth()
            .aspectRatio(videoCardRatio(image?.width, image?.height))
            .clip(RoundedCornerShape(Tokens.Radius.sm))
            .background(if (image == null) MaterialTheme.colorScheme.surfaceContainerHighest else Color.Black)
            .clickable(enabled = !opening, onClick = onPlay)
            .clearAndSetSemantics {
                contentDescription = spoken
                role = Role.Button
                onClick(label) { onPlay(); true }
            },
    ) {
        if (image != null) Image(image, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize())
        Column(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.8f))))
                .padding(start = Tokens.Space.l, end = Tokens.Space.l, top = Tokens.Space.xxxl, bottom = Tokens.Space.m),
        ) {
            Text(title, color = Color.White, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            (problem ?: line)?.let {
                Text(it, color = Color.White.copy(alpha = 0.8f), style = MaterialTheme.typography.bodySmall, maxLines = if (problem == null) 1 else 2, overflow = TextOverflow.Ellipsis)
            }
        }
        Box(
            Modifier.align(Alignment.Center).size(60.dp).background(Color.Black.copy(alpha = 0.55f), CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            if (opening) {
                CircularProgressIndicator(color = Color.White, strokeWidth = 2.dp, modifier = Modifier.size(Tokens.Icon.xl))
            } else {
                Icon(if (problem == null) Icons.Rounded.PlayArrow else Icons.Rounded.Refresh, contentDescription = null, tint = Color.White, modifier = Modifier.size(Tokens.Size.iconCircle))
            }
        }
        if (length != null) {
            Surface(
                color = Color.Black.copy(alpha = 0.65f),
                contentColor = Color.White,
                shape = RoundedCornerShape(Tokens.Radius.xs),
                modifier = Modifier.align(Alignment.TopEnd).padding(Tokens.Space.m),
            ) {
                Text(
                    length,
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(horizontal = Tokens.Space.s, vertical = Tokens.Space.xxs),
                )
            }
        }
    }
}

/**
 * A video playing in place: its [picture] over a bar to move along it, pause,
 * its name and position, and a button for the full screen.
 */
@Composable
fun VideoPlayerCard(
    title: String,
    ratio: Float,
    millis: Long,
    lengthMillis: Long,
    playing: Boolean,
    onToggle: () -> Unit,
    onScrub: (Long) -> Unit,
    onScrubbed: () -> Unit,
    onExpand: () -> Unit,
    modifier: Modifier = Modifier,
    waiting: Boolean = false,
    problem: String? = null,
    picture: @Composable () -> Unit,
) {
    Surface(shape = RoundedCornerShape(Tokens.Radius.sm), color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = modifier.fillMaxWidth()) {
        Column {
            Box(
                Modifier
                    .fillMaxWidth()
                    .aspectRatio(ratio)
                    .background(Color.Black)
                    .clickable(onClickLabel = if (playing) "Pause" else "Play", onClick = onToggle),
                contentAlignment = Alignment.Center,
            ) {
                picture()
                if (waiting && problem == null) CircularProgressIndicator(color = Color.White)
            }
            Column(Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.s)) {
                VideoBar(millis, lengthMillis, onScrub, onScrubbed)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                    VideoButton(if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, if (playing) "Pause" else "Play", problem == null, onToggle)
                    Column(Modifier.weight(1f)) {
                        Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            problem ?: if (lengthMillis > 0) "${videoTime(millis)} of ${videoTime(lengthMillis)}" else "Loading video…",
                            style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 3,
                        )
                    }
                    VideoButton(Icons.Rounded.Fullscreen, "Full screen", problem == null, onExpand)
                }
            }
        }
    }
}

@Composable
fun VideoBar(millis: Long, lengthMillis: Long, onScrub: (Long) -> Unit, onScrubbed: () -> Unit, modifier: Modifier = Modifier) {
    val length = lengthMillis.coerceAtLeast(1)
    Slider(
        value = millis.coerceIn(0, length).toFloat(),
        onValueChange = { onScrub(it.toLong()) },
        onValueChangeFinished = onScrubbed,
        valueRange = 0f..length.toFloat(),
        enabled = lengthMillis > 0,
        modifier = modifier.fillMaxWidth().height(32.dp).semantics {
            contentDescription = "Position"
            stateDescription = "${videoTime(millis)} of ${videoTime(lengthMillis)}"
        },
    )
}

@Composable
private fun VideoButton(icon: ImageVector, label: String, enabled: Boolean, onClick: () -> Unit) {
    FilledTonalIconButton(onClick = onClick, enabled = enabled, modifier = Modifier.size(Tokens.Size.tapTargetAndroid)) {
        Icon(icon, contentDescription = label, modifier = Modifier.size(Tokens.Icon.lg))
    }
}
