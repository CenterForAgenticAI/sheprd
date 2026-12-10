package org.sheprd.remote.vault

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.vault.SecretValue
import org.sheprd.vault.VaultDeliverItem
import org.sheprd.vault.VaultDeliverReceipt
import org.sheprd.vault.VaultDeliverStatus
import org.sheprd.vault.VaultDraft
import org.sheprd.vault.VaultRefusal
import org.sheprd.vault.VaultRequest
import org.sheprd.vault.VaultScope
import org.sheprd.vault.VaultTarget
import javax.crypto.Cipher

class SecretRequestModelTests {
    private class FakeDaemon : VaultDaemon {
        var requests: List<VaultRequest> = emptyList()
        var requestsFailure: VaultDaemonException? = null
        val receipts = ArrayDeque<VaultDeliverReceipt>()
        var deliverFailure: VaultDaemonException? = null
        var gate: CompletableDeferred<Unit>? = null
        val delivered = mutableListOf<Pair<String, List<VaultDeliverItem>>>()

        override suspend fun requests(device: String): List<VaultRequest> {
            requestsFailure?.let { throw it }
            return requests
        }

        override suspend fun deliver(device: String, items: List<VaultDeliverItem>): List<VaultDeliverReceipt> {
            delivered += device to items
            gate?.await()
            deliverFailure?.let { throw it }
            return listOfNotNull(receipts.removeFirstOrNull())
        }
    }

    private val device = "dev-studio"
    private val request = VaultRequest(
        id = "rq-1",
        pane = "p-12",
        workspace = "w3",
        computer = "Studio",
        worktree = "/home/user/code/app",
        repository = "https://github.com/org/app",
        key = "STRIPE_TEST_KEY",
        dest = "env-file:.env.local",
        reason = "Run webhook tests",
    )
    private val noPrompt = VaultAuthorizer { cipher: Cipher, _ -> cipher }
    private val test = TestScope(StandardTestDispatcher())
    private val keys = FakeKeys()
    private val storage = FakeStorage()
    private val vault = VaultController(keys, storage, test, io = StandardTestDispatcher(test.testScheduler), clock = { 100 })
    private val daemon = FakeDaemon()
    private val model = SecretRequestModel(device, "p-12", "STRIPE_TEST_KEY", "env-file:.env.local", daemon, vault, test)

    private fun written() = VaultDeliverReceipt("STRIPE_TEST_KEY", VaultDeliverStatus.WRITTEN, generation = 1)

    private fun refused(reason: VaultRefusal) = VaultDeliverReceipt("STRIPE_TEST_KEY", VaultDeliverStatus.REFUSED, reason = reason)

    private fun readyVault(vararg names: String): List<String> {
        vault.load()
        test.runCurrent()
        vault.create(noPrompt)
        test.runCurrent()
        for (name in names) {
            vault.save(null, VaultDraft(name, scope = VaultScope(anyComputer = true), value = SecretValue("value-of-$name")), noPrompt)
            test.runCurrent()
        }
        assertEquals(VaultPhase.Ready, vault.state.value.phase)
        keys.purposes.clear()
        return vault.state.value.file.entries.map { it.id }
    }

    private fun ready() {
        daemon.requests = listOf(request.copy(id = "other", pane = "p-1"), request)
        model.refresh()
        test.runCurrent()
        assertEquals(SecretCardPhase.Ready(request), model.state.value.phase)
    }

    @Test
    fun aMissingRequestShowsAnswered() {
        daemon.requests = listOf(request.copy(key = "OTHER"))
        model.refresh()
        assertEquals(SecretCardPhase.Loading, model.state.value.phase)
        test.runCurrent()
        assertEquals(SecretCardPhase.Answered, model.state.value.phase)
    }

    @Test
    fun anOlderDaemonAndAnOfflineComputerAreSaidSo() {
        daemon.requestsFailure = VaultDaemonException.Unsupported()
        model.refresh()
        test.runCurrent()
        assertEquals(SecretCardPhase.Unsupported, model.state.value.phase)

        daemon.requestsFailure = VaultDaemonException.Offline()
        model.refresh()
        test.runCurrent()
        assertEquals(SecretCardPhase.Offline, model.state.value.phase)

        daemon.requestsFailure = null
        ready()
    }

