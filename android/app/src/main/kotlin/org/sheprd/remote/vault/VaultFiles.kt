package org.sheprd.remote.vault

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/** Small file helpers for the vault's two files in `filesDir` (both excluded from backup and transfer). */
internal object VaultFiles {
    const val VAULT_FILE = "vault.v1.enc"
    const val KEY_FILE = "vault.key.v1"
    const val FORMAT_AES_GCM: Byte = 1

    /** Writes [bytes] to a synced temporary file, then renames it over [target], so a crash leaves the old or the new file. */
    fun writeAtomically(target: File, bytes: ByteArray) {
        val tmp = File(target.parentFile, "${target.name}.tmp")
        try {
            FileOutputStream(tmp).use { out ->
                out.write(bytes)
                out.fd.sync()
            }
            Files.move(tmp.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } catch (e: IOException) {
            tmp.delete()
            throw VaultStorageException("Could not write ${target.name}", e)
        }
    }

    /** `[format, iv length, iv, ciphertext]`, as `NotifyKeyStore` stores its file. */
    fun frame(iv: ByteArray, ciphertext: ByteArray): ByteArray =
        byteArrayOf(FORMAT_AES_GCM, iv.size.toByte()) + iv + ciphertext

    /** Splits a [frame] into its iv and ciphertext. */
    fun unframe(blob: ByteArray): Pair<ByteArray, ByteArray> {
        if (blob.size < 3 || blob[0] != FORMAT_AES_GCM) throw VaultStorageException("Unknown vault file format")
        val ivLength = blob[1].toInt() and 0xff
        if (blob.size <= 2 + ivLength) throw VaultStorageException("Truncated vault file")
        return blob.copyOfRange(2, 2 + ivLength) to blob.copyOfRange(2 + ivLength, blob.size)
    }
}
