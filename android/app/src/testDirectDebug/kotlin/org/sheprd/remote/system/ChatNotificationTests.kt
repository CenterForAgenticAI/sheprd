package org.sheprd.remote.system

import android.Manifest
import android.app.Application
import android.app.NotificationManager
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.sheprd.model.ChatLink
import org.sheprd.model.DemoData
import org.sheprd.model.LiveActivityStyle
import org.sheprd.model.PaneKey
import org.sheprd.model.SealedAlert

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class ChatNotificationTests {
    @Test fun sameNamePaneAndRequestCodeKeepDistinctTapsRepliesAndClears() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val manager = requireNotNull(app.getSystemService(NotificationManager::class.java))
        // Java hash collision, so the two alerts and replies share numeric IDs.
        val first = DemoData.studio.copy(device = "Aa")
        val second = DemoData.laptop.copy(device = "BB", name = first.name)
        val paired = listOf(first, second)
        val pane = "shared/pane"
        for (pc in paired) {
            val alert = SealedAlert(kind = "turn_ended", computer = pc.fingerprint.hex, pane = pane)
            SheprdNotifications.postSealedAlert(app, pc, alert, LiveActivityStyle.STANDARD)
        }

        val shown = manager.activeNotifications
        assertEquals(2, shown.size)
        val targets = shown.map { entry ->
            val note = entry.notification
            val open = shadowOf(note.contentIntent).savedIntent
            val link = requireNotNull(ChatLink.parse(requireNotNull(open.dataString)))
            val reply = shadowOf(note.actions.single().actionIntent).savedIntent
            val key = PaneKey(
                requireNotNull(reply.getStringExtra(SheprdNotifications.EXTRA_DEVICE)),
                requireNotNull(reply.getStringExtra(SheprdNotifications.EXTRA_PANE)),
            )
            assertEquals(key, link.target(paired))
            key
        }
        assertEquals(paired.map { PaneKey(it.device, pane) }.toSet(), targets.toSet())

        SheprdNotifications.cancelChatAlert(app, first.device, pane)
        val remaining = manager.activeNotifications.single().notification
        val open = shadowOf(remaining.contentIntent).savedIntent
        assertEquals(PaneKey(second.device, pane), ChatLink.parse(requireNotNull(open.dataString))?.target(paired))
    }
}
