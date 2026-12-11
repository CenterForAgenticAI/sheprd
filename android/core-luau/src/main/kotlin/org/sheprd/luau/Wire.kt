package org.sheprd.luau

import java.io.ByteArrayOutputStream
import java.nio.BufferUnderflowException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.double
import kotlinx.serialization.json.doubleOrNull

/**
 * Plain data as it crosses to the VM and back: a tag, then 4-byte lengths
 * and 8-byte numbers, little-endian (`Tag` in `component.h`).
 */
internal object Wire {
    private const val NIL = 0
    private const val FALSE = 1
    private const val TRUE = 2
    private const val NUMBER = 3
    private const val STRING = 4
    private const val LIST = 5
    private const val MAP = 6

    /** The largest whole number a Luau number, a double, holds exactly. */
    private const val MAX_WHOLE = 9_007_199_254_740_992.0

    fun encode(value: JsonElement): ByteArray = ByteArrayOutputStream().also { write(value, it) }.toByteArray()

    fun decode(bytes: ByteArray, from: Int = 0): JsonElement {
        val buffer = ByteBuffer.wrap(bytes, from, bytes.size - from).order(ByteOrder.LITTLE_ENDIAN)
        return try {
            read(buffer)
        } catch (e: BufferUnderflowException) {
            throw ComponentException("The component's view cannot be read", e)
        }
    }

    private fun write(value: JsonElement, out: ByteArrayOutputStream) {
        when (value) {
            JsonNull -> out.write(NIL)
            is JsonPrimitive -> {
                val boolean = value.booleanOrNull
                when {
                    value.isString -> {
                        out.write(STRING)
                        write(value.content, out)
                    }
                    boolean != null -> out.write(if (boolean) TRUE else FALSE)
                    else -> {
                        out.write(NUMBER)
                        out.write(fixed(8).putDouble(value.double).array())
                    }
                }
            }
            is JsonArray -> {
                out.write(LIST)
                out.write(fixed(4).putInt(value.size).array())
                value.forEach { write(it, out) }
            }
            is JsonObject -> {
                out.write(MAP)
                out.write(fixed(4).putInt(value.size).array())
                value.forEach { (key, entry) ->
                    write(key, out)
                    write(entry, out)
                }
            }
        }
    }

    private fun write(text: String, out: ByteArrayOutputStream) {
        val bytes = text.toByteArray()
        out.write(fixed(4).putInt(bytes.size).array())
        out.write(bytes)
    }

    private fun fixed(size: Int): ByteBuffer = ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN)

    private fun read(buffer: ByteBuffer): JsonElement = when (val tag = buffer.get().toInt()) {
        NIL -> JsonNull
        FALSE -> JsonPrimitive(false)
        TRUE -> JsonPrimitive(true)
        NUMBER -> number(buffer.getDouble())
        STRING -> JsonPrimitive(text(buffer))
        LIST -> JsonArray(List(buffer.getInt()) { read(buffer) })
        MAP -> JsonObject(buildMap { repeat(buffer.getInt()) { put(text(buffer), read(buffer)) } })
        else -> throw ComponentException("The component's view cannot be read: $tag")
    }

    private fun text(buffer: ByteBuffer): String {
        val bytes = ByteArray(buffer.getInt())
        buffer.get(bytes)
        return String(bytes)
    }

    /** Whole numbers as integers, so 4 reads "4" wherever it is written. */
    private fun number(value: Double): JsonPrimitive =
        if (value % 1.0 == 0.0 && value in -MAX_WHOLE..MAX_WHOLE) JsonPrimitive(value.toLong()) else JsonPrimitive(value)
}

/** [value]'s number, or null when it is not a finite one. */
internal fun finite(value: JsonPrimitive): Double? = value.doubleOrNull?.takeIf { it.isFinite() }
