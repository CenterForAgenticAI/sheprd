package org.sheprd.remote.system

import android.graphics.Bitmap
import android.graphics.Matrix
import android.media.ExifInterface

/** How to draw a photo upright: turned clockwise by [degrees], then flipped left to right when [mirrored]. */
internal data class PhotoTurn(val degrees: Int, val mirrored: Boolean)

/** The turn for an EXIF [orientation], or `null` when the photo is already upright or names none. */
internal fun photoTurn(orientation: Int): PhotoTurn? = when (orientation) {
    ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> PhotoTurn(0, mirrored = true)
    ExifInterface.ORIENTATION_ROTATE_180 -> PhotoTurn(180, mirrored = false)
    ExifInterface.ORIENTATION_FLIP_VERTICAL -> PhotoTurn(180, mirrored = true)
    ExifInterface.ORIENTATION_TRANSPOSE -> PhotoTurn(90, mirrored = true)
    ExifInterface.ORIENTATION_ROTATE_90 -> PhotoTurn(90, mirrored = false)
    ExifInterface.ORIENTATION_TRANSVERSE -> PhotoTurn(270, mirrored = true)
    ExifInterface.ORIENTATION_ROTATE_270 -> PhotoTurn(270, mirrored = false)
    else -> null
}

/** [bitmap] turned as [raw]'s EXIF says, since the JPEG made from it carries no EXIF. */
internal fun uprighted(bitmap: Bitmap, raw: ByteArray): Bitmap {
    val orientation = runCatching {
        ExifInterface(raw.inputStream()).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
    }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)
    val turn = photoTurn(orientation) ?: return bitmap
    val matrix = Matrix().apply {
        postRotate(turn.degrees.toFloat())
        if (turn.mirrored) postScale(-1f, 1f)
    }
    val turned = Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
    if (turned !== bitmap) bitmap.recycle()
    return turned
}
