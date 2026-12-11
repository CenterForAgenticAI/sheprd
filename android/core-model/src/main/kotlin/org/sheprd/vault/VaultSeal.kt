package org.sheprd.vault

import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.security.GeneralSecurityException
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Seals one vault value with AES-256-GCM (vault v1, `docs/mobile-secret-vault-plan.md`).
 *
 * The associated data binds a value to its record: UTF-8 `sheprd.vault.value.v1`,
 * 0x00, the record id, 0x00, the name. A sealed value is standard base64 of
 * nonce || ciphertext || 16-byte tag. Renaming a record therefore re-seals it.
 */
object VaultSeal {
    private const val DOMAIN = "sheprd.vault.value.v1"
    private const val SEPARATOR: Byte = 0
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val TAG_BITS = VaultLimits.TAG_BYTES * 8
    private val random = SecureRandom()

    fun aad(id: String, name: String): ByteArray =
        DOMAIN.encodeToByteArray() + SEPARATOR + id.encodeToByteArray() + SEPARATOR + name.encodeToByteArray()

    fun seal(
        key: VaultKey,
        id: String,
        name: String,
        value: SecretValue,
        nonce: ByteArray = ByteArray(VaultLimits.NONCE_BYTES).also(random::nextBytes),
    ): String {
        require(nonce.size == VaultLimits.NONCE_BYTES) { "A vault nonce is ${VaultLimits.NONCE_BYTES} bytes" }
        val plaintext = value.text.encodeToByteArray()
        try {
            val sealed = key.withBytes { raw ->
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(raw, "AES"), GCMParameterSpec(TAG_BITS, nonce))
                cipher.updateAAD(aad(id, name))
                cipher.doFinal(plaintext)
            }
            return Base64.getEncoder().encodeToString(nonce + sealed)
        } catch (e: GeneralSecurityException) {
            throw VaultCryptoException("Could not seal the value", e)
        } finally {
            plaintext.fill(0)
        }
    }

    /** Opens [sealed]; throws [VaultCryptoException] when it is malformed or was sealed for another key, id, or name. */
    fun open(key: VaultKey, id: String, name: String, sealed: String): SecretValue {
        val blob = try {
            Base64.getDecoder().decode(sealed)
        } catch (e: IllegalArgumentException) {
            throw VaultCryptoException("The sealed value is not base64", e)
        }
        if (blob.size < VaultLimits.NONCE_BYTES + VaultLimits.TAG_BYTES) {
            throw VaultCryptoException("The sealed value is too short")
        }
        val nonce = blob.copyOfRange(0, VaultLimits.NONCE_BYTES)
        val plaintext = try {
            key.withBytes { raw ->
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(raw, "AES"), GCMParameterSpec(TAG_BITS, nonce))
                cipher.updateAAD(aad(id, name))
                cipher.doFinal(blob, VaultLimits.NONCE_BYTES, blob.size - VaultLimits.NONCE_BYTES)
            }
        } catch (e: GeneralSecurityException) {
            throw VaultCryptoException("The sealed value did not authenticate", e)
        }
        try {
            val text = Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(plaintext))
                .toString()
            return SecretValue(text)
        } catch (e: CharacterCodingException) {
            throw VaultCryptoException("The opened value is not UTF-8 text", e)
        } finally {
            plaintext.fill(0)
        }
    }
}

/** Sealing or opening failed. The message never contains a value. */
class VaultCryptoException(message: String, cause: Throwable? = null) : Exception(message, cause)
