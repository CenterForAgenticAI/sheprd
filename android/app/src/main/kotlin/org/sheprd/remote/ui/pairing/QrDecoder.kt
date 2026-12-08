package org.sheprd.remote.ui.pairing

import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.GlobalHistogramBinarizer
import com.google.zxing.common.HybridBinarizer
import java.nio.ByteBuffer

/**
 * Decodes QR codes from CameraX YUV_420_888 luminance planes, respecting [rowStride] and
 * [pixelStride] so hardware-aligned camera buffers (common on Pixel / Tensor devices) do not
 * shear scanlines before ZXing runs.
 */
class QrDecoder {
    private val reader = MultiFormatReader().apply {
        setHints(
            mapOf(
                DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                DecodeHintType.TRY_HARDER to true,
                DecodeHintType.ALSO_INVERTED to true,
                DecodeHintType.CHARACTER_SET to "UTF-8",
            ),
        )
    }

    private var packedBuffer: ByteArray = ByteArray(0)

    /**
     * Decodes a QR payload from a Y-plane [buffer] of dimensions [width] x [height] with
     * [rowStride] and [pixelStride]. Returns null when no QR code is present in the frame.
     */
    fun decodeYPlane(
        buffer: ByteBuffer,
        width: Int,
        height: Int,
        rowStride: Int,
        pixelStride: Int,
    ): String? {
        if (width <= 0 || height <= 0 || rowStride <= 0 || pixelStride <= 0) return null
        val packed = packLuminance(buffer, width, height, rowStride, pixelStride) ?: return null
        return decodePacked(packed, width, height)
    }

    internal fun packLuminance(
        buffer: ByteBuffer,
        width: Int,
        height: Int,
        rowStride: Int,
        pixelStride: Int,
    ): ByteArray? {
        val needed = width * height
        if (packedBuffer.size != needed) {
            packedBuffer = ByteArray(needed)
        }
        val out = packedBuffer
        val dup = buffer.duplicate()
        val startPos = dup.position()
        val limit = dup.limit()

        if (pixelStride == 1 && rowStride == width) {
            if (limit - startPos < needed) return null
            dup.get(out, 0, needed)
            return out
        }

        if (pixelStride == 1) {
            for (row in 0 until height) {
                val rowStart = startPos + row * rowStride
                if (rowStart + width > limit) return null
                dup.position(rowStart)
                dup.get(out, row * width, width)
            }
            return out
        }

        val lastRowLastPixel = startPos + (height - 1) * rowStride + (width - 1) * pixelStride
        if (lastRowLastPixel >= limit) return null
        for (row in 0 until height) {
            val rowStart = startPos + row * rowStride
            val dstRow = row * width
            for (col in 0 until width) {
                out[dstRow + col] = dup.get(rowStart + col * pixelStride)
            }
        }
        return out
    }

    internal fun decodePacked(luminance: ByteArray, width: Int, height: Int): String? {
        val source = PlanarYUVLuminanceSource(
            luminance,
            width,
            height,
            0,
            0,
            width,
            height,
            false,
        )
        return tryDecode(BinaryBitmap(HybridBinarizer(source)))
            ?: tryDecode(BinaryBitmap(GlobalHistogramBinarizer(source)))
    }

    private fun tryDecode(bitmap: BinaryBitmap): String? = try {
        reader.decodeWithState(bitmap).text
    } catch (_: Exception) {
        null
    } finally {
        reader.reset()
    }
}
