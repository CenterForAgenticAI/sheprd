package org.sheprd.remote.data

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import java.io.ByteArrayOutputStream
import org.sheprd.model.LibraryItem

/** Draws the demo's Library pictures, a forecast card and a web page, rather than shipping them. */
internal object DemoLibraryArt {
    /** The item's picture as a PNG file's bytes. */
    fun png(item: LibraryItem, width: Int): ByteArray =
        ByteArrayOutputStream().also { picture(item, width).compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()

    private fun picture(item: LibraryItem, width: Int): Bitmap {
        val page = item.repository == "website"
        val height = if (page) width * 3 / 4 else width * 5 / 4
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val unit = width / 100f
        val seed = item.id.last().digitToIntOrNull() ?: 0
        if (page) drawPage(canvas, unit, dark = seed % 2 == 0) else drawForecast(canvas, unit, seed)
        return bitmap
    }

    private fun drawForecast(canvas: Canvas, unit: Float, seed: Int) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        val (top, bottom) = listOf(
            "#2F7CF6" to "#8EC5FF", "#1A2440" to "#5B5BD6", "#E67E22" to "#F6C177", "#109384" to "#8BE0CF",
        )[seed % 4].let { Color.parseColor(it.first) to Color.parseColor(it.second) }
        paint.shader = LinearGradient(0f, 0f, 0f, canvas.height.toFloat(), top, bottom, Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)
        paint.shader = null
        paint.color = Color.argb(235, 255, 255, 255)
        canvas.drawRoundRect(10 * unit, 22 * unit, 90 * unit, 104 * unit, 8 * unit, 8 * unit, paint)
        paint.color = Color.parseColor("#F5B301")
        canvas.drawCircle(27 * unit, 39 * unit, 8 * unit, paint)
        paint.color = Color.parseColor("#1D2330")
        paint.textSize = 15 * unit
        paint.isFakeBoldText = true
        canvas.drawText("21°", 42 * unit, 44 * unit, paint)
        listOf(34f, 52f, 44f, 66f, 58f, 40f, 48f).forEachIndexed { day, size ->
            paint.color = if ((day + seed) % 3 == 0) Color.parseColor("#E67E22") else Color.parseColor("#2F7CF6")
            val left = (17 + day * 10) * unit
            canvas.drawRoundRect(left, (98 - size * 0.6f) * unit, left + 6 * unit, 98 * unit, 2 * unit, 2 * unit, paint)
        }
    }

    private fun drawPage(canvas: Canvas, unit: Float, dark: Boolean) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        val ink = Color.parseColor(if (dark) "#E6EDF3" else "#1D2330")
        val quiet = Color.parseColor(if (dark) "#3A4254" else "#D5DBE7")
        canvas.drawColor(Color.parseColor(if (dark) "#131720" else "#FDFEFF"))
        paint.color = ink
        paint.isFakeBoldText = true
        paint.textSize = 7 * unit
        canvas.drawText("Your forecast,", 8 * unit, 20 * unit, paint)
        canvas.drawText("at a glance.", 8 * unit, 29 * unit, paint)
        paint.color = Color.parseColor("#2F7CF6")
        canvas.drawRoundRect(8 * unit, 35 * unit, 32 * unit, 42 * unit, 4 * unit, 4 * unit, paint)
        paint.color = quiet
        for (card in 0..2) {
            val left = (8 + card * 29) * unit
            canvas.drawRoundRect(left, 50 * unit, left + 26 * unit, 69 * unit, 3 * unit, 3 * unit, paint)
        }
    }
}
