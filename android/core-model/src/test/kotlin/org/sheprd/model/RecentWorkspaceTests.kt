package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RecentWorkspaceTests {
    private fun made(device: String, folder: String = "/Users/me/code/api", at: Long = 1) = RecentWorkspace.Made(
        device,
        RecentWorkspace(folder, RecentWorkspace.project(folder, null), RecentWorkspace.START_FOLDER, agent = "codex", updatedMs = at),
    )

    private fun home(recent: RecentWorkspace?) =
        Home(computer = "c", fingerprint = "f", connected = true, waiting = 0, recentWorkspace = recent)

    @Test
    fun theSameComputerOffersTheSameFolder() {
        val options = NewOptions(recent = listOf("/Users/me/other/api", "/Users/me/code/api"))
        assertEquals("/Users/me/code/api", made("mac").folder("mac", options, null))
    }

    @Test
    fun anotherComputerOffersItsOwnCopyOfTheProject() {
        val options = NewOptions(recent = listOf("/home/me/web", "/home/me/api"))
        assertEquals("/home/me/api", made("mac").folder("linux", options, null))
    }

    @Test
    fun aFolderNoLongerOfferedIsNotChosen() {
        assertNull(made("mac").folder("mac", NewOptions(recent = listOf("/Users/me/code/web")), null))
    }

    @Test
    fun theLatestWorkspaceOfAnyPhoneWins() {
        val homes = listOf(
            "mac" to home(made("mac", "/code/api", 10).workspace),
            "linux" to home(made("linux", "/code/web", 20).workspace),
            "old" to home(null),
            "offline" to null,
        )
        assertEquals(made("linux", "/code/web", 20), RecentWorkspace.latest(null, homes))
        assertEquals("linux", RecentWorkspace.latest(made("old", at = 15), homes)?.device)
        assertEquals("old", RecentWorkspace.latest(made("old", at = 30), homes)?.device)
        assertNull(RecentWorkspace.latest(null, emptyList()))
    }

    @Test
    fun theComputerIsToldEveryChoice() {
        val sent = SheprdJson.encodeToString(
            RecentWorkspace.serializer(),
            RecentWorkspace("/code/api", "api", RecentWorkspace.START_NEW_BRANCH, RecentWorkspace.OPENS_CHAT, "codex"),
        )
        assertEquals(
            """{"folder":"/code/api","project":"api","start":"new_branch","opens":"chat","agent":"codex"}""",
            sent,
        )
    }

    @Test
    fun itSurvivesBeingSaved() {
        val saved = SheprdJson.encodeToString(RecentWorkspace.Made.serializer(), made("mac"))
        assertEquals(made("mac"), SheprdJson.decodeFromString(RecentWorkspace.Made.serializer(), saved))
    }
}
