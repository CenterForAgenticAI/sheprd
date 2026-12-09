package org.sheprd.remote.ui.components

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ScrollToBottomTests {
    @Test
    fun emptyListIsAtTheEnd() {
        assertEquals(0, pixelsBelowViewport(lastVisibleIndex = 0, totalItems = 0, lastVisibleEnd = 0, viewportEnd = 800))
    }

    @Test
    fun lastItemNotLaidOutIsFarFromTheEnd() {
        assertNull(pixelsBelowViewport(lastVisibleIndex = 8, totalItems = 40, lastVisibleEnd = 900, viewportEnd = 800))
    }

    @Test
    fun tallLastItemReportsItsHiddenTail() {
        assertEquals(500, pixelsBelowViewport(lastVisibleIndex = 39, totalItems = 40, lastVisibleEnd = 1300, viewportEnd = 800))
    }

    @Test
    fun lastItemFullyShownIsAtTheEnd() {
        assertEquals(0, pixelsBelowViewport(lastVisibleIndex = 39, totalItems = 40, lastVisibleEnd = 760, viewportEnd = 800))
    }

    @Test
    fun shortFooterJustBelowViewportCountsAsItsEstimatedSize() {
        assertEquals(
            120,
            estimatedPixelsBelowViewport(lastVisibleIndex = 38, totalItems = 40, lastVisibleEnd = 800, viewportEnd = 800, averageItemSize = 120),
        )
    }

    @Test
    fun manyUnseenItemsAddTheirEstimatedSizes() {
        assertEquals(
            1250,
            estimatedPixelsBelowViewport(lastVisibleIndex = 29, totalItems = 40, lastVisibleEnd = 850, viewportEnd = 800, averageItemSize = 120),
        )
    }

    @Test
    fun estimateMatchesExactTailWhenLastItemIsVisible() {
        assertEquals(
            500,
            estimatedPixelsBelowViewport(lastVisibleIndex = 39, totalItems = 40, lastVisibleEnd = 1300, viewportEnd = 800, averageItemSize = 120),
        )
    }

    @Test
    fun estimateOfEmptyListIsZero() {
        assertEquals(0, estimatedPixelsBelowViewport(lastVisibleIndex = 0, totalItems = 0, lastVisibleEnd = 0, viewportEnd = 800, averageItemSize = 120))
    }
}
