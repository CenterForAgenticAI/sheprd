package org.sheprd.remote.vault

import org.sheprd.vault.VaultFile
import org.sheprd.vault.VaultKey
import javax.crypto.Cipher

// Platform seams for the vault, free of android.* so the controller runs in plain JUnit.

enum class VaultKeyState {
    /** No vault yet. */
    ABSENT,

    /** The wrapped vault key and its Keystore key are both present. */
    PRESENT,

    /** The Keystore key is gone (biometrics changed): the sealed values cannot be opened. */
    INVALIDATED,
}

/** Why the biometric sheet is shown; the sheet's wording follows it. */
enum class VaultPurpose { CREATE, SAVE, VIEW, DELIVER }

/** Shows the biometric prompt that authorizes [cipher] for one operation and returns the authorized cipher. */
fun interface VaultAuthorizer {
    suspend fun authorize(cipher: Cipher, purpose: VaultPurpose): Cipher
}

/** The vault key, wrapped by a biometric-bound Keystore key. */
interface VaultKeys {
    /** Blocking: checks the stored key without prompting. */
    fun state(): VaultKeyState

    /** Makes a new vault key and wraps it, prompting once. */
    suspend fun create(authorizer: VaultAuthorizer)

    /** Unwraps the vault key with one prompt, lends it to [block], and zeroes it after. */
    suspend fun <T> withKey(authorizer: VaultAuthorizer, purpose: VaultPurpose, block: (VaultKey) -> T): T

    /** Blocking: forgets the wrapped key and its Keystore key. */
    fun reset()
}

/** The encrypted metadata and sealed-values file. All calls block. */
interface VaultStorage {
    fun load(): VaultFile?

    fun save(file: VaultFile)

    fun delete()
}

/** Failures reaching the vault key. Messages never hold a value. */
sealed class VaultAccessException(message: String, cause: Throwable? = null) : Exception(message, cause) {
    /** The person dismissed the biometric sheet. */
    class Cancelled : VaultAccessException("Biometric prompt cancelled")

    /** No strong biometric can be used; [canEnroll] when one could be enrolled in Android Settings. */
    class NoStrongBiometric(val canEnroll: Boolean) : VaultAccessException("No strong biometric available")

    /** The Keystore key was invalidated, so the sealed values are unrecoverable. */
    class KeyInvalidated(cause: Throwable? = null) : VaultAccessException("The vault key was invalidated", cause)

    class Unavailable(message: String, cause: Throwable? = null) : VaultAccessException(message, cause)
}

/** Reading or writing the vault file failed. */
class VaultStorageException(message: String, cause: Throwable? = null) : Exception(message, cause)
