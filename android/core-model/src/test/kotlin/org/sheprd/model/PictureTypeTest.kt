package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PictureTypeTest {
    @Test
    fun aPictureTypeIsNamedAsPeopleSayIt() {
        assertEquals("GIF", PictureType.label("image/gif"))
        assertEquals("GIF", PictureType.label("Image/GIF; q=1"))
        assertEquals("JPEG", PictureType.label("image/jpg"))
        assertEquals("WebP", PictureType.label("image/webp"))
        assertNull(PictureType.label("image/"))
        assertNull(PictureType.label("video/mp4"))
    }
}
