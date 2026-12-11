package org.sheprd.luau

import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.decodeFromJsonElement

/** What a component's source, `update`, or `view` did wrong, as it reads to the person. */
class ComponentException(message: String, cause: Throwable? = null) : Exception(message, cause)

/** What one call into a component may use. */
internal data class Limits(
    /** Interrupt checks: one per loop turn and call, roughly. */
    val interrupts: Long = 400_000,
    val memory: Long = 4L * 1024 * 1024,
    /** Wall time, which the checks do not bound when each does much. */
    val milliseconds: Long = 2_000,
)

/**
 * One chat component in its own sandboxed Luau state: the shared kit
 * (`design/components/kit.luau`), then the component's source. Use it from
 * one thread, with a stack of [ComponentWorker.STACK] bytes, and [close] it.
 */
internal class Component private constructor(private var handle: Long) : AutoCloseable {
    /** Hands [msg] to the component's `update` and returns what it asks for. */
    fun update(msg: JsonElement): List<Effect> = decoded { updateJson(msg) }

    /** What the component draws now, or null for nothing. */
    fun view(): Node? = decoded { viewJson() }

    internal fun updateJson(msg: JsonElement): JsonArray = value(LuauNative.update(open(), Wire.encode(msg))) as JsonArray

    internal fun viewJson(): JsonElement = value(LuauNative.view(open()))

    override fun close() {
        if (handle != 0L) LuauNative.close(handle)
        handle = 0
    }

    private fun open(): Long = handle.also { check(it != 0L) { "The component is closed" } }

    private inline fun <reified T> decoded(value: () -> JsonElement): T = try {
        json.decodeFromJsonElement<T>(value())
    } catch (e: SerializationException) {
        throw ComponentException("The component's view cannot be read", e)
    }

    companion object {
        private val json = Json {
            ignoreUnknownKeys = true
            allowSpecialFloatingPointValues = true
        }

        private val kit: ByteArray by lazy {
            checkNotNull(Component::class.java.getResourceAsStream("/org/sheprd/luau/kit.luau")) { "The kit is not packaged" }
                .use { it.readBytes() }
        }

        /** Runs [source] and its `init`. Throws [ComponentException] when either fails. */
        fun load(source: String, limits: Limits = Limits()): Component {
            val handle = LuauNative.open(limits.memory, limits.interrupts, limits.milliseconds)
            if (handle == 0L) throw ComponentException("There is not enough memory to run the component")
            val component = Component(handle)
            try {
                value(LuauNative.load(handle, kit, source.toByteArray()))
            } catch (e: ComponentException) {
                component.close()
                throw e
            }
            return component
        }

        private fun value(result: ByteArray): JsonElement = when {
            result[0].toInt() != 0 -> throw ComponentException(String(result, 1, result.size - 1))
            result.size == 1 -> JsonNull
            else -> Wire.decode(result, from = 1)
        }
    }
}
