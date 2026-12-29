package org.sheprd.remote.system

import android.Manifest
import android.app.Application
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.net.Uri
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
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
import org.sheprd.model.PermissionKind
import org.sheprd.model.PermissionOption
import org.sheprd.model.SealedAlert
import org.sheprd.remote.MainActivity

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class ChatNotificationTests {
    @Test fun replacingAQuestionCannotChangeWhatAnExistingDenyButtonDoes() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val manager = requireNotNull(app.getSystemService(NotificationManager::class.java))
        val pc = DemoData.studio
        fun post(id: Long, option: PermissionOption): PendingIntent {
            val alert = SealedAlert(kind = "question", computer = pc.fingerprint.hex, pane = "p",
                permission = SealedAlert.Permission(id, listOf(option)))
            SheprdNotifications.postSealedAlert(app, pc, alert, LiveActivityStyle.STANDARD)
            return manager.activeNotifications.single().notification.actions.single().actionIntent
        }
        val deny = PermissionOption("reject/once", PermissionKind.REJECT_ONCE, "Deny")
        val first = post(7, deny)
        val second = post(8, deny)
        post(8, PermissionOption("approve", PermissionKind.ALLOW_ONCE, "Allow once"))
        for ((button, id) in listOf(first to 7L, second to 8L)) {
            val saved = shadowOf(button).savedIntent
            assertEquals(id, saved.getLongExtra(SheprdNotifications.EXTRA_PERMISSION_ID, -1))
            assertEquals(deny.id, saved.getStringExtra(SheprdNotifications.EXTRA_OPTION_ID))
        }
    }

    @Test fun replacingASuggestionCancelsTheOldButtonInsteadOfChangingItsText() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val manager = requireNotNull(app.getSystemService(NotificationManager::class.java))
        val pc = DemoData.studio
        fun post(text: String): PendingIntent {
            val alert = SealedAlert(kind = "turn_ended", computer = pc.fingerprint.hex, pane = "p", next = text)
            SheprdNotifications.postSealedAlert(app, pc, alert, LiveActivityStyle.STANDARD)
            return manager.activeNotifications.single().notification.actions.first().actionIntent
        }
        val old = post("Review this change")
        val current = post("Push this change")
        assertTrue(shadowOf(old).isCanceled)
        assertEquals("Push this change", shadowOf(current).savedIntent.getStringExtra(SheprdNotifications.EXTRA_NEXT_TEXT))
    }

    @Test fun clearingOrReplacingAfterUpgradeRemovesOnlyTheMatchingUntaggedAlert() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val manager = requireNotNull(app.getSystemService(NotificationManager::class.java))
        val old = DemoData.studio.copy(device = "Aa")
        val other = DemoData.laptop.copy(device = "BB", name = old.name)
        val pane = "shared/pane"
        val alert = SealedAlert(kind = "turn_ended", computer = other.fingerprint.hex, pane = pane)
        SheprdNotifications.postSealedAlert(app, other, alert, LiveActivityStyle.STANDARD)
        val current = manager.activeNotifications.single()

        // Previous builds used only the numeric ID, which collides for these two devices.
        val open = Intent(app, MainActivity::class.java).apply {
            action = Intent.ACTION_VIEW
            data = Uri.parse(ChatLink(old.fingerprint.hex.take(16), old.name, pane).toUriString())
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val legacy = current.notification.clone().apply {
            contentIntent = PendingIntent.getActivity(app, current.id, open,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }
        manager.notify(current.id, legacy)
        assertEquals(2, manager.activeNotifications.size)
        SheprdNotifications.cancelChatAlert(app, other, pane)
        assertEquals(legacy.contentIntent, manager.activeNotifications.single().notification.contentIntent)
        SheprdNotifications.cancelChatAlert(app, old, pane)
        assertTrue(manager.activeNotifications.isEmpty())

        manager.notify(current.id, legacy)
        SheprdNotifications.postSealedAlert(app, old, alert.copy(computer = old.fingerprint.hex), LiveActivityStyle.STANDARD)
        val replacement = manager.activeNotifications.single()
        assertTrue(replacement.tag != null)
    }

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

        SheprdNotifications.cancelChatAlert(app, first, pane)
        val remaining = manager.activeNotifications.single().notification
        val open = shadowOf(remaining.contentIntent).savedIntent
        assertEquals(PaneKey(second.device, pane), ChatLink.parse(requireNotNull(open.dataString))?.target(paired))
    }
}
