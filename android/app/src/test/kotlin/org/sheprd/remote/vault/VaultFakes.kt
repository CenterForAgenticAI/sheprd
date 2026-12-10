package org.sheprd.remote.vault

import kotlinx.coroutines.CompletableDeferred
import org.sheprd.vault.VaultFile
import org.sheprd.vault.VaultKey

// Vault fakes shared by the controller and secret-card tests.

internal class FakeKeys : VaultKeys {
    var keyState = VaultKeyState.ABSENT
    var key: ByteArray? = null
    var prompts = 0
    var gate: CompletableDeferred<Unit>? = null
    var failure: VaultAccessException? = null
    val purposes = mutableListOf<VaultPurpose>()

    override fun state() = keyState

    override suspend fun create(authorizer: VaultAuthorizer) {
        prompt()
        key = ByteArray(32) { it.toByte() }
        keyState = VaultKeyState.PRESENT
    }

    override suspend fun <T> withKey(authorizer: VaultAuthorizer, purpose: VaultPurpose, block: (VaultKey) -> T): T {
        purposes += purpose
        prompt()
        return VaultKey(requireNotNull(key)).use(block)
    }

    override fun reset() {
        key = null
        keyState = VaultKeyState.ABSENT
    }

    private suspend fun prompt() {
        prompts++
        gate?.await()
        failure?.let { throw it }
    }
}

internal class FakeStorage(var file: VaultFile? = null) : VaultStorage {
    var loads = 0

    override fun load(): VaultFile? {
        loads++
        return file
    }

    override fun save(file: VaultFile) {
        this.file = file
    }

    override fun delete() {
        file = null
    }
}
