package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.ActionButton

/**
 * A row of an agent's action buttons as Material 3 pills: the first filled (primary), the rest
 * tonal. A tap opens the link through [onOpenLink], the same handler a link in the reply's prose uses.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ActionButtonRow(buttons: List<ActionButton>, onOpenLink: (String) -> Unit) {
    FlowRow(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        buttons.forEachIndexed { index, button ->
            val modifier = Modifier.heightIn(min = 48.dp)
            val onClick = { onOpenLink(button.url) }
            val label: @Composable () -> Unit = {
                Text(button.label, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (index == 0) {
                Button(onClick = onClick, modifier = modifier) { label() }
            } else {
                FilledTonalButton(onClick = onClick, modifier = modifier) { label() }
            }
        }
    }
}
