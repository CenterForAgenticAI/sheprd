package org.sheprd.remote.vault

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.sheprd.vault.VaultCodec
import org.sheprd.vault.VaultFile
import org.sheprd.vault.VaultFormatException
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Stores the vault file (names, labels, scopes, sealed values) encrypted with AES-GCM
 * under an Android Keystore key that needs no biometric, so the vault lists without
 * a prompt. Values inside are sealed again under the biometric-bound vault key.
 */
class VaultFileStore(context: Context) : VaultStorage {
    private val file = File(context.filesDir, VaultFiles.VAULT_FILE)

    @Synchronized
    override fun load(): VaultFile? {
        if (!file.exists()) return null
        try {
            val (iv, ciphertext) = VaultFiles.unframe(file.readBytes())
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, existingKey(), GCMParameterSpec(128, iv))
            return VaultCodec.decode(cipher.doFinal(ciphertext).decodeToString())
        } catch (e: IOException) {
            throw VaultStorageException("Could not read the vault file", e)
        } catch (e: GeneralSecurityException) {
            throw VaultStorageException("Could not decrypt the vault file", e)
        } catch (e: VaultFormatException) {
            throw VaultStorageException("The vault file is damaged", e)
        }
    }

    @Synchronized
    override fun save(file: VaultFile) {
        val bytes = try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, keyForWriting())
            VaultFiles.frame(cipher.iv, cipher.doFinal(VaultCodec.encode(file).encodeToByteArray()))
        } catch (e: GeneralSecurityException) {
            throw VaultStorageException("Could not encrypt the vault file", e)
        }
        VaultFiles.writeAtomically(this.file, bytes)
    }

    @Synchronized
    override fun delete() {
        file.delete()
        try {
            keyStore().deleteEntry(META_ALIAS)
        } catch (e: GeneralSecurityException) {
            throw VaultStorageException("Could not delete the vault file key", e)
        }
    }

    private fun keyStore(): KeyStore = try {
        KeyStore.getInstance(KEYSTORE).apply { load(null) }
    } catch (e: IOException) {
        throw VaultStorageException("Android Keystore is unavailable", e)
    }

    private fun existingKey(): SecretKey =
        keyStore().getKey(META_ALIAS, null) as? SecretKey
            ?: throw VaultStorageException("The vault file key is missing")

    private fun keyForWriting(): SecretKey {
        (keyStore().getKey(META_ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(META_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val META_ALIAS = "sheprd_vault_meta_v1"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
    }
}
