package org.sheprd.remote.ui.library

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.sheprd.model.LibraryPurgeAge
import org.sheprd.model.LibraryPurgeAnswer
import org.sheprd.model.LibraryPurgePlan
import org.sheprd.remote.data.LibraryController
import org.sheprd.remote.ui.design.SettingsChoiceRow
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.settingsPositionFor

/** Where a purge is: an age being chosen and sized, confirmed, running, or done. */
internal sealed interface PurgeStep {
    data object Choosing : PurgeStep
    data object Confirming : PurgeStep
    data object Purging : PurgeStep
    data object Done : PurgeStep
}

/**
 * Removes old files from the paired computers: the age first, sized by a dry
 * run on each computer, then a confirmation naming what goes and from where.
 */
@Composable
internal fun LibraryPurgeDialog(library: LibraryController, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var age by remember { mutableStateOf(LibraryPurgeAge.QUARTER) }
    // What was sized is exactly what goes: both ask with the same time.
    val before = remember(age) { LibraryController.purgeBefore(age) }
    var plan by remember(age) { mutableStateOf(library.purgePlan()) }
    var step by remember { mutableStateOf<PurgeStep>(PurgeStep.Choosing) }
    LaunchedEffect(before) {
        library.purge(library.purgePlan(), before, dryRun = true) { device, answer -> plan = plan.answered(device, answer) }
    }
    LibraryPurgeContent(
        age = age,
        plan = plan,
        step = step,
        onAge = { age = it },
        onContinue = { step = PurgeStep.Confirming },
        onPurge = {
            step = PurgeStep.Purging
            val confirmed = plan
            // A computer that was not sized was not agreed to.
            val running = LibraryPurgePlan(confirmed.purging.map { it.copy(answer = LibraryPurgeAnswer.Asking) })
            plan = running.copy(computers = running.computers + confirmed.keeping)
            scope.launch {
                library.purge(running, before, dryRun = false) { device, answer -> plan = plan.answered(device, answer) }
                step = PurgeStep.Done
            }
        },
        onDismiss = onDismiss,
    )
}

@Composable
internal fun LibraryPurgeContent(
    age: LibraryPurgeAge,
    plan: LibraryPurgePlan,
    step: PurgeStep,
    onAge: (LibraryPurgeAge) -> Unit,
    onContinue: () -> Unit,
    onPurge: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        // A running purge ends by itself, so it is not left half read.
        onDismissRequest = { if (step != PurgeStep.Purging) onDismiss() },
        title = {
            Text(
                when (step) {
                    PurgeStep.Choosing -> "Purge Old Files"
                    PurgeStep.Confirming -> "Purge files older than ${age.label}?"
                    PurgeStep.Purging -> "Purging Files"
                    PurgeStep.Done -> if (plan.total.files > 0) "Files Purged" else "Nothing Purged"
                },
            )
        },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                when (step) {
                    PurgeStep.Choosing -> ChooseAge(age, plan, onAge)
                    PurgeStep.Confirming -> Text(plan.confirmation(age))
                    PurgeStep.Purging -> Working("Purging ${LibraryWords.names(plan.computers.filter { it.answer == LibraryPurgeAnswer.Asking }.map { it.name })}…")
                    PurgeStep.Done -> Text("${plan.outcome}.")
                }
            }
        },
        confirmButton = {
            when (step) {
                PurgeStep.Choosing -> TextButton(onClick = onContinue, enabled = !plan.asking && plan.purging.isNotEmpty()) { Text("Continue") }
                PurgeStep.Confirming -> TextButton(onClick = onPurge) { Text("Purge Files", color = MaterialTheme.colorScheme.error) }
                PurgeStep.Purging -> Unit
                PurgeStep.Done -> TextButton(onClick = onDismiss) { Text("Done") }
            }
        },
        dismissButton = {
            if (step == PurgeStep.Choosing || step == PurgeStep.Confirming) TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}

@Composable
private fun ChooseAge(age: LibraryPurgeAge, plan: LibraryPurgePlan, onAge: (LibraryPurgeAge) -> Unit) {
    Text("Removes the copies your computers keep of files sent before then. They stay listed with their previews.")
    SettingsExpressiveGroup {
        LibraryPurgeAge.entries.forEachIndexed { index, option ->
            SettingsChoiceRow(
                title = "Older than ${option.label}",
                selected = option == age,
                position = settingsPositionFor(index, LibraryPurgeAge.entries.size),
                onClick = { onAge(option) },
            )
        }
    }
    val asking = plan.computers.filter { it.answer == LibraryPurgeAnswer.Asking }.map { it.name }
    if (asking.isNotEmpty()) Working("Checking ${LibraryWords.names(asking)}…")
    else Text(plan.sizeLabel, style = MaterialTheme.typography.titleSmall, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    plan.keepingLabel?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
}

@Composable
private fun Working(text: String) {
    Row(
        Modifier.padding(vertical = Tokens.Space.xxs).semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        CircularProgressIndicator(Modifier.size(Tokens.Icon.md), strokeWidth = 2.dp)
        Text(text)
    }
}
