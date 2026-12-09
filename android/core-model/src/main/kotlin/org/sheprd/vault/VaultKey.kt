package org.sheprd.vault

import java.security.SecureRandom

/**
 * The phone's 32-byte vault key, held in memory only while one user action
 * seals or opens values. [close] zeroes it; `use { }` keeps that window short.
 */
class VaultKey(bytes: ByteArray) : AutoCloseable {
    private val material: ByteArray = bytes.copyOf()

    init {
        require(material.size == VaultLimits.KEY_BYTES) { "A vault key is ${VaultLimits.KEY_BYTES} bytes" }
    }

    /** Lends the raw key to [block] without copying; [block] must not keep it. */
    fun <T> withBytes(block: (ByteArray) -> T): T = block(material)

    override fun close() {
        material.fill(0)
    }

    override fun toString(): String = "VaultKey(redacted)"

    companion object {
        fun generate(random: SecureRandom = SecureRandom()): VaultKey {
            val bytes = ByteArray(VaultLimits.KEY_BYTES).also(random::nextBytes)
            return try {
                VaultKey(bytes)
            } finally {
                bytes.fill(0)
            }
        }
    }
}

/** A secret value in the clear. Its [toString] never shows the text, so it cannot reach a log by accident. */
class SecretValue(val text: String) {
    val utf8Size: Int get() = text.encodeToByteArray().size

    override fun equals(other: Any?): Boolean = other is SecretValue && other.text == text

    override fun hashCode(): Int = text.hashCode()

    override fun toString(): String = "SecretValue(redacted)"
}
