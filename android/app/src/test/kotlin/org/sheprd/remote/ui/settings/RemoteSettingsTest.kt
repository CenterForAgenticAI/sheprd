package org.sheprd.remote.ui.settings

import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.*
import org.junit.Test
import org.sheprd.model.SheprdJson
import org.sheprd.remote.net.HostSettings
import org.sheprd.remote.net.RemoteStatusException

class RemoteSettingsTest {
    private val snapshot = SheprdJson.decodeFromString<HostSettings>(
        """{"platform":"Linux","revision":"a","fields":[
            {"key":"chat.glide","page":"Chat","group":"Layout","title":"Smooth chat scrolling","value":false,"options":[]},
            {"key":"chat.sleep_after","page":"Chat","group":"Agents","title":"Freeze idle agents after","value":30,
             "options":[{"value":30,"title":"30 min"}]},
            {"key":"theme","page":"Theme","group":"Appearance","title":"Theme","value":null,
             "options":[{"value":"Nord","title":"Nord"}]}
        ]}""",
    )
    private val change = HostSettings.Edit("chat.glide", JsonPrimitive(true), "a")

    @Test
    fun wireAndSearch() {
        assertEquals("30 min", snapshot.fields[1].label(JsonPrimitive(30)))
        assertEquals("Custom", snapshot.fields.last().label(snapshot.fields.last().value))
        assertTrue(snapshot.fields[1].matches("IDLE"))
        assertFalse(snapshot.fields[0].matches("Agents"))
        assertEquals("""{"key":"chat.glide","value":true,"revision":"a"}""",
            SheprdJson.encodeToString(HostSettings.Edit.serializer(), change))
    }

    private fun loaded() = HostSettingsEditor().apply {
        finish(requireNotNull(begin(null)), Result.success(this@RemoteSettingsTest.snapshot))
    }

    @Test
    fun conflictKeepsDraftAndRequiresReload() {
        val editor = loaded()
        val ticket = requireNotNull(editor.begin(change))
        assertTrue(editor.busy)
        assertEquals(change, editor.pending)
        assertNull(editor.begin(change))
        editor.finish(ticket, Result.failure(RemoteStatusException(409, "conflict")))
        assertFalse(editor.busy)
        assertTrue(editor.conflict)
        assertNotNull(editor.problem)
        assertEquals(change, editor.pending)
        assertNull(editor.begin(change))
        editor.finish(requireNotNull(editor.begin(null)), Result.success(snapshot.copy(revision = "b")))
        assertNull(editor.pending)
        assertNull(editor.begin(change))
    }

    @Test
    fun lateSaveCannotAcknowledgeAChangeAfterDisconnect() {
        val editor = loaded()
        val ticket = requireNotNull(editor.begin(change))
        editor.disconnect()
        editor.finish(ticket, Result.success(snapshot.copy(revision = "b")))
        assertFalse(editor.saved)
        assertFalse(editor.busy)
        assertNotNull(editor.problem)
        assertEquals("a", editor.snapshot?.revision)
    }

    @Test
    fun successfulSaveUpdatesRevisionAndClearsDraft() {
        val editor = loaded()
        editor.finish(requireNotNull(editor.begin(change)), Result.success(snapshot.copy(revision = "b")))
        assertTrue(editor.saved)
        assertNull(editor.pending)
        assertEquals("b", editor.snapshot?.revision)
    }
}
