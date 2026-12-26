package org.sheprd.remote.ui.chat

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.Composable
import androidx.compose.runtime.RememberObserver
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.graphics.painter.Painter
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.ChatImage
import org.sheprd.model.PictureType
import org.sheprd.remote.ui.design.Pill
import org.sheprd.remote.ui.design.PillStyle
import org.sheprd.remote.ui.design.rememberReduceMotion
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import kotlin.math.roundToInt

/** The largest picture file read into memory to play; a larger one stays a still. */
private const val MAX_ANIMATION_BYTES = 32L * 1024 * 1024

/** Whether a picture of this type may hold more than one frame Android plays. */
internal fun mayAnimate(mimeType: String): Boolean = PictureType.label(mimeType) in setOf("GIF", "WebP")

/**
 * The animation in a picture file's `bytes`, looping without end whatever
 * repeat count the file gives, or null for a still or a file that does not
 * decode. Frames are decoded as they play, no larger than `maxSide` pixels
 * on the longest side. Call off the main thread.
 */
internal fun decodeAnimation(bytes: ByteArray, maxSide: Int): AnimatedImageDrawable? = try {
    val drawable = ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
        // A still is not wanted here, so it is decoded as small as can be.
        val (width, height) = if (info.isAnimated) {
            PictureDecoding.fittedSize(info.size.width, info.size.height, maxSide)
        } else {
            1 to 1
        }
        decoder.setTargetSize(width, height)
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
    }
    (drawable as? AnimatedImageDrawable)?.apply { repeatCount = AnimatedImageDrawable.REPEAT_INFINITE }
} catch (_: IOException) {
    null
} catch (_: IllegalArgumentException) {
    null
} catch (_: OutOfMemoryError) {
    null
}

/** [decodeAnimation] of a file, read whole first, as the file may go while it plays. */
internal fun decodeAnimation(file: File, maxSide: Int): AnimatedImageDrawable? = try {
    if (file.length() > MAX_ANIMATION_BYTES) null else decodeAnimation(file.readBytes(), maxSide)
} catch (_: IOException) {
    null
} catch (_: OutOfMemoryError) {
    null
}

/** The animation of a chat's picture once decoded; null for a still, and with Remove animations on. */
@Composable
internal fun rememberAnimation(image: ChatImage, maxSide: Int): AnimatedImageDrawable? {
    val still = rememberReduceMotion() || !mayAnimate(image.mimeType)
    val animation by produceState<AnimatedImageDrawable?>(null, image, maxSide, still) {
        value = null
        if (still) return@produceState
        value = withContext(Dispatchers.Default) { PictureDecoding.bytes(image)?.let { decodeAnimation(it, maxSide) } }
    }
    return animation
}

/** Paints `bitmap`, or `animation` in its place and at its size, playing while composed. */
@Composable
internal fun rememberPicturePainter(bitmap: Bitmap, animation: AnimatedImageDrawable?): Painter = remember(bitmap, animation) {
    if (animation == null) {
        BitmapPainter(bitmap.asImageBitmap())
    } else {
        AnimationPainter(animation, Size(bitmap.width.toFloat(), bitmap.height.toFloat()))
    }
}

/** Plays a drawable's frames from when it is remembered until it is forgotten. */
private class AnimationPainter(private val drawable: AnimatedImageDrawable, override val intrinsicSize: Size) : Painter(), RememberObserver {
    private val handler = Handler(Looper.getMainLooper())

    /** Read while drawing, so each new frame draws again. */
    private var frame by mutableIntStateOf(0)

    // The drawable holds its callback weakly.
    private val callback = object : Drawable.Callback {
        override fun invalidateDrawable(who: Drawable) {
            frame++
        }

        override fun scheduleDrawable(who: Drawable, what: Runnable, `when`: Long) {
            handler.postAtTime(what, `when`)
        }

        override fun unscheduleDrawable(who: Drawable, what: Runnable) {
            handler.removeCallbacks(what)
        }
    }

    override fun onRemembered() {
        drawable.callback = callback
        drawable.start()
    }

    override fun onForgotten() {
        drawable.stop()
        drawable.callback = null
        handler.removeCallbacksAndMessages(null)
    }

    override fun onAbandoned() = onForgotten()

    override fun DrawScope.onDraw() {
        frame
        drawIntoCanvas { canvas ->
            drawable.setBounds(0, 0, size.width.roundToInt(), size.height.roundToInt())
            drawable.draw(canvas.nativeCanvas)
        }
    }
}

/** Says a picture is a GIF, over its corner. */
@Composable
internal fun PictureTypeBadge(mimeType: String, modifier: Modifier = Modifier) {
    val label = PictureType.label(mimeType)
    if (label == "GIF") Pill(label, modifier, style = PillStyle.FILLED, toneSolid = Color.Black.copy(alpha = 0.65f))
}
