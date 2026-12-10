package org.sheprd.remote.ui.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.AppAppearance
import org.sheprd.model.Home
import org.sheprd.remote.MainActivity
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.design.catalog.CatalogPage
import org.sheprd.remote.ui.theme.SheprdColors

class DesignTokensTest {
    /** The iOS app sums Unicode scalars; both must pick the same palette slot. */
    private fun scalarSum(name: String): Int = name.codePoints().toArray().sum()

    @Test
    fun repoTintMatchesTheIosHash() {
        for (name in listOf("sheprd", "moonframe", "relay", "", "é-accent", "🐑-sheep")) {
            val expected = Tokens.repo[Math.floorMod(scalarSum(name), Tokens.repo.size)]
            assertEquals(name, expected, Tokens.repoTint(name))
        }
        // "sheprd" = 115+104+101+112+114+100 = 646; 646 mod 8 = 6 (indigo).
        assertEquals(Tokens.repo[6], Tokens.repoTint("sheprd"))
    }

    @Test
    fun surrogatePairsCountAsOneScalar() {
        // U+1F411 is one scalar on iOS; summing UTF-16 units would pick another slot.
        assertEquals(0x1F411, scalarSum("🐑"))
        assertEquals(Tokens.repo[Math.floorMod(0x1F411, Tokens.repo.size)], Tokens.repoTint("🐑"))
    }

    @Test
    fun statusesMapToTheirTokens() {
        assertEquals(Tokens.Status.blocked, Home.AgentStatus.BLOCKED.token())
        assertEquals(Tokens.Status.working, Home.AgentStatus.WORKING.token())
        assertEquals(Tokens.Status.done, Home.AgentStatus.DONE.token())
        assertEquals(Tokens.Status.idle, Home.AgentStatus.IDLE.token())
        assertEquals(Tokens.Status.unknown, Home.AgentStatus.UNKNOWN.token())
    }

    @Test
    fun workingDarkensForLightBackgrounds() {
        val working = Tokens.Status.working
        assertNotEquals(working.pick(dark = false), working.pick(dark = true))
        assertEquals(working.dark, working.pick(dark = true))
        assertEquals(working.light, working.pick(dark = false))
    }

    @Test
    fun everyToneHasADistinctTokenAndGlyph() {
        val tones = Home.PullRequest.Tone.entries
        assertEquals(tones.size, tones.map { it.icon() }.toSet().size)
        assertEquals(Tokens.Tone.merged, Home.PullRequest.Tone.MERGED.token())
        assertEquals(Tokens.Tone.waiting, Home.PullRequest.Tone.WAITING.token())
    }

    @Test
    fun badgesShowOnlyForActiveStatuses() {
        assertTrue(Home.AgentStatus.BLOCKED.badgeIcon() != null)
        assertTrue(Home.AgentStatus.WORKING.badgeIcon() != null)
        assertTrue(Home.AgentStatus.DONE.badgeIcon() != null)
        assertNull(Home.AgentStatus.IDLE.badgeIcon())
        assertNull(Home.AgentStatus.UNKNOWN.badgeIcon())
    }

    @Test
    fun agentTilesComeFromTokens() {
        assertEquals(Tokens.agent["claude"], SheprdColors.agentTile("claude"))
        assertNull(SheprdColors.agentTile("not-an-agent"))
    }

    @Test
    fun iconSizesStayLegible() {
        assertTrue(Tokens.Icon.xs.value >= 13f)
        assertTrue(Tokens.Size.tapTargetAndroid.value >= 48f)
        assertTrue(Tokens.Size.iconCircle <= Tokens.Size.tapTargetAndroid)
        assertTrue(Tokens.Size.statusBadge.value >= Tokens.Icon.badge.value + 4f)
    }

    @Test
    fun wallpaperColorsAreOptIn() {
        assertFalse(UserSettings().dynamicColor)
    }

    @Test
    fun catalogPagesRoundTripTheirIds() {
        val pages = CatalogPage.entries
        assertEquals(pages.size, pages.map { it.id }.toSet().size)
        pages.forEach { assertEquals(it, CatalogPage.fromId(it.id)) }
        assertNull(CatalogPage.fromId("nope"))
        assertNull(CatalogPage.fromId(null))
    }

    @Test
    fun catalogAppearanceExtraOverridesOnlyKnownValues() {
        assertEquals(AppAppearance.DARK, MainActivity.catalogAppearance("dark"))
        assertEquals(AppAppearance.LIGHT, MainActivity.catalogAppearance("Light"))
        assertNull(MainActivity.catalogAppearance("system"))
        assertNull(MainActivity.catalogAppearance(null))
    }
}
