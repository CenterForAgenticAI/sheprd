package org.sheprd.vault

import kotlinx.serialization.Serializable
import kotlinx.serialization.SerialName
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.Base64

/** Vault v1 vectors shared with iOS (`Fixtures/vault/v1.json`). */
class VaultVectorTests {
    @Serializable
    data class SealVector(val id: String, val name: String, val value: String, val nonce: String, val sealed: String)

    @Serializable
    data class FailVector(val why: String, val id: String, val name: String, val sealed: String)

    @Serializable
    data class Names(val valid: List<String>, val invalid: List<String>)

    @Serializable
    data class Values(@SerialName("max_bytes") val maxBytes: Int, val invalid: List<String>)

    @Serializable
    data class Vectors(
        val key: String,
        val seal: List<SealVector>,
        @SerialName("must_fail") val mustFail: List<FailVector>,
        val names: Names,
        val values: Values,
    )

    private val vectors: Vectors by lazy {
        val path = "ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/vault/v1.json"
        val file = listOf(File("../../$path"), File("../$path"), File(path)).firstOrNull { it.exists() }
            ?: error("$path not found from ${File(".").absolutePath}")
        Json { ignoreUnknownKeys = true }.decodeFromString(Vectors.serializer(), file.readText())
    }

    private fun key() = VaultKey(Base64.getDecoder().decode(vectors.key))

    @Test
    fun everySealVectorOpensToItsValue() {
        assertTrue(vectors.seal.isNotEmpty())
        key().use { key ->
            for (v in vectors.seal) {
                assertEquals(v.name, v.value, VaultSeal.open(key, v.id, v.name, v.sealed).text)
            }
        }
    }

    @Test
    fun everySealVectorSealsToItsBytesWithItsNonce() {
        key().use { key ->
            for (v in vectors.seal) {
                val nonce = Base64.getDecoder().decode(v.nonce)
                assertEquals(v.name, v.sealed, VaultSeal.seal(key, v.id, v.name, SecretValue(v.value), nonce))
            }
        }
    }

    @Test
    fun everyMustFailVectorFails() {
        assertTrue(vectors.mustFail.isNotEmpty())
        key().use { key ->
            for (v in vectors.mustFail) {
                assertThrows(v.why, VaultCryptoException::class.java) {
                    VaultSeal.open(key, v.id, v.name, v.sealed)
                }
            }
        }
    }

    @Test
    fun aWrongKeyFails() {
        val v = vectors.seal.first()
        VaultKey(ByteArray(VaultLimits.KEY_BYTES) { 7 }).use { other ->
            assertThrows(VaultCryptoException::class.java) { VaultSeal.open(other, v.id, v.name, v.sealed) }
        }
    }

    @Test
    fun namesFollowTheVectors() {
        for (name in vectors.names.valid) assertTrue(name, VaultRules.isValidName(name))
        for (name in vectors.names.invalid) assertFalse(name, VaultRules.isValidName(name))
    }

    @Test
    fun valuesFollowTheVectors() {
        assertEquals(VaultLimits.MAX_VALUE_BYTES, vectors.values.maxBytes)
        for (value in vectors.values.invalid) {
            assertEquals(VaultProblem.VALUE_BLANK, VaultRules.valueProblem(SecretValue(value)))
        }
        val max = vectors.values.maxBytes
        assertNull(VaultRules.valueProblem(SecretValue("a".repeat(max))))
        assertEquals(VaultProblem.VALUE_TOO_LARGE, VaultRules.valueProblem(SecretValue("a".repeat(max + 1))))
        // The limit counts UTF-8 bytes, not characters.
        assertEquals(VaultProblem.VALUE_TOO_LARGE, VaultRules.valueProblem(SecretValue("é".repeat(max / 2 + 1))))
    }
}
