package org.sheprd.remote.ui.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import org.sheprd.model.Home

/** Whether the app draws dark, from the user's appearance setting; `SheprdTheme` provides it. */
val LocalIsDarkTheme = staticCompositionLocalOf { false }

/** This color for the current appearance. */
val ThemedColor.current: Color
    @Composable
    @ReadOnlyComposable
    get() = pick(LocalIsDarkTheme.current)

/** The token for an agent status, unresolved, for code that picks the appearance itself. */
fun Home.AgentStatus.token(): ThemedColor = when (this) {
    Home.AgentStatus.BLOCKED -> Tokens.Status.blocked
    Home.AgentStatus.WORKING -> Tokens.Status.working
    Home.AgentStatus.DONE -> Tokens.Status.done
    Home.AgentStatus.IDLE -> Tokens.Status.idle
    Home.AgentStatus.UNKNOWN -> Tokens.Status.unknown
}

/** The token for a pull request tone, unresolved. */
fun Home.PullRequest.Tone.token(): ThemedColor = when (this) {
    Home.PullRequest.Tone.ATTENTION -> Tokens.Tone.attention
    Home.PullRequest.Tone.HELD -> Tokens.Tone.held
    Home.PullRequest.Tone.MERGED -> Tokens.Tone.merged
    Home.PullRequest.Tone.QUEUED -> Tokens.Tone.queued
    Home.PullRequest.Tone.READY -> Tokens.Tone.ready
    Home.PullRequest.Tone.WAITING -> Tokens.Tone.waiting
    Home.PullRequest.Tone.OTHER -> Tokens.Tone.other
}
