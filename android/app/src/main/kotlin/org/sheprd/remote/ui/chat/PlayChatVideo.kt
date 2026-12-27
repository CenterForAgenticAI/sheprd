package org.sheprd.remote.ui.chat

import android.content.Context
import android.graphics.SurfaceTexture
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.sheprd.model.ChatVideo
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryItem
import org.sheprd.model.PaneKey
import org.sheprd.model.videoTime
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.LibraryFile
import org.sheprd.remote.ui.components.openLocalFile
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.VideoBar
import org.sheprd.remote.ui.design.VideoPlayerCard
import org.sheprd.remote.ui.design.VideoPosterCard
import org.sheprd.remote.ui.design.videoCardRatio
import org.sheprd.remote.ui.library.LibraryWords

/** A video an agent sent, in its reply: a poster until tapped, then the player in its place. */
@Composable
internal fun PlayChatVideo(video: ChatVideo, entry: Long, fleet: FleetController, pane: PaneKey, epoch: String?, onOpenLink: (String) -> Unit) {
    val key = remember(pane, entry, video) { ChatVideoKey(pane, entry, video) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var step by remember(key) { mutableStateOf<String?>(null) }
    var opening by remember(key) { mutableStateOf(false) }
    var problem by remember(key) { mutableStateOf<String?>(null) }
    val clip = ChatVideos.clips[key]
    val still = ChatVideos.stills[key]

    // The poster is a nicety: what keeps it away shows only on a tap.
    LaunchedEffect(key, epoch) {
        if (ChatVideos.stills[key] != null) return@LaunchedEffect
        try {
            ChatVideos.still(key, ChatVideos.clip(key, epoch, fleet), fleet)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
        }
    }

    val playback = ChatVideos.playing?.takeIf { it.key == key }
    if (playback != null) {
        val ratio = videoCardRatio(still?.image?.width, still?.image?.height)
        VideoPlayerCard(
            title = video.title,
            ratio = ratio,
            millis = playback.millis,
            lengthMillis = playback.length,
            playing = playback.isPlaying,
            waiting = playback.isWaiting && playback.isPlaying,
            problem = playback.problem,
            onToggle = playback::toggle,
            onScrub = playback::scrub,
            onScrubbed = playback::scrubbed,
            onExpand = { playback.isFullScreen = true },
        ) {
            if (!playback.isFullScreen) MoviePicture(playback, still?.image?.let { it.width.toFloat() / it.height } ?: ratio)
        }
        if (playback.isFullScreen) {
            FullScreenVideo(playback, still?.image?.let { it.width.toFloat() / it.height } ?: ratio) { playback.isFullScreen = false }
        }
        return
    }
    VideoPosterCard(
        title = video.title,
        detail = step ?: video.detail,
        size = clip?.size,
        image = remember(still) { still?.image?.asImageBitmap() },
        lengthMillis = still?.millis,
        opening = opening,
        problem = problem,
        onPlay = {
            opening = true
            problem = null
            scope.launch {
                try {
                    val found = ChatVideos.clip(key, epoch, fleet)
                    val shared = video.shared
                    when {
                        found.streams -> ChatVideos.play(context, key, found, fleet)
                        shared != null -> onOpenLink("sheprd://file/${shared.id}")
                        found.item != null -> problem = downloadWhole(context, fleet, pane.device, found.item) { step = it }
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (error: Exception) {
                    problem = error.message ?: "Couldn’t open video."
                } finally {
                    opening = false
                    step = null
                }
            }
        },
    )
}

/** Stops [pane]'s video when the person leaves the chat; turning the phone is not leaving. */
@Composable
internal fun ChatVideosOf(pane: PaneKey) {
    val activity = LocalActivity.current
    DisposableEffect(pane) {
        onDispose { if (activity?.isChangingConfigurations != true) ChatVideos.leave(pane) }
    }
}

/** From a computer too old to send a part of a file. Answers what went wrong. */
private suspend fun downloadWhole(context: Context, fleet: FleetController, device: String, item: LibraryItem, onStep: (String) -> Unit): String? {
    var problem: String? = null
    onStep("Downloading video…")
    fleet.library.files.withFile(
        LibraryEntry(item, listOf(device)),
        handoff = true,
        onProgress = { read, total -> onStep(LibraryWords.progress(read, total)) },
    ) { result ->
        problem = if (result is LibraryFile.Ready) {
            if (openLocalFile(context, result.file, item.fileName)) null else "Couldn’t open video."
        } else {
            LibraryWords.problem(item, result)
        }
    }
    return problem
}

/** Gives [playback] the view's surface while it has one. */
internal fun moviePictureListener(playback: ChatVideoPlayback) = object : TextureView.SurfaceTextureListener {
    private var surface: Surface? = null

    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
        surface = Surface(texture).also(playback::show)
    }

    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
        surface?.let {
            playback.hide(it)
            it.release()
        }
        surface = null
        return true
    }

    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) = Unit
    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit
}

/** The picture of a player, without controls. */
@Composable
private fun MoviePicture(playback: ChatVideoPlayback, ratio: Float) {
    AndroidView(
        factory = { context ->
            TextureView(context).apply {
                isOpaque = false
                surfaceTextureListener = moviePictureListener(playback)
            }
        },
        modifier = Modifier.aspectRatio(ratio),
    )
}

@Composable
private fun FullScreenVideo(playback: ChatVideoPlayback, ratio: Float, onDismiss: () -> Unit) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        var controls by remember { mutableStateOf(true) }
        Box(
            Modifier.fillMaxSize().background(Color.Black).clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClickLabel = "Show or hide controls",
            ) { controls = !controls },
            contentAlignment = Alignment.Center,
        ) {
            MoviePicture(playback, ratio)
            if (playback.isWaiting && playback.isPlaying) CircularProgressIndicator(color = Color.White)
            if (controls || playback.problem != null) {
                Box(Modifier.fillMaxSize().safeDrawingPadding()) {
                    Row(Modifier.align(Alignment.TopStart).padding(Tokens.Space.m), verticalAlignment = Alignment.CenterVertically) {
                        IconButton(onClick = onDismiss) { Icon(Icons.Rounded.Close, contentDescription = "Close", tint = Color.White) }
                        Text(playback.key.video.title, color = Color.White, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.m)) {
                        VideoBar(playback.millis, playback.length, playback::scrub, playback::scrubbed)
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            IconButton(onClick = playback::toggle, enabled = playback.problem == null) {
                                Icon(
                                    if (playback.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                    contentDescription = if (playback.isPlaying) "Pause" else "Play",
                                    tint = Color.White,
                                )
                            }
                            Text(
                                playback.problem ?: "${videoTime(playback.millis)} of ${videoTime(playback.length)}",
                                color = Color.White,
                                style = MaterialTheme.typography.bodyMedium.copy(fontFeatureSettings = "tnum"),
                            )
                        }
                    }
                }
            }
        }
    }
}
