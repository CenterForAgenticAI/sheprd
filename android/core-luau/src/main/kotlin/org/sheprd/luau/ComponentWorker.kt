package org.sheprd.luau

import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull

/** What a component shows now. */
sealed interface Shown {
    /** Loading, before its first view. */
    data object Starting : Shown

    /** Its last view; a null [tree] drew nothing. */
    data class Drawn(val tree: Node?) : Shown

    /** Its source, `update`, or `view` failed, which closed it. */
    data class Failed(val error: String) : Shown

    /** Closed to make room for others; it runs again from the start when asked. */
    data object Paused : Shown
}

/**
 * The thread chats' components run on. A state belongs to one thread, so
 * each opens, runs, and closes here and only its trees, results, and errors
 * leave. They take turns: one only runs when a control or its timer sends it
 * a message, and each call is bounded ([Limits]). So are its timers, all
 * together: they run one for [maxUntouched] nanoseconds at most between two
 * taps, and only while [show] says it is on screen.
 *
 * [onShown], [onSent], and [onLine] are called on that thread, with the owner and the
 * number of the load they come from, so a caller can tell a reload's from
 * an earlier one's. A view `answers` its load or a message sent to it, rather
 * than a timer.
 */
class ComponentWorker<Owner : Any>(
    private val onShown: (owner: Owner, run: Long, shown: Shown, answers: Boolean) -> Unit,
    private val onSent: (owner: Owner, run: Long, text: String) -> Unit,
    private val onLine: (owner: Owner, run: Long, line: String) -> Unit,
    private val maxUntouched: Long = MAX_UNTOUCHED,
) : AutoCloseable {
    private class Running(val component: Component, val run: Long) {
        /** The one timer it may have waiting. */
        var timer: ScheduledFuture<*>? = null

        /** Its timer's message, once that came due while it was off screen. */
        var late: JsonElement? = null

        /** Nanoseconds it ran since its last tap. */
        var untouched = 0L

        fun close() {
            timer?.cancel(false)
            component.close()
        }
    }

    private val executor = ScheduledThreadPoolExecutor(1) { job ->
        Thread(null, job, "sheprd-components", STACK).apply { isDaemon = true }
    }.apply {
        removeOnCancelPolicy = true
        executeExistingDelayedTasksAfterShutdownPolicy = false
    }

    /** Oldest load first; only the worker's thread touches it. */
    private val running = LinkedHashMap<Owner, Running>()
    private var onScreen: (Owner) -> Boolean = { true }

    /** Runs [source] for [owner] as load [run], replacing what it ran before. */
    fun load(owner: Owner, run: Long, source: String) = post {
        running.remove(owner)?.close()
        if (running.size >= MAX_RUNNING) {
            val (oldest, paused) = running.entries.first()
            running.remove(oldest)
            paused.close()
            onShown(oldest, paused.run, Shown.Paused, false)
        }
        val started = System.nanoTime()
        val shown = try {
            val component = Component.load(source)
            running[owner] = Running(component, run)
            Shown.Drawn(component.view())
        } catch (e: ComponentException) {
            failed(owner, e)
        } catch (e: LinkageError) {
            // No library for this phone's processor.
            failed(owner, e)
        }
        running[owner]?.untouched = System.nanoTime() - started
        onShown(owner, run, shown, true)
    }

    /** Hands a control's message to [owner]'s component. */
    fun send(owner: Owner, msg: JsonElement) = post { update(owner, msg, tapped = true) }

    /** Says which components a screen shows now; the others' timers wait until one does. */
    fun show(onScreen: (Owner) -> Boolean) = post {
        this.onScreen = onScreen
        for ((owner, held) in running.entries.toList()) {
            val msg = held.late ?: continue
            if (!onScreen(owner)) continue
            held.late = null
            fire(owner, held, msg)
        }
    }

    /** Closes [owner]'s component, its timer with it. */
    fun drop(owner: Owner) = post { running.remove(owner)?.close() }

    /** Closes every component, and the thread once they are. */
    override fun close() {
        post {
            running.values.forEach { it.close() }
            running.clear()
        }
        executor.shutdown()
    }

    private fun post(job: () -> Unit) {
        try {
            executor.execute(job)
        } catch (_: RejectedExecutionException) {
            // Closed: nothing shows its components any more.
        }
    }

    private fun failed(owner: Owner, error: Throwable): Shown {
        running.remove(owner)?.close()
        return Shown.Failed(error.message ?: error.javaClass.simpleName)
    }

    private fun update(owner: Owner, msg: JsonElement, tapped: Boolean) {
        val held = running[owner] ?: return
        val started = System.nanoTime()
        val shown = try {
            var sent = false
            var ran = false
            for (effect in held.component.update(msg)) {
                when (effect) {
                    // Only a tap sends, so a timer cannot fill the message box or open the
                    // keyboard while the person is elsewhere. One result per tap: a newer
                    // one would only bury it.
                    is Effect.Send -> if (tapped && !sent) {
                        sent = true
                        onSent(owner, held.run, sentText(effect.summary, effect.data))
                    }
                    // Only a tap runs a command, and one each.
                    is Effect.Shell -> if (tapped && !ran) {
                        ran = true
                        onLine(owner, held.run, effect.line)
                    }
                    // A spare timer is dropped.
                    is Effect.Timer -> if (held.timer == null && held.late == null) {
                        held.timer = executor.schedule(
                            { fire(owner, held, effect.msg ?: JsonNull) },
                            (effect.after * 1000).toLong(),
                            TimeUnit.MILLISECONDS,
                        )
                    }
                }
            }
            Shown.Drawn(held.component.view())
        } catch (e: ComponentException) {
            failed(owner, e)
        }
        held.untouched = if (tapped) 0 else held.untouched + (System.nanoTime() - started)
        onShown(owner, held.run, shown, tapped)
    }

    private fun fire(owner: Owner, held: Running, msg: JsonElement) {
        if (running[owner] !== held) return
        held.timer = null
        if (!onScreen(owner)) {
            held.late = msg
            return
        }
        // It keeps what it drew; a tap lets its timers run again.
        if (held.untouched < maxUntouched) update(owner, msg, tapped = false)
    }

    companion object {
        /** Components loaded at once; loading another pauses the one loaded longest ago. */
        const val MAX_RUNNING: Int = 16

        /**
         * How long timers may keep a component running, all together, before
         * it needs a tap: each run is bounded, but every one can set another off.
         */
        const val MAX_UNTOUCHED: Long = 5_000_000_000

        /** Luau parses nested source on the native stack, up to 1,000 deep. */
        internal const val STACK: Long = 8L * 1024 * 1024
    }
}
