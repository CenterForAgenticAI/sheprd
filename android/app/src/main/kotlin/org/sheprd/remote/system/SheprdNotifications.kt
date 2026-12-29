package org.sheprd.remote.system

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import org.sheprd.model.AgentMessage
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatLink
import org.sheprd.model.Computer
import org.sheprd.model.LiveActivityStyle
import org.sheprd.model.NextStep
import org.sheprd.model.PermissionKind
import org.sheprd.model.SealedAlert
import org.sheprd.remote.MainActivity
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.UserSettings

/**
 * Android notification center:
 * - High-priority Question alerts with inline Permission Answer buttons (never `allow_always` from lock screen)
 * - Direct Reply via `RemoteInput` for finished turns, and the agent's suggested next message
 * - Ongoing Live Progress notifications mirroring iOS Live Activities in all 5 styles
 *   (Private, Minimal, Standard, Complete, Geek), promoted to Live Updates on Android 16
 */
object SheprdNotifications {
    const val CHANNEL_QUESTIONS = "sheprd_questions"
    const val CHANNEL_LIVE = "sheprd_live_progress"
    const val CHANNEL_TURNS = "sheprd_turns"

    const val KEY_DIRECT_REPLY = "sheprd_reply_text"
    const val EXTRA_DEVICE = "device"
    const val EXTRA_PANE = "pane"
    const val EXTRA_PERMISSION_ID = "permission_id"
    const val EXTRA_OPTION_ID = "option_id"
    const val EXTRA_NEXT_TEXT = "next_text"
    const val ACTION_ANSWER = "org.sheprd.remote.ACTION_ANSWER"
    const val ACTION_REPLY = "org.sheprd.remote.ACTION_REPLY"
    const val ACTION_NEXT = "org.sheprd.remote.ACTION_NEXT"

    /** The most characters of a suggestion a notification action's title shows. */

    private const val LIVE_NOTIFICATION_ID = 4100
    private const val TEST_NOTIFICATION_ID = 4199