    @Test
    fun fillFromVaultMarksItselfBeforeThePromptThenSendsTheRequestsTargetAndDest() {
        val (id) = readyVault("STRIPE_TEST_KEY")
        ready()
        keys.gate = CompletableDeferred()
        model.fillFromVault(id, noPrompt)
        // Synchronously, before any coroutine runs: the card shows the next step on the next frame.
        assertEquals(SecretCardStep.OPENING, model.state.value.step)
        test.runCurrent()
        assertEquals(SecretCardStep.OPENING, model.state.value.step)
        daemon.receipts += written()
        keys.gate?.complete(Unit)
        test.runCurrent()

        assertEquals(listOf(VaultPurpose.DELIVER), keys.purposes)
        val (to, items) = daemon.delivered.single()
        assertEquals(device, to)
        assertEquals(
            VaultDeliverItem("STRIPE_TEST_KEY", "value-of-STRIPE_TEST_KEY", VaultTarget.workspace("w3"), "env-file:.env.local", request = "rq-1"),
            items.single(),
        )
        assertNull(model.state.value.step)
        assertEquals(SecretCardOutcome.Written("Written to .env.local"), model.state.value.outcome)
        assertFalse(model.state.value.answerable)
    }

    @Test
    fun aCancelledPromptSendsNothingAndEndsQuietly() {
        val (id) = readyVault("STRIPE_TEST_KEY")
        ready()
        keys.failure = VaultAccessException.Cancelled()
        model.fillFromVault(id, noPrompt)
        test.runCurrent()
        assertTrue(daemon.delivered.isEmpty())
        assertEquals(SecretCardState(phase = SecretCardPhase.Ready(request)), model.state.value)
    }

    @Test
    fun enterOnceSendsAtOnceAndKeepsNothingAfterAWrite() {
        readyVault()
        ready()
        daemon.gate = CompletableDeferred()
        model.enterOnce(SecretValue("typed\nover lines"), save = false, authorizer = noPrompt)
        assertEquals(SecretCardStep.SENDING, model.state.value.step)
        // A second tap while sending does nothing.
        model.enterOnce(SecretValue("again"), save = false, authorizer = noPrompt)
        daemon.receipts += written()
        daemon.gate?.complete(Unit)
        test.runCurrent()
        assertEquals(1, daemon.delivered.size)
        assertEquals("typed\nover lines", daemon.delivered.single().second.single().value)
        assertEquals(SecretCardOutcome.Written("Written to .env.local"), model.state.value.outcome)
        assertTrue(vault.state.value.file.entries.isEmpty())
        assertTrue(keys.purposes.isEmpty())
    }

    @Test
    fun saveToVaultAddsTheValueScopedToThisComputerAfterTheWrite() {
        readyVault()
        ready()
        daemon.receipts += written()
        model.enterOnce(SecretValue("typed"), save = true, authorizer = noPrompt)
        test.runCurrent()
        val saved = vault.state.value.file.entries.single()
        assertEquals("STRIPE_TEST_KEY", saved.name)
        assertEquals(VaultScope(computers = listOf(device), repositories = listOf("https://github.com/org/app")), saved.scope)
        assertEquals(listOf(VaultPurpose.SAVE), keys.purposes)
        assertEquals(SecretCardOutcome.Written("Written to .env.local", "Saved to the vault as STRIPE_TEST_KEY."), model.state.value.outcome)
    }

    @Test
    fun saveToVaultReportsATakenName() {
        readyVault("STRIPE_TEST_KEY")
        ready()
        daemon.receipts += written()
        model.enterOnce(SecretValue("typed"), save = true, authorizer = noPrompt)
        test.runCurrent()
        val outcome = model.state.value.outcome as SecretCardOutcome.Written
        assertTrue(outcome.saveNote.orEmpty().startsWith("Not saved"))
        assertEquals(1, vault.state.value.file.entries.size)
    }

    @Test
    fun aRefusalSaysWhyAndNotIgnoredOffersWriteAnyway() {
        readyVault()
        ready()
        daemon.receipts += refused(VaultRefusal.NOT_IGNORED)
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        val refused = model.state.value.outcome as SecretCardOutcome.Refused
        assertEquals(VaultRefusal.NOT_IGNORED, refused.reason)
        assertTrue(refused.canWriteAnyway)

        daemon.receipts += written()
        model.writeAnyway()
        assertEquals(SecretCardStep.SENDING, model.state.value.step)
        test.runCurrent()
        val resent = daemon.delivered.last().second.single()
        assertTrue(resent.allowTracked)
        assertEquals("typed", resent.value)
        assertEquals(SecretCardOutcome.Written("Written to .env.local"), model.state.value.outcome)
    }

    @Test
    fun otherRefusalsOfferNoWriteAnyway() {
        readyVault()
        ready()
        daemon.receipts += refused(VaultRefusal.OUTSIDE_ROOT)
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        val refused = model.state.value.outcome as SecretCardOutcome.Refused
        assertFalse(refused.canWriteAnyway)
        model.writeAnyway()
        test.runCurrent()
        assertEquals(1, daemon.delivered.size)
        assertTrue(model.state.value.answerable)
    }

