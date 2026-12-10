package org.sheprd.remote.ui.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.theme.SheprdTheme

/** One tab of a [FloatingTabBar]. It shows no words, so [label] is what TalkBack reads. */
class FloatingTab(
    val label: String,
    val icon: Painter,
    val selected: Boolean,
    val onSelect: () -> Unit,
    /** How many things wait in the tab; none shows no badge. */
    val count: Int = 0,
    /** What [count] counts, for TalkBack ("3 agents waiting"). */
    val countLabel: String? = null,
)

/** The room a list leaves below its last row, over the system's own bar, to scroll clear of a [FloatingTabBar]. */
val FloatingTabBarInset = 92.dp

/**
 * The phone's navigation: the tabs in a capsule that floats over the list, and
 * the one thing done most, [onAdd], as a round button under the right thumb.
 * Touches between the two reach the list beneath.
 */
@Composable
fun FloatingTabBar(
    tabs: List<FloatingTab>,
    modifier: Modifier = Modifier,
    addLabel: String = "New Workspace",
    onAdd: (() -> Unit)? = null,
) {
    val ground = MaterialTheme.colorScheme.background
    Row(
        modifier = modifier
            .fillMaxWidth()
            .background(Brush.verticalGradient(0f to ground.copy(alpha = 0f), 0.7f to ground.copy(alpha = 0.9f)))
            .windowInsetsPadding(WindowInsets.navigationBars)
            .padding(start = Tokens.Space.xl, end = Tokens.Space.xl, top = Tokens.Space.xl, bottom = Tokens.Space.l),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Surface(
            shape = CircleShape,
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            shadowElevation = 4.dp,
        ) {
            Row(Modifier.padding(Tokens.Space.s).selectableGroup(), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                tabs.forEach { FloatingTabItem(it) }
            }
        }
        if (onAdd != null) {
            FloatingActionButton(
                onClick = onAdd,
                shape = CircleShape,
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            ) {
                Icon(Icons.Rounded.Add, contentDescription = addLabel, modifier = Modifier.size(Tokens.Icon.xl))
            }
        }
    }
}

@Composable
private fun FloatingTabItem(tab: FloatingTab) {
    val fill = if (tab.selected) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent
    val ink = if (tab.selected) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant
    Box(
        modifier = Modifier
            .size(width = 64.dp, height = Tokens.Size.tapTargetAndroid)
            .clip(CircleShape)
            .background(fill)
            .selectable(selected = tab.selected, role = Role.Tab, onClick = tab.onSelect)
            .semantics {
                contentDescription = tab.label
                if (tab.count > 0 && tab.countLabel != null) stateDescription = tab.countLabel
            },
        contentAlignment = Alignment.Center,
    ) {
        BadgedBox(
            badge = { if (tab.count > 0) Badge(Modifier.clearAndSetSemantics {}) { Text("${tab.count}") } },
        ) {
            Icon(tab.icon, contentDescription = null, tint = ink, modifier = Modifier.size(Tokens.Icon.lg))
        }
    }
}

@Preview(name = "Floating tab bar")
@Composable
private fun FloatingTabBarPreview() {
    SheprdTheme {
        FloatingTabBar(
            tabs = listOf(
                FloatingTab("Home", rememberVectorPainter(Icons.Default.Home), selected = true, onSelect = {}, count = 3),
                FloatingTab("Workspaces", rememberVectorPainter(Icons.Default.Layers), selected = false, onSelect = {}),
            ),
            onAdd = {},
        )
    }
}
