package org.sheprd.remote.vault

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.vault.SecretValue
import org.sheprd.vault.VaultDraft
import org.sheprd.vault.VaultEdits
import org.sheprd.vault.VaultFile
import org.sheprd.vault.VaultKey
import org.sheprd.vault.VaultProblem
import javax.crypto.Cipher

class VaultControllerTests {
    private class FakeKeys : VaultKeys {
        var keyState = VaultKeyState.ABSENT
        var key: ByteArray? = null
        var prompts = 0
        var gate: CompletableDeferred<Unit>? = null
        var failure: VaultAccessException? = null

        override fun state() = keyState

        override suspend fun create(authorizer: VaultAuthorizer) {
            prompt()
            key = ByteArray(32) { it.toByte() }
            keyState = VaultKeyState.PRESENT
        }

        override suspend fun <T> withKey(authorizer: VaultAuthorizer, purpose: VaultPurpose, block: (VaultKey) -> T): T {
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

    private class FakeStorage(var file: VaultFile? = null) : VaultStorage {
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

    private val noPrompt = VaultAuthorizer { cipher: Cipher, _ -> cipher }
    private val test = TestScope(StandardTestDispatcher())
    private val keys = FakeKeys()
    private val storage = FakeStorage()
    private val controller = VaultController(keys, storage, test, io = StandardTestDispatcher(test.testScheduler), clock = { 100 })

    private fun absent() {
        controller.load()
        test.runCurrent()
        assertEquals(VaultPhase.Absent, controller.state.value.phase)
    }

    private fun ready() {
        absent()
        controller.create(noPrompt)
        test.runCurrent()
        assertEquals(VaultPhase.Ready, controller.state.value.phase)
    }

    private fun draft(name: String = "API_KEY", value: String? = "v") =
        VaultDraft(name = name, value = value?.let(::SecretValue))

    @Test
    fun savingMarksItselfBusyBeforeThePromptAnswers() {
        ready()
        keys.gate = CompletableDeferred()
        controller.save(null, draft(), noPrompt)
        // Synchronously, before any coroutine runs: the button can show "Saving…" on the next frame.
        assertEquals(VaultBusy(VaultBusy.Action.SAVING), controller.state.value.busy)
        test.runCurrent()
        assertEquals(VaultBusy(VaultBusy.Action.SAVING), controller.state.value.busy)
        keys.gate?.complete(Unit)
        test.runCurrent()
        assertNull(controller.state.value.busy)
        assertEquals(listOf("API_KEY"), storage.file?.entries?.map { it.name })
    }

    @Test
    fun aFailedSaveEndsBusyWithTheError() {
        ready()
        keys.failure = VaultAccessException.Unavailable("Keystore said no")
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        assertNull(controller.state.value.busy)
        assertEquals(VaultFailure.Message("Keystore said no"), controller.state.value.failure)
        assertEquals(0, storage.file?.entries?.size)
    }

    @Test
    fun cancellingThePromptEndsBusyQuietly() {
        ready()
        keys.failure = VaultAccessException.Cancelled()
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        assertNull(controller.state.value.busy)
        assertNull(controller.state.value.failure)
    }

    @Test
    fun aSecondTapWhileBusyIsIgnored() {
        ready()
        keys.gate = CompletableDeferred()
        controller.save(null, draft(), noPrompt)
        controller.save(null, draft(name = "OTHER"), noPrompt)
        keys.gate?.complete(Unit)
        test.runCurrent()
        assertEquals(listOf("API_KEY"), storage.file?.entries?.map { it.name })
        assertEquals(2, keys.prompts) // create + one save
    }

    @Test
    fun anInvalidDraftIsRefusedWithoutAPrompt() {
        ready()
        controller.save(null, draft(name = "9BAD", value = " "), noPrompt)
        assertNull(controller.state.value.busy)
        val failure = controller.state.value.failure as VaultFailure.Invalid
        assertTrue(VaultProblem.NAME_INVALID in failure.problems)
        assertTrue(VaultProblem.VALUE_BLANK in failure.problems)
        assertEquals(1, keys.prompts)
    }

    @Test
    fun labelEditsNeedNoPromptButRenamesDo() {
        ready()
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        val id = controller.state.value.file.entries.single().id
        controller.save(id, draft(value = null).copy(label = "New label"), noPrompt)
        test.runCurrent()
        assertEquals(2, keys.prompts)
        controller.save(id, draft(name = "RENAMED", value = null), noPrompt)
        test.runCurrent()
        assertEquals(3, keys.prompts)
        val file = controller.state.value.file
        VaultKey(requireNotNull(keys.key)).use { key ->
            assertEquals(SecretValue("v"), VaultEdits.open(file, id, key))
        }
    }

    @Test
    fun revealHandsTheValueBackAfterOnePrompt() {
        ready()
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        val id = controller.state.value.file.entries.single().id
        var shown: SecretValue? = null
        controller.reveal(id, noPrompt) { shown = it }
        assertEquals(VaultBusy(VaultBusy.Action.REVEALING, id), controller.state.value.busy)
        test.runCurrent()
        assertEquals(SecretValue("v"), shown)
        assertNull(controller.state.value.busy)
    }

    @Test
    fun anInvalidatedKeyListsTheLostNamesAndResetStartsOver() {
        ready()
        controller.save(null, draft(name = "B_KEY"), noPrompt)
        test.runCurrent()
        controller.save(null, draft(name = "A_KEY"), noPrompt)
        test.runCurrent()
        keys.keyState = VaultKeyState.INVALIDATED
        controller.load()
        test.runCurrent()
        assertEquals(VaultPhase.Invalidated(listOf("A_KEY", "B_KEY")), controller.state.value.phase)
        controller.reset()
        assertEquals(VaultBusy(VaultBusy.Action.RESETTING), controller.state.value.busy)
        test.runCurrent()
        assertEquals(VaultPhase.Absent, controller.state.value.phase)
        assertNull(storage.file)
    }

    @Test
    fun aLoadDuringASaveWaitsAndCannotUndoIt() {
        ready()
        val gate = CompletableDeferred<Unit>()
        keys.gate = gate
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        val loads = storage.loads
        controller.load()
        test.runCurrent()
        assertEquals("the load waits for the save", loads, storage.loads)
        gate.complete(Unit)
        test.runCurrent()
        assertEquals(loads + 1, storage.loads)
        assertEquals(listOf("API_KEY"), controller.state.value.file.entries.map { it.name })
        assertEquals(listOf("API_KEY"), storage.file?.entries?.map { it.name })
    }

    @Test
    fun createIsRefusedWhileTheVaultHoldsEntries() {
        ready()
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        val prompts = keys.prompts
        keys.keyState = VaultKeyState.INVALIDATED
        controller.load()
        test.runCurrent()
        controller.create(noPrompt)
        test.runCurrent()
        assertEquals(prompts, keys.prompts)
        assertEquals(listOf("API_KEY"), storage.file?.entries?.map { it.name })
        assertEquals(VaultPhase.Invalidated(listOf("API_KEY")), controller.state.value.phase)
    }

    @Test
    fun aKeyInvalidatedDuringAnActionShowsTheLostNames() {
        ready()
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        keys.failure = VaultAccessException.KeyInvalidated()
        controller.reveal(controller.state.value.file.entries.single().id, noPrompt) {}
        test.runCurrent()
        assertEquals(VaultPhase.Invalidated(listOf("API_KEY")), controller.state.value.phase)
        assertNull(controller.state.value.busy)
    }

    @Test
    fun aMissingKeyWithEntriesIsTreatedAsLost() {
        ready()
        controller.save(null, draft(), noPrompt)
        test.runCurrent()
        keys.keyState = VaultKeyState.ABSENT
        controller.load()
        test.runCurrent()
        assertEquals(VaultPhase.Invalidated(listOf("API_KEY")), controller.state.value.phase)
    }

    @Test
    fun noStrongBiometricIsReportedForEnrollment() {
        absent()
        keys.failure = VaultAccessException.NoStrongBiometric(canEnroll = true)
        controller.create(noPrompt)
        test.runCurrent()
        assertEquals(VaultFailure.NoStrongBiometric(canEnroll = true), controller.state.value.failure)
        assertNull(controller.state.value.busy)
    }
}