    @Test
    fun anUnknownRequestMeansItWasAnsweredElsewhere() {
        readyVault()
        ready()
        daemon.receipts += refused(VaultRefusal.UNKNOWN_REQUEST)
        model.enterOnce(SecretValue("typed"), save = true, authorizer = noPrompt)
        test.runCurrent()
        assertEquals(SecretCardState(phase = SecretCardPhase.Answered), model.state.value)
        assertTrue(vault.state.value.file.entries.isEmpty())
    }

    @Test
    fun anOfflineDeliveryEndsWithTheErrorAndRetriesTheKeptValue() {
        readyVault()
        ready()
        daemon.deliverFailure = VaultDaemonException.Offline()
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        val error = model.state.value.outcome as SecretCardOutcome.Error
        assertTrue(error.canRetry)
        assertTrue(error.text.contains("Studio"))
        assertNull(model.state.value.step)

        daemon.deliverFailure = null
        daemon.receipts += written()
        model.retry()
        test.runCurrent()
        assertEquals("typed", daemon.delivered.last().second.single().value)
        assertEquals(SecretCardOutcome.Written("Written to .env.local"), model.state.value.outcome)
    }

    @Test
    fun leavingTheScreenForgetsAKeptValue() {
        readyVault()
        ready()
        daemon.deliverFailure = VaultDaemonException.Offline()
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        model.forget()
        assertFalse((model.state.value.outcome as SecretCardOutcome.Error).canRetry)
        model.retry()
        test.runCurrent()
        assertEquals(1, daemon.delivered.size)
    }

    @Test
    fun leavingTheScreenWhileSendingForgetsTheValueOnceTheDeliveryFails() {
        readyVault()
        ready()
        daemon.gate = CompletableDeferred()
        daemon.deliverFailure = VaultDaemonException.Offline()
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        model.forget()
        assertEquals(SecretCardStep.SENDING, model.state.value.step)
        daemon.gate?.complete(Unit)
        test.runCurrent()
        assertFalse((model.state.value.outcome as SecretCardOutcome.Error).canRetry)

        // Back on screen, there is nothing left to send.
        model.shown()
        model.retry()
        test.runCurrent()
        assertEquals(1, daemon.delivered.size)
    }

    @Test
    fun aLaterRequestForTheSameSecretIsAnsweredByItsOwnCard() {
        readyVault()
        ready()
        daemon.receipts += written()
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()

        val later = SecretRequestModel(device, "p-12", "STRIPE_TEST_KEY", "env-file:.env.local", daemon, vault, test)
        daemon.requests = listOf(request.copy(id = "rq-2"))
        later.refresh()
        test.runCurrent()
        assertTrue(later.state.value.answerable)
        daemon.receipts += written()
        later.enterOnce(SecretValue("rotated"), save = false, authorizer = noPrompt)
        test.runCurrent()
        assertEquals("rq-2", daemon.delivered.last().second.single().request)
        assertEquals(SecretCardOutcome.Written("Written to .env.local"), later.state.value.outcome)
    }

    @Test
    fun anOlderDaemonAtDeliveryTurnsTheCardUnsupported() {
        readyVault()
        ready()
        daemon.deliverFailure = VaultDaemonException.Unsupported()
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        assertEquals(SecretCardState(phase = SecretCardPhase.Unsupported), model.state.value)
    }

    @Test
    fun aRefreshAfterAWriteKeepsTheReceipt() {
        readyVault()
        ready()
        daemon.receipts += written()
        model.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        daemon.requests = emptyList()
        model.refresh()
        test.runCurrent()
        assertEquals(SecretCardOutcome.Written("Written to .env.local"), model.state.value.outcome)
    }

    @Test
    fun aComputerScopedRequestGoesToTheComputer() {
        readyVault()
        val computerWide = request.copy(workspace = null, dest = "env")
        val envModel = SecretRequestModel(device, "p-12", "STRIPE_TEST_KEY", "env", daemon, vault, test)
        daemon.requests = listOf(computerWide)
        envModel.refresh()
        test.runCurrent()
        daemon.receipts += written()
        envModel.enterOnce(SecretValue("typed"), save = false, authorizer = noPrompt)
        test.runCurrent()
        assertEquals(VaultTarget.computer(), daemon.delivered.single().second.single().target)
        assertEquals(SecretCardOutcome.Written("Saved for agents started on this computer"), envModel.state.value.outcome)
    }
}
