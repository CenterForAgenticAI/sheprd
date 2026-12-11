package org.sheprd.luau

import java.io.File

/**
 * The bridge to the Luau VM (`src/main/cpp/jni.cpp`). A handle is one
 * component's state, used by one thread at a time and closed once. Results
 * are a status byte, 0 when it went well, then the value ([Wire]) or the
 * error's text.
 */
internal object LuauNative {
    init {
        // Unit tests run on the host JVM, with the library built for it.
        val host = System.getProperty("sheprd.luau.library")
        if (host != null) System.load(File(host).absolutePath) else System.loadLibrary("sheprd_luau")
    }

    /** A new state, or 0 when there is no memory for one. */
    external fun open(memory: Long, interrupts: Long, milliseconds: Long): Long
    external fun close(handle: Long)
    external fun load(handle: Long, kit: ByteArray, source: ByteArray): ByteArray
    external fun update(handle: Long, msg: ByteArray): ByteArray
    external fun view(handle: Long): ByteArray
}
