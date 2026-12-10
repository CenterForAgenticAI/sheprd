package org.sheprd.remote.vault

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.vault.VaultKey
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.InvalidAlgorithmParameterException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps the vault key wrapped by an AndroidKeyStore AES-256 key that only a strong
 * biometric unlocks, once per use, and that biometric enrollment changes invalidate.
 * StrongBox holds it when the phone has one. There is no device-credential fallback.
 */
class AndroidVaultKeys(private val context: Context) : VaultKeys {
    private val keyFile = File(context.filesDir, VaultFiles.KEY_FILE)

    override fun state(): VaultKeyState {
        if (!keyFile.exists()) return VaultKeyState.ABSENT
        return try {
            decryptCipher()
            VaultKeyState.PRESENT
        } catch (e: VaultAccessException.KeyInvalidated) {
            VaultKeyState.INVALIDATED
        } catch (e: VaultStorageException) {
            VaultKeyState.INVALIDATED
        } catch (e: VaultAccessException.Unavailable) {
            // Keystore hiccups are not a lost key; the next action reports them.
            VaultKeyState.PRESENT
        }
    }

    override suspend fun create(authorizer: VaultAuthorizer) {
        val cipher = withContext(Dispatchers.IO) {
            try {
                keyStore().deleteEntry(WRAP_ALIAS)
                Cipher.getInstance(TRANSFORMATION).apply { init(Cipher.ENCRYPT_MODE, generateWrapKey()) }
            } catch (e: InvalidAlgorithmParameterException) {
                // Thrown when no biometric is enrolled for a key that requires one.
                throw VaultAccessException.NoStrongBiometric(canEnroll = true)
            } catch (e: GeneralSecurityException) {
                throw VaultAccessException.Unavailable("Android Keystore could not make the vault key", e)
            }
        }
        val authorized = authorizer.authorize(cipher, VaultPurpose.CREATE)
        val wrapped = VaultKey.generate().use { key ->
            try {
                key.withBytes { raw -> authorized.doFinal(raw) }
            } catch (e: GeneralSecurityException) {
                throw VaultAccessException.Unavailable("Could not wrap the vault key", e)
            }
        }
        withContext(Dispatchers.IO) { VaultFiles.writeAtomically(keyFile, VaultFiles.frame(authorized.iv, wrapped)) }
    }

    override suspend fun <T> withKey(authorizer: VaultAuthorizer, purpose: VaultPurpose, block: (VaultKey) -> T): T {
        val (cipher, wrapped) = withContext(Dispatchers.IO) { decryptCipher() }
        val authorized = authorizer.authorize(cipher, purpose)
        val raw = try {
            authorized.doFinal(wrapped)
        } catch (e: GeneralSecurityException) {
            throw VaultAccessException.Unavailable("Could not unwrap the vault key", e)
        }
        return try {
            VaultKey(raw).use(block)
        } finally {
            raw.fill(0)
        }
    }

    override fun reset() {
        keyFile.delete()
        try {
            keyStore().deleteEntry(WRAP_ALIAS)
        } catch (e: GeneralSecurityException) {
            throw VaultStorageException("Could not delete the vault key", e)
        }
    }

    /** A decrypting cipher for the wrapped key, and the wrapped key; init needs no biometric. */
    private fun decryptCipher(): Pair<Cipher, ByteArray> {
        val (iv, wrapped) = try {
            VaultFiles.unframe(keyFile.readBytes())
        } catch (e: IOException) {
            throw VaultStorageException("Could not read the vault key", e)
        }
        return try {
            val key = keyStore().getKey(WRAP_ALIAS, null) as? SecretKey
                ?: throw VaultAccessException.KeyInvalidated()
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
            cipher to wrapped
        } catch (e: KeyPermanentlyInvalidatedException) {
            throw VaultAccessException.KeyInvalidated(e)
        } catch (e: GeneralSecurityException) {
            throw VaultAccessException.Unavailable("Android Keystore could not open the vault key", e)
        }
    }

    private fun generateWrapKey(): SecretKey {
        val strongBox = Build.VERSION.SDK_INT >= Build.VERSION_CODES.P &&
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)
        if (strongBox) {
            try {
                return generate(strongBox = true)
            } catch (e: StrongBoxUnavailableException) {
                // Fall back to the TEE below.
            }
        }
        return generate(strongBox = false)
    }

    private fun generate(strongBox: Boolean): SecretKey {
        val builder = KeyGenParameterSpec.Builder(WRAP_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            builder.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        } else {
            // API 29: -1 means every use needs a biometric through a CryptoObject.
            @Suppress("DEPRECATION")
            builder.setUserAuthenticationValidityDurationSeconds(-1)
        }
        if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) builder.setIsStrongBoxBacked(true)
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(builder.build())
        return generator.generateKey()
    }

    private fun keyStore(): KeyStore = try {
        KeyStore.getInstance(KEYSTORE).apply { load(null) }
    } catch (e: IOException) {
        throw VaultAccessException.Unavailable("Android Keystore is unavailable", e)
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val WRAP_ALIAS = "sheprd_vault_wrap_v1"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
    }
}
