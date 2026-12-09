package org.sheprd.vault

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class VaultEditsTests {
    private val value = SecretValue("ghp_example-value")

    private fun draft(name: String = "GITHUB_TOKEN", value: SecretValue? = this.value) =
        VaultDraft(name = name, label = "GitHub", note = "CI token", value = value)

    @Test
    fun aFreshSealRoundTrips() {
        VaultKey.generate().use { key ->
            val file = VaultEdits.add(VaultFile(), draft(), key, now = 10)
            val entry = file.entries.single()
            assertEquals(value, VaultEdits.open(file, entry.id, key))
            assertEquals(10, entry.created)
            assertEquals(VaultScope.DESTINATION_ENV_FILE, entry.defaultDestination)
        }
    }

    @Test
    fun twoSealsOfOneValueDiffer() {
        VaultKey.generate().use { key ->
            assertNotEquals(VaultSeal.seal(key, "id", "A", value), VaultSeal.seal(key, "id", "A", value))
        }
    }

    @Test
    fun anotherRecordIdDoesNotOpen() {
        VaultKey.generate().use { key ->
            val sealed = VaultSeal.seal(key, "id-1", "A", value)
            assertThrows(VaultCryptoException::class.java) { VaultSeal.open(key, "id-2", "A", sealed) }
        }
    }

    @Test
    fun renamingReseals() {
        VaultKey.generate().use { key ->
            val file = VaultEdits.add(VaultFile(), draft(), key, now = 1)
            val before = file.entries.single()
            assertTrue(VaultEdits.needsKey(file, draft(name = "GH_TOKEN", value = null), before.id))
            val renamed = VaultEdits.update(file, before.id, draft(name = "GH_TOKEN", value = null), key, now = 2)
            val after = renamed.entries.single()
            assertEquals("GH_TOKEN", after.name)
            assertNotEquals(before.sealed, after.sealed)
            assertEquals(value, VaultEdits.open(renamed, after.id, key))
            assertThrows(VaultCryptoException::class.java) { VaultSeal.open(key, after.id, before.name, after.sealed) }
            assertEquals(1, after.created)
            assertEquals(2, after.updated)
        }
    }

    @Test
    fun editingOnlyTheLabelNeedsNoKey() {
        VaultKey.generate().use { key ->
            val file = VaultEdits.add(VaultFile(), draft(), key, now = 1)
            val id = file.entries.single().id
            val labelOnly = draft(value = null).copy(label = "Renamed label")
            assertFalse(VaultEdits.needsKey(file, labelOnly, id))
            val edited = VaultEdits.update(file, id, labelOnly, key = null, now = 3)
            assertEquals(file.entries.single().sealed, edited.entries.single().sealed)
            assertEquals("Renamed label", edited.entries.single().label)
        }
    }

    @Test
    fun scopeChangesMoveAnUntouchedDefaultDestination() {
        VaultKey.generate().use { key ->
            val file = VaultEdits.add(VaultFile(), draft(), key, now = 1)
            val id = file.entries.single().id
            val anywhere = draft(value = null).copy(scope = VaultScope(anyComputer = true))
            val edited = VaultEdits.update(file, id, anywhere, key = null, now = 2)
            assertEquals(VaultScope.DESTINATION_ENV, edited.entries.single().defaultDestination)
        }
    }

    @Test
    fun duplicateNamesAreRefused() {
        VaultKey.generate().use { key ->
            val file = VaultEdits.add(VaultFile(), draft(), key, now = 1)
            val error = assertThrows(VaultInvalidException::class.java) {
                VaultEdits.add(file, draft(), key, now = 2)
            }
            assertEquals(setOf(VaultProblem.NAME_TAKEN), error.problems)
            val second = VaultEdits.add(file, draft(name = "OTHER"), key, now = 2)
            val otherId = second.entries.last().id
            assertTrue(VaultProblem.NAME_TAKEN in VaultRules.problems(draft(), second, otherId))
            // Keeping its own name is not a clash.
            assertTrue(VaultRules.problems(draft(name = "OTHER"), second, otherId).isEmpty())
        }
    }

    @Test
    fun theVaultHoldsAtMostOneThousandEntries() {
        VaultKey.generate().use { key ->
            val sealed = VaultSeal.seal(key, "x", "x", value)
            val full = VaultFile(
                entries = List(VaultLimits.MAX_ENTRIES) { i ->
                    VaultEntry(id = "id-$i", name = "N$i", created = 0, updated = 0, sealed = sealed)
                },
            )
            val error = assertThrows(VaultInvalidException::class.java) {
                VaultEdits.add(full, draft(), key, now = 1)
            }
            assertEquals(setOf(VaultProblem.TOO_MANY_ENTRIES), error.problems)
            // Editing a full vault still works.
            assertTrue(VaultRules.problems(draft(name = "N0", value = null), full, "id-0").isEmpty())
            val oneLess = VaultEdits.delete(full, "id-0")
            assertEquals(VaultLimits.MAX_ENTRIES, VaultEdits.add(oneLess, draft(), key, now = 1).entries.size)
        }
    }

    @Test
    fun labelsAndNotesHaveLimits() {
        assertEquals(null, VaultRules.labelProblem("é".repeat(VaultLimits.MAX_LABEL_CHARS)))
        assertEquals(VaultProblem.LABEL_TOO_LONG, VaultRules.labelProblem("a".repeat(VaultLimits.MAX_LABEL_CHARS + 1)))
        assertEquals(null, VaultRules.noteProblem("a".repeat(VaultLimits.MAX_NOTE_BYTES)))
        assertEquals(VaultProblem.NOTE_TOO_LARGE, VaultRules.noteProblem("é".repeat(VaultLimits.MAX_NOTE_BYTES / 2 + 1)))
    }

    @Test
    fun aNewRecordNeedsAValue() {
        assertTrue(VaultProblem.VALUE_BLANK in VaultRules.problems(draft(value = null), VaultFile(), null))
        assertTrue(VaultProblem.VALUE_BLANK in VaultRules.problems(draft(value = SecretValue(" \n")), VaultFile(), null))
    }

    @Test
    fun noValueReachesMetadataOrLogs() {
        VaultKey.generate().use { key ->
            val file = VaultEdits.add(VaultFile(), draft(), key, now = 1)
            val json = VaultCodec.encode(file)
            assertFalse(json.contains(value.text))
            assertFalse(file.toString().contains(value.text))
            assertFalse(draft().toString().contains(value.text))
            assertFalse(value.toString().contains(value.text))
            assertEquals("VaultKey(redacted)", key.toString())
        }
    }

    @Test
    fun theFileJsonMatchesTheSharedFormat() {
        val entry = VaultEntry(
            id = "0f8b1c2a-1111-4c2e-9b1a-000000000001",
            name = "A",
            scope = VaultScope(anyComputer = true, computers = listOf("dev-1"), repositories = listOf("github.com/org/app")),
            defaultDestination = "env",
            created = 5,
            updated = 6,
            sealed = "AAAA",
        )
        val json = VaultCodec.encode(VaultFile(entries = listOf(entry)))
        assertEquals(
            """{"version":1,"entries":[{"id":"0f8b1c2a-1111-4c2e-9b1a-000000000001","name":"A","label":"","note":"",""" +
                """"scope":{"any_computer":true,"computers":["dev-1"],"repositories":["github.com/org/app"]},""" +
                """"default_destination":"env","created":5,"updated":6,"sealed":"AAAA"}]}""",
            json,
        )
        assertEquals(VaultFile(entries = listOf(entry)), VaultCodec.decode(json))
        assertThrows(VaultFormatException::class.java) { VaultCodec.decode("""{"version":2,"entries":[]}""") }
    }

    @Test
    fun aMissingDestinationFollowsTheScope() {
        val json = """{"version":1,"entries":[{"id":"i","name":"A","scope":{"any_computer":true},"created":1,"updated":1,"sealed":"x"}]}"""
        assertEquals(VaultScope.DESTINATION_ENV, VaultCodec.decode(json).entries.single().defaultDestination)
    }
}
