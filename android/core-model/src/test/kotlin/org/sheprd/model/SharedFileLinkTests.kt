package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SharedFileLinkTests {
    private val validUuid = "123e4567-e89b-12d3-a456-426614174000"

    @Test
    fun parsesApkAndIpaAndRegularFiles() {
        val apk = SharedFileLink.parse("sheprd://file/$validUuid-Sheprd-android-20261206.apk")
        assertNotNull(apk)
        assertEquals("$validUuid-Sheprd-android-20261206.apk", apk!!.id)
        assertEquals("Sheprd-android-20261206.apk", apk.filename)
        assertTrue(apk.isAndroidApp)
        assertFalse(apk.isIosApp)

        val upperApk = SharedFileLink.parse("sheprd://file/$validUuid-App.APK")
        assertNotNull(upperApk)
        assertTrue(upperApk!!.isAndroidApp)

        val ipa = SharedFileLink.parse("sheprd://file/$validUuid-Sheprd.ipa")
        assertNotNull(ipa)
        assertTrue(ipa!!.isIosApp)
        assertFalse(ipa.isAndroidApp)

        val video = SharedFileLink.parse("sheprd://file/$validUuid-demo_1.mp4")
        assertNotNull(video)
        assertFalse(video!!.isAndroidApp)
        assertFalse(video.isIosApp)
    }

    @Test
    fun rejectsMalformedOrUnsafeSharedFileUrls() {
        assertNull(SharedFileLink.parse("https://example.com/file/$validUuid-App.apk"))
        assertNull(SharedFileLink.parse("sheprd://file/not-a-uuid-App.apk"))
        assertNull(SharedFileLink.parse("sheprd://file/${validUuid.uppercase()}-App.apk"))
        assertNull(SharedFileLink.parse("sheprd://file/$validUuid-"))
        assertNull(SharedFileLink.parse("sheprd://file/$validUuid-."))
        assertNull(SharedFileLink.parse("sheprd://file/$validUuid-.."))
        assertNull(SharedFileLink.parse("sheprd://file/$validUuid-../secret.apk"))
        assertNull(SharedFileLink.parse("sheprd://file/$validUuid-my app.apk"))
        assertNull(SharedFileLink.parse("sheprd://file/$validUuid-${"a".repeat(181)}"))
    }

    @Test
    fun decodesDaemonInstallLinkJson() {
        val json = """
            {
              "page": "https://relay.example/install/abc/def?b=org.sheprd.remote&v=1.0&t=Sheprd&p=android",
              "install": "https://relay.example/install/abc/def/app.apk",
              "title": "Sheprd",
              "version": "1.0"
            }
        """.trimIndent()
        val link = SheprdJson.decodeFromString(InstallLink.serializer(), json)
        assertEquals("Sheprd", link.title)
        assertEquals("1.0", link.version)
        assertTrue(link.install.endsWith("/app.apk"))
    }

    @Test
    fun formatsByteSizesCleanly() {
        assertEquals("0 B", formatByteSize(0))
        assertEquals("512 B", formatByteSize(512))
        assertEquals("1.5 KiB", formatByteSize(1536))
        assertEquals("12.5 MiB", formatByteSize(12L * 1024 * 1024 + 512 * 1024))
    }
}
