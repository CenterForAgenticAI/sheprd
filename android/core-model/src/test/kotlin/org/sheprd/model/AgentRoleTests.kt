package org.sheprd.model

import java.io.File
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

/** Which role a prompt shows, and what a phone sends to pick one. */
class AgentRoleTests {
    private val builder = AgentRole("builder", "Builder", "hammer", "orange")
    private val auditor = AgentRole("auditor", "Auditor", "shield", "teal")

    @Test
    fun `a role picked while a turn runs takes over with the next prompt`() {
        val roles = Roles(listOf(RoleStretch(null, builder), RoleStretch(2, auditor), RoleStretch(6, null)))
        val shown = PromptRole.of(roles, listOf(1, 4, 5, 7))
        assertEquals(PromptRole(builder, null, switched = false), shown[1])
        assertEquals("Now Auditor · was Builder", shown.getValue(4).switchText)
        assertFalse(shown.getValue(5).switched)
        assertEquals("No role · was Auditor", shown.getValue(7).switchText)
        assertNull(roles.current)
        assertEquals(emptyMap<Long, PromptRole>(), PromptRole.of(null, listOf(1)))
    }

    @Test
    fun `picking one sends it whole, and ending it sends none`() {
        val text = """{"id":"a","name":"A","icon":"eye","color":"blue","instructions":"Look.","modes":["plan"]}"""
        val brief = SheprdJson.decodeFromString<RoleBrief>(text)
        val sent = ChatCommand.SetRole(brief).toJsonObject()
        assertEquals(JsonPrimitive("set_role"), sent["command"])
        assertEquals(brief, SheprdJson.decodeFromJsonElement(RoleBrief.serializer(), sent.getValue("role")))
        assertEquals(JsonPrimitive("Look."), sent.getValue("role").jsonObject["instructions"])
        assertEquals(setOf("command"), ChatCommand.SetRole(null).toJsonObject().keys)
    }

    @Test
    fun `its first line says what it does`() {
        fun summary(text: String) = RoleBrief("a", "A", instructions = text).summary
        assertEquals("You turn plans into code.", summary("\nYou are the builder: you turn plans into code.\n\n- Test."))
        assertEquals("Note: be brief.", summary("Note: be brief."))
    }

    @Test
    fun `a chat is followed with its roles, as the computer reads it`() {
        val fixture = File("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/subscribe_chat.json")
        val expected = SheprdJson.parseToJsonElement(fixture.readText()).jsonObject
        val sent = LiveRequest.Subscribe(LiveView.Chat("p1")).toJsonObject()
        assertEquals(expected["roles"], sent["roles"])
        assertNull(LiveRequest.Subscribe(LiveView.Home).toJsonObject()["roles"])
    }
}
