package org.sheprd.remote.ui.pairing

import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import org.junit.Assert.assertEquals
import org.junit.Test
import java.nio.ByteBuffer

class QrDecoderTest {
    private val sampleLink =
        "https://10.0.0.19:7443/pair#t=MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY&fp=0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF"

    private fun renderQrLuminance(text: String, width: Int, height: Int, inverted: Boolean = false): ByteArray {
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, width, height)
        val dark = if (inverted) 240.toByte() else 16.toByte()
        val light = if (inverted) 16.toByte() else 240.toByte()
        return ByteArray(width * height) { idx ->
            val x = idx % width
            val y = idx / width
            if (matrix.get(x, y)) dark else light
        }
    }

    @Test
    fun decodesStridedYuvPlaneWithTruncatedLastRowPadding() {
        val width = 400
        val height = 400
        val rowStride = 448 // hardware 64-byte alignment padding like Pixel CameraX
        val packed = renderQrLuminance(sampleLink, width, height)

        // Android Camera2/CameraX buffers often omit trailing stride padding on the last row.
        val stridedSize = (height - 1) * rowStride + width
        val strided = ByteArray(stridedSize) { 0x5A }
        for (row in 0 until height) {
            System.arraycopy(packed, row * width, strided, row * rowStride, width)
        }

        val decoder = QrDecoder()
        val decoded = decoder.decodeYPlane(
            buffer = ByteBuffer.wrap(strided),
            width = width,
            height = height,
            rowStride = rowStride,
            pixelStride = 1,
        )
        assertEquals(sampleLink, decoded)
    }

    @Test
    fun decodesInvertedQrFromDarkModeScreen() {
        val width = 400
        val height = 400
        val packed = renderQrLuminance(sampleLink, width, height, inverted = true)

        val decoder = QrDecoder()
        val decoded = decoder.decodeYPlane(
            buffer = ByteBuffer.wrap(packed),
            width = width,
            height = height,
            rowStride = width,
            pixelStride = 1,
        )
        assertEquals(sampleLink, decoded)
    }

    @Test
    fun decodesWithPixelStrideTwo() {
        val width = 360
        val height = 360
        val pixelStride = 2
        val rowStride = width * pixelStride + 32
        val packed = renderQrLuminance(sampleLink, width, height)

        val buf = ByteArray(height * rowStride)
        for (row in 0 until height) {
            for (col in 0 until width) {
                buf[row * rowStride + col * pixelStride] = packed[row * width + col]
            }
        }

        val decoder = QrDecoder()
        val decoded = decoder.decodeYPlane(
            buffer = ByteBuffer.wrap(buf),
            width = width,
            height = height,
            rowStride = rowStride,
            pixelStride = pixelStride,
        )
        assertEquals(sampleLink, decoded)
    }
}