    fun createChannels(context: Context) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_QUESTIONS, "Questions & Approvals", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Alerts when an agent asks a question or waits for permission."
                enableVibration(true)
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_LIVE, "Live Agent Progress", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Ongoing progress notification for active agents across your computers."
                setShowBadge(false)
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_TURNS, "Finished Turns", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "Notifications when an agent finishes a turn."
            },
        )
    }

    fun hasPermission(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
        return ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
    }

    /**
     * The live agent notification, or null when no chat works or waits. [promote] asks Android 16
     * to show a working agent as a Live Update; pass false for a copy nothing refreshes, such as
     * the foreground service's start notification, so a stale chip cannot outlive the work.
     */
    fun buildLiveNotification(
        context: Context,
        state: FleetUiState,
        settings: UserSettings,
        promote: Boolean = true,
    ): Notification? {
        val focus: ChatItem = state.chatItems.firstOrNull { it.needsYou }
            ?: state.chatItems.firstOrNull { it.working }
            ?: return null

        val style = settings.liveStyle
        // The daemon's one-line excerpt of the agent's reply, without directives such as `::next`.
        val lastText = focus.chat.summary?.lastText?.let { AgentMessage.rowLine(it) }?.takeIf { it.isNotBlank() }
        val agentName = focus.chat.agent ?: "Agent"
        val title = when (style) {
            LiveActivityStyle.PRIVATE -> "$agentName · ${if (focus.needsYou) "Waiting" else "Working"}"
            LiveActivityStyle.MINIMAL -> focus.chat.title.ifBlank { agentName }
            else -> if (focus.needsYou) "Needs you · ${focus.chat.title}" else focus.chat.title.ifBlank { agentName }
        }
        val body = when (style) {
            LiveActivityStyle.PRIVATE -> "Open Sheprd for details"
            LiveActivityStyle.MINIMAL -> "${focus.computer.name} · ${if (focus.needsYou) "Needs you" else "Working"}"
            LiveActivityStyle.STANDARD -> focus.question?.title ?: lastText ?: "Working on ${focus.workspace.label}…"
            LiveActivityStyle.COMPLETE -> buildString {
                append("${focus.computer.name} · ${focus.workspace.label}\n")
                append(focus.question?.title ?: lastText ?: "Running…")
                focus.chat.summary?.usagePercent?.let { append(" · $it% context") }
            }
            LiveActivityStyle.GEEK -> focus.question?.title
                ?: "${focus.workspace.cwd} (${focus.workspace.branch ?: "detached"}) · ${lastText.orEmpty()}"
        }

        val openPending = PendingIntent.getActivity(
            context,
            focus.key.hashCode(),
            openAlertIntent(context, ChatLink.forChat(focus.computer, focus.chat.pane)),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val builder = NotificationCompat.Builder(
            context,
            if (focus.needsYou) CHANNEL_QUESTIONS else CHANNEL_LIVE,
        )
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(openPending)
            .setOngoing(focus.working)
            .setOnlyAlertOnce(!focus.needsYou)
            .setVisibility(
                if (style == LiveActivityStyle.PRIVATE) NotificationCompat.VISIBILITY_PRIVATE
                else NotificationCompat.VISIBILITY_PUBLIC,
            )

        if (focus.working) {
            val pct = focus.chat.summary?.usagePercent
            builder.setProgress(100, pct ?: 0, pct == null)
            if (promote) {
                // Android 16 Live Update: a status bar chip, the top of the shade, and the lock
                // screen, like an iOS Live Activity. Older versions ignore these calls. It follows
                // the phone's lock-screen privacy setting: when sensitive content is hidden there,
                // the lock screen shows a public copy with only the chip text, never chat details.
                val chip = liveUpdateChipText(state.chatItems.count { it.working })
                val publicCopy = NotificationCompat.Builder(context, CHANNEL_LIVE)
                    .setSmallIcon(R.drawable.ic_sheprd_tile)
                    .setContentTitle("Sheprd")
                    .setContentText(chip)
                    .setOngoing(true)
                    .setRequestPromotedOngoing(true)
                    .setShortCriticalText(chip)
                    .build()
                builder
                    .setRequestPromotedOngoing(true)
                    .setShortCriticalText(chip)
                    .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                    .setPublicVersion(publicCopy)
            }
        }

        // Inline answer buttons for waiting questions (never `allow_always` from notification)
        val question = focus.question
        if (question != null && style != LiveActivityStyle.PRIVATE) {
            question.options
                .filter { it.kind != PermissionKind.ALLOW_ALWAYS }
                .take(3)
                .forEachIndexed { idx, opt ->
                    val actionIntent = answerIntent(context, focus.computer.device, focus.chat.pane, question.id, opt.id)
                    val pi = PendingIntent.getBroadcast(
                        context,
                        (focus.key.hashCode() * 31) + idx,
                        actionIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    builder.addAction(0, opt.name, pi)
                }
        } else if (style != LiveActivityStyle.PRIVATE) {
            // Direct Reply action to send a quick follow-up prompt right from the shade
            val remoteInput = RemoteInput.Builder(KEY_DIRECT_REPLY).setLabel("Reply to $agentName").build()
            val replyIntent = Intent(context, NotificationActionReceiver::class.java).apply {
                action = ACTION_REPLY
                data = actionUri("reply", focus.computer.device, focus.chat.pane)
                putExtra(EXTRA_DEVICE, focus.computer.device)
                putExtra(EXTRA_PANE, focus.chat.pane)
            }
            val replyPi = PendingIntent.getBroadcast(
                context,
                focus.key.hashCode() + 99,
                replyIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
            )
            val replyAction = NotificationCompat.Action.Builder(0, "Reply", replyPi)
                .addRemoteInput(remoteInput)
                .build()
            builder.addAction(replyAction)
        }

        return builder.build()
    }

    fun syncLiveProgress(context: Context, state: FleetUiState, settings: UserSettings) {
        if (!hasPermission(context) || state.demoMode) return
        val nm = NotificationManagerCompat.from(context)
        val notif = buildLiveNotification(context, state, settings)
        if (notif != null) {
            try {
                nm.notify(LIVE_NOTIFICATION_ID, notif)
            } catch (_: SecurityException) {
            }
        } else {
            nm.cancel(LIVE_NOTIFICATION_ID)
        }
    }

    fun postTestNotification(context: Context, style: LiveActivityStyle) {
        if (!hasPermission(context)) return
        val title = when (style) {
            LiveActivityStyle.PRIVATE -> "Claude · Working"
            LiveActivityStyle.MINIMAL -> "Test Activity · Studio"
            else -> "Test Live Progress (${style.title})"
        }
        val text = when (style) {
            LiveActivityStyle.PRIVATE -> "Open Sheprd for details"
            LiveActivityStyle.GEEK -> "./gradlew :app:assembleDebug — 148 tests passed"
            else -> "Sheprd live notifications are working on this Android device."
        }
        val notif = NotificationCompat.Builder(context, CHANNEL_TURNS)
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(text)
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(TEST_NOTIFICATION_ID, notif)
        } catch (_: SecurityException) {
        }
    }

    /** Shows a decrypted sealed alert arriving via FCM + push relay. */
    fun postSealedAlert(
        context: Context,
        computer: Computer,
        alert: SealedAlert,
        liveStyle: LiveActivityStyle,
    ) {
        val deviceId = computer.device
        val computerName = computer.name
        if (!hasPermission(context)) return
        createChannels(context)
        val isPrivate = liveStyle == LiveActivityStyle.PRIVATE
        val kind = alert.parsedKind
        val channel = when {
            kind == SealedAlert.Kind.QUESTION || kind == SealedAlert.Kind.TERMINAL_ASKING || alert.wizz -> CHANNEL_QUESTIONS
            else -> CHANNEL_TURNS
        }
        val title = when {
            isPrivate && kind != SealedAlert.Kind.TEST -> "Sheprd · $computerName"
            alert.title.isNotBlank() -> alert.title
            else -> "Sheprd"
        }
        val body = when {
            isPrivate && kind != SealedAlert.Kind.TEST -> "Open Sheprd for details"
            alert.subtitle.isNotBlank() && alert.body.isNotBlank() -> "${alert.subtitle}\n${alert.body}"
            alert.body.isNotBlank() -> alert.body
            else -> alert.subtitle.ifBlank { "New activity" }
        }
        // The suggestions its actions send, shown whole in the body (as on iOS):
        // an action's title may be cut short, and a tap sends every word.
        val pullRequest = alert.pullRequest
        val suggestions = if (!isPrivate && kind == SealedAlert.Kind.TURN_ENDED) {
            // Reply, and Open PR when there is one, rank after the main suggestion and before the others.
            val otherActions = 1 + (if (pullRequest != null) 1 else 0)
            alert.nextSteps.take(NextStep.notificationSuggestions(alert.nextSteps.size, otherActions))
        } else {
            emptyList()
        }
        val shownBody = NextStep.notificationBody(body, suggestions)

        val link = if (kind == SealedAlert.Kind.TEST) null else ChatLink.forChat(computer, alert.pane)
        val notifId = alertNotificationId(deviceId, alert.pane)
        val openPending = PendingIntent.getActivity(
            context,
            notifId,
            openAlertIntent(context, link),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val builder = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(shownBody)
            .setStyle(NotificationCompat.BigTextStyle().bigText(shownBody))
            .setContentIntent(openPending)
            .setAutoCancel(true)
            .setVisibility(
                if (isPrivate) NotificationCompat.VISIBILITY_PRIVATE else NotificationCompat.VISIBILITY_PUBLIC,
            )

        if (alert.wizz) {
            builder.setVibrate(longArrayOf(0, 120, 80, 120, 80, 220))
        }

        // Inline permission answers for questions (never allow_always/reject_always from lock screen)
        val perm = alert.permission
        if (!isPrivate && kind == SealedAlert.Kind.QUESTION && perm != null) {
            perm.options
                .filter { it.kind != PermissionKind.ALLOW_ALWAYS && it.kind != PermissionKind.REJECT_ALWAYS }
                .take(3)
                .forEachIndexed { idx, opt ->
                    val actionIntent = answerIntent(context, deviceId, alert.pane, perm.id, opt.id)
                    val pi = PendingIntent.getBroadcast(
                        context,
                        (notifId * 31) + idx,
                        actionIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    builder.addAction(0, opt.name, pi)
                }
        } else if (!isPrivate && kind == SealedAlert.Kind.TURN_ENDED) {
            suggestions.firstOrNull()?.let { builder.addAction(nextAction(context, deviceId, alert.pane, notifId, it, 0)) }
            val remoteInput = RemoteInput.Builder(KEY_DIRECT_REPLY).setLabel("Next prompt").build()
            val replyIntent = Intent(context, NotificationActionReceiver::class.java).apply {
                action = ACTION_REPLY
                data = actionUri("reply", deviceId, alert.pane)
                putExtra(EXTRA_DEVICE, deviceId)
                putExtra(EXTRA_PANE, alert.pane)
            }
            val replyPi = PendingIntent.getBroadcast(
                context,
                notifId + 97,
                replyIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
            )
            builder.addAction(
                NotificationCompat.Action.Builder(0, "Reply", replyPi)
                    .addRemoteInput(remoteInput)
                    .build(),
            )
            pullRequest?.let { pr ->
                val prIntent = Intent(Intent.ACTION_VIEW, Uri.parse(pr.url))
                val prPi = PendingIntent.getActivity(
                    context,
                    notifId + 101,
                    prIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                builder.addAction(0, "Open PR #${pr.number}", prPi)
            }
            suggestions.drop(1).forEachIndexed { idx, text ->
                builder.addAction(nextAction(context, deviceId, alert.pane, notifId, text, idx + 1))
            }
        }

        try {
            NotificationManagerCompat.from(context).notify(actionUri("chat", deviceId, alert.pane).toString(), notifId, builder.build())
            if (link != null) cancelLegacyAlert(context, computer, alert.pane, notifId)
        } catch (_: SecurityException) {
        }
    }

    /** The action sending suggestion [index] (0 is the main one), with its own request code. */
    private fun nextAction(
        context: Context,
        deviceId: String,
        pane: String,
        notifId: Int,
        text: String,
        index: Int,
    ): NotificationCompat.Action {
        val nextIntent = Intent(context, NotificationActionReceiver::class.java).apply {
            action = ACTION_NEXT
            // Android tells PendingIntents apart by request code, action, and data, never
            // extras: naming the chat and suggestion here keeps one chat's button from
            // being re-pointed at another's when their request codes meet.
            data = actionUri("next", deviceId, pane, index)
            putExtra(EXTRA_DEVICE, deviceId)
            putExtra(EXTRA_PANE, pane)
            putExtra(EXTRA_NEXT_TEXT, text)
        }
        // 103 for the main one as before; 105 and 106 for the others, clear of Reply (97) and Open PR (101).
        val requestCode = notifId + if (index == 0) 103 else 104 + index
        val nextPi = PendingIntent.getBroadcast(
            context,
            requestCode,
            nextIntent,
            // A replacement turn may offer different text in the same slot.
            PendingIntent.FLAG_CANCEL_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Action.Builder(0, NextStep.actionTitle(text, index), nextPi)
            .setAuthenticationRequired(true)
            .build()
    }

    /** Shows a received phone self-test push notification. */
    fun postSelfTestReceipt(context: Context, title: String, body: String) {
        if (!hasPermission(context)) return
        createChannels(context)
        val notif = NotificationCompat.Builder(context, CHANNEL_TURNS)
            .setSmallIcon(R.drawable.ic_sheprd_tile)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(TEST_NOTIFICATION_ID, notif)
        } catch (_: SecurityException) {
        }
    }

    private fun openAlertIntent(context: Context, link: ChatLink?) =
        Intent(context, MainActivity::class.java).apply {
            action = Intent.ACTION_VIEW
            if (link != null) data = Uri.parse(link.toUriString())
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }

    fun cancelChatAlert(context: Context, computer: Computer, pane: String) {
        val id = alertNotificationId(computer.device, pane)
        NotificationManagerCompat.from(context).cancel(actionUri("chat", computer.device, pane).toString(), id)
        cancelLegacyAlert(context, computer, pane, id)
    }

    // Before tagged notifications, two chats could share a numeric ID. Only retire
    // the old alert if its actual tap intent matches the pre-upgrade chat link.
    private fun cancelLegacyAlert(context: Context, computer: Computer, pane: String, id: Int) {
        val link = ChatLink(computer.fingerprint.hex.take(16), computer.name, pane)
        val tap = PendingIntent.getActivity(
            context, id, openAlertIntent(context, link),
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        ) ?: return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        if (manager.activeNotifications.any { it.tag == null && it.id == id && it.notification.contentIntent == tap }) {
            manager.cancel(id)
        }
    }

    /** A replacement question can put a different decision in the same button slot.
     * Keep already displayed buttons bound to their original permission and option. */
    private fun answerIntent(context: Context, device: String, pane: String, permission: Long, option: String) =
        Intent(context, NotificationActionReceiver::class.java).apply {
            action = ACTION_ANSWER
            data = actionUri("answer", device, pane).buildUpon()
                .appendPath(permission.toString()).appendPath(option).build()
            putExtra(EXTRA_DEVICE, device)
            putExtra(EXTRA_PANE, pane)
            putExtra(EXTRA_PERMISSION_ID, permission)
            putExtra(EXTRA_OPTION_ID, option)
        }

    /** Extras alone cannot distinguish PendingIntents when request codes collide. */
    private fun actionUri(action: String, deviceId: String, pane: String, index: Int = 0): Uri =
        Uri.Builder()
            .scheme("sheprd-action")
            .authority(action)
            .appendPath(deviceId)
            .appendPath(pane)
            .appendPath(index.toString())
            .build()

    private fun alertNotificationId(deviceId: String, pane: String): Int =
        5000 + ((deviceId.hashCode() * 31 + pane.hashCode()) and 0x7fff)
}
