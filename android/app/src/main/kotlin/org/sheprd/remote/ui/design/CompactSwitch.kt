package org.sheprd.remote.ui.design

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CornerSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * Picks one of a few lists, as tall as the filter chips it leads, where Material's
 * segmented buttons are taller and cut their labels if made this short. It grows
 * with the person's text size.
 */
@Composable
fun CompactSwitch(labels: List<String>, selected: Int, onSelect: (Int) -> Unit, modifier: Modifier = Modifier) {
    val round = CornerSize(50)
    val square = CornerSize(0)
    // The segments share their middle border.
    Row(modifier.selectableGroup(), horizontalArrangement = Arrangement.spacedBy((-1).dp)) {
        labels.forEachIndexed { index, label ->
            val on = index == selected
            val start = if (index == 0) round else square
            val end = if (index == labels.lastIndex) round else square
            Surface(
                selected = on,
                onClick = { onSelect(index) },
                modifier = Modifier.semantics { role = Role.RadioButton },
                shape = RoundedCornerShape(topStart = start, topEnd = end, bottomEnd = end, bottomStart = start),
                color = if (on) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent,
                contentColor = if (on) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
            ) {
                Box(
                    modifier = Modifier.heightIn(min = 32.dp).padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.xs),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
                }
            }
        }
    }
}
