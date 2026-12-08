package org.sheprd.remote.data

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.model.AgentHighlight
import org.sheprd.model.AgentRoute
import org.sheprd.model.AgentScreen
import org.sheprd.model.AgentSettingsPage
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.Home
import org.sheprd.model.LiveEvent
import org.sheprd.model.PaneKey

class AgentDriverTests {
    private fun machine(device: String, name: String, hex: String, agentsOff: Boolean = false) = MachineState(
        computer = Computer(
            device = device,
            name = name,
            origins = listOf("https://10.0.0.2:7443"),
            fingerprint = Fingerprint.parse(hex.repeat(32))!!,
            agentsOff = agentsOff,
        ),
        status = MachineLinkState.ONLINE,
        home = Home(
            computer = name,
            fingerprint = hex,
            connected = true,
            waiting = 0,
            workspaces = listOf(
                Home.Workspace(
                    id = "w1",
                    label = "sheprd",
                    cwd = "/src",
                    chats = listOf(Home.ChatRow(pane = "p1", tab = "t1", title = "Fix login")),
                ),
            ),
        ),
    )

    private val machines = listOf(machine("dev-a", "m4max", "aa"), machine("dev-b", "studio", "bb"))

    private fun drive(command: String, extra: String = ""): LiveEvent.Drive =
        Json { ignoreUnknownKeys = true }.decodeFromString(
            LiveEvent.Drive.serializer(),
            """{"id":1,"command":"$command"$extra}""",
        )

    private fun AgentDriver.answer(asking: String, drive: LiveEvent.Drive, lock: Boolean = false): JsonObject =
        outcome(asking, drive, machines, emptyMap(), lock).first

    private fun JsonObject.outcome() = this["outcome"]!!.jsonPrimitive.content
    private fun JsonObject.reason() = this["reason"]?.jsonPrimitive?.content

    private fun unlocked() = AgentDriver().apply { unlocked = true }

    @Test
    fun openingAChatGoesThereAndSaysWhoOpenedIt() = runBlocking {
        val driver = unlocked()
        val answer = driver.answer("dev-a", drive("open", ""","to":{"screen":"chat","pane":"p1"}"""))
        assertEquals("done", answer.outcome())
        val navigation = driver.navigations.first()
        assertEquals(AgentRoute.Chat(PaneKey("dev-a", "p1"), "Fix login"), navigation.route)
        assertEquals("Opened by an agent on m4max", driver.banner.value!!.text)
        assertEquals(
            Json.parseToJsonElement("""{"screen":"chat","pane":"p1"}"""),
            answer["state"]!!.jsonObject["screen"],
        )
    }

    @Test
    fun aPaneTheComputerDoesNotListIsNotFound() {
        val answer = unlocked().answer("dev-a", drive("open", ""","to":{"screen":"term","pane":"nope"}"""))
        assertEquals("not_found", answer.reason())
    }

    @Test
    fun aLockedAppOpensAndShowsNothing() {
        val driver = AgentDriver()
        assertEquals("locked", driver.answer("dev-a", drive("open", ""","to":{"screen":"home"}"""), lock = true).reason())
        assertEquals("locked", driver.answer("dev-a", drive("show", ""","text":"hi""""), lock = true).reason())
        assertNull(driver.banner.value)
    }

    @Test
    fun aComputerWithAgentsOffIsRefused() {
        val driver = AgentDriver().apply { unlocked = true }
        val off = listOf(machine("dev-a", "m4max", "aa", agentsOff = true))
        val answer = driver.outcome("dev-a", drive("show", ""","text":"hi""""), off, emptyMap(), false).first
        assertEquals("off", answer.reason())
    }

    @Test
    fun aNoteSaysWhichAgentAndOpensItsChat() {
        val driver = unlocked()
        driver.answer("dev-a", drive("show", ""","text":"Build done","from":{"screen":"chat","pane":"p1"}"""))
        val banner = driver.banner.value!!
        assertEquals("m4max", banner.computer)
        assertEquals(AgentScreen.Chat("p1"), banner.from)
        val navigation = driver.tapped(banner, machines)
        assertEquals(AgentRoute.Chat(PaneKey("dev-a", "p1"), "Fix login"), navigation!!.route)
        assertNull(driver.banner.value)
    }

    @Test
    fun aNoteTooLongOrBlankIsRefused() {
        val driver = unlocked()
        assertEquals("other", driver.answer("dev-a", drive("show", ""","text":"  """")).reason())
        assertEquals("other", driver.answer("dev-a", drive("show", ""","text":"${"x".repeat(501)}"""")).reason())
    }

    @Test
    fun aGuideHighlightsItsRowAndOpensItsPage() = runBlocking {
        val driver = unlocked()
        val answer = driver.answer("dev-a", drive("guide", ""","text":"Turn on haptics","highlight":"haptics""""))
        assertEquals("done", answer.outcome())
        assertEquals(AgentHighlight.HAPTICS, driver.highlight.value)
        assertEquals("Turn on haptics", driver.guide.value!!.text)
        assertEquals(AgentScreen.SettingsPage(AgentSettingsPage.SOUNDS), driver.navigations.first().screen)
        // A highlight keeps the guide's words.
        driver.answer("dev-a", drive("highlight", ""","target":"voice-language""""))
        assertEquals("Turn on haptics", driver.guide.value!!.text)
        assertEquals(AgentHighlight.VOICE_LANGUAGE, driver.highlight.value)
    }

    @Test
    fun onlyTheGuidingComputerClearsItsGuide() {
        val driver = unlocked()
        driver.answer("dev-a", drive("guide", ""","text":"Look here","highlight":null"""))
        assertEquals("other", driver.answer("dev-b", drive("clear_guide")).reason())
        assertNotNull(driver.guide.value)
        assertEquals("done", driver.answer("dev-a", drive("clear_guide")).outcome())
        assertNull(driver.guide.value)
    }

    @Test
    fun turningAgentsOffEndsThatComputersGuide() {
        val driver = unlocked()
        driver.answer("dev-a", drive("highlight", ""","target":"storage""""))
        driver.stopGuiding("dev-b")
        assertNotNull(driver.guide.value)
        driver.stopGuiding("dev-a")
        assertNull(driver.guide.value)
        assertNull(driver.highlight.value)
    }

    @Test
    fun anUnknownHighlightIsRefused() {
        assertEquals("other", unlocked().answer("dev-a", drive("highlight", ""","target":"nope"""")).reason())
    }

    @Test
    fun guidesFromTwoComputersAtOnceAlwaysKeepTheirOwner() {
        repeat(200) {
            val driver = unlocked()
            val threads = listOf("dev-a", "dev-b").map { device ->
                Thread {
                    repeat(20) {
                        driver.answer(device, drive("guide", ""","text":"From $device","highlight":"storage""""))
                        driver.answer(device, drive("clear_guide"))
                    }
                    driver.answer(device, drive("guide", ""","text":"From $device","highlight":"storage""""))
                }
            }
            threads.forEach(Thread::start)
            threads.forEach(Thread::join)
            val guide = driver.guide.value!!
            assertEquals(AgentHighlight.STORAGE, driver.highlight.value)
            // Its own computer turning agents off still ends it.
            driver.stopGuiding(guide.device!!)
            assertNull(driver.guide.value)
        }
    }
}
