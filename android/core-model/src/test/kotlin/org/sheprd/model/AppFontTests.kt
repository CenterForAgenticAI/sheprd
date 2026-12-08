package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AppFontTests {
    @Test
    fun monospaceFontsAreMarkedCorrectly() {
        val mono = listOf(
            AppFont.MONO,
            AppFont.FIRA_CODE,
            AppFont.MONASPACE_NEON,
            AppFont.MONASPACE_KRYPTON,
            AppFont.VICTOR_MONO,
            AppFont.FANTASQUE,
        )
        for (font in mono) {
            assertTrue("${font.name} should be marked monospace", font.isMonospace)
            assertTrue(font.title.isNotBlank())
            assertTrue(font.subtitle.isNotBlank())
        }
        assertFalse(AppFont.SYSTEM.isMonospace)
        assertFalse(AppFont.ROUNDED.isMonospace)
        assertFalse(AppFont.SERIF.isMonospace)
    }

    @Test
    fun textSizeScalesIncreaseMonotonically() {
        val scales = AppTextSize.entries.map { it.scale }
        assertEquals(scales.sorted(), scales)
        assertEquals(1.0f, AppTextSize.STANDARD.scale, 0.0001f)
    }
}
