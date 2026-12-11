package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.UnfoldMore
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.theme.SheprdColors

@Immutable
data class ComputerSelectOption(
    val id: String,
    val name: String,
    val subtitle: String? = null,
    val online: Boolean = true,
    val enabled: Boolean = true,
)

fun MachineState.toSelectOption(): ComputerSelectOption {
    val isOnline = status == MachineLinkState.ONLINE
    val statusText = when (status) {
        MachineLinkState.ONLINE -> "Online"
        MachineLinkState.CONNECTING -> "Connecting…"
        MachineLinkState.OFFLINE -> "Offline"
        MachineLinkState.REVOKED -> "Unpaired"
        MachineLinkState.OUTDATED -> "Update needed"
    }
    return ComputerSelectOption(
        id = computer.device,
        name = computer.name,
        subtitle = statusText,
        online = isOnline,
        enabled = true,
    )
}

/**
 * Compact single-row computer selector that scales from 2 hosts to 50+ hosts:
 * - Shows the currently selected computer with online indicator.
 * - When [onOpenFullPicker] is provided (e.g. full-screen stack navigation), pushes the
 *   searchable [ComputerPickerView] directly onto the form's navigation stack.
 * - Otherwise opens a searchable modal [Dialog] (never a nested popup menu that could
 *   collapse a parent bottom sheet).
 */
@Composable
fun ComputerSelectField(
    options: List<ComputerSelectOption>,
    selectedId: String?,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onOpenFullPicker: (() -> Unit)? = null,
) {
    var dialogOpen by remember { mutableStateOf(false) }

    val selected = remember(options, selectedId) {
        options.firstOrNull { it.id == selectedId } ?: options.firstOrNull()
    }
    val ordered = remember(options) {
        options.sortedWith(compareByDescending<ComputerSelectOption> { it.enabled }.thenByDescending { it.online })
    }

    Card(
        modifier = modifier
            .fillMaxWidth()
            .clickable(enabled = enabled && ordered.size > 1) {
                if (onOpenFullPicker != null) onOpenFullPicker() else dialogOpen = true
            },
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(34.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(MaterialTheme.colorScheme.surfaceContainerHigh),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Default.Computer,
                    contentDescription = null,
                    tint = if (selected?.enabled != false) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
                    modifier = Modifier.size(18.dp),
                )
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(3.dp)
                        .size(8.dp)
                        .clip(CircleShape)
                        .background(
                            if (selected?.online == true) SheprdColors.StatusIdle
                            else MaterialTheme.colorScheme.outlineVariant,
                        ),
                )
            }

            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(
                    text = selected?.name ?: "Choose a computer",
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = if (selected != null) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                selected?.subtitle?.takeIf { it.isNotBlank() }?.let { sub ->
                    Text(
                        text = sub,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            if (ordered.size > 1) {
                Icon(
                    imageVector = if (onOpenFullPicker != null) Icons.Default.ChevronRight else Icons.Default.UnfoldMore,
                    contentDescription = "Choose computer",
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
    }

    if (dialogOpen) {
        Dialog(onDismissRequest = { dialogOpen = false }) {
            Surface(
                shape = RoundedCornerShape(24.dp),
                color = MaterialTheme.colorScheme.surface,
                modifier = Modifier.fillMaxWidth().heightIn(min = 360.dp, max = 560.dp),
            ) {
                ComputerPickerView(
                    options = ordered,
                    selectedId = selected?.id,
                    fullScreen = false,
                    onSelect = { id ->
                        dialogOpen = false
                        onSelect(id)
                    },
                    onBack = { dialogOpen = false },
                )
            }
        }
    }
}

/**
 * Searchable, virtualized computer picker used either full-screen in stack navigation or inside
 * a modal dialog, scaling smoothly to 50+ hosts.
 */
@Composable
fun ComputerPickerView(
    options: List<ComputerSelectOption>,
    selectedId: String?,
    onSelect: (String) -> Unit,
    onBack: () -> Unit,
    fullScreen: Boolean = true,
) {
    var query by remember { mutableStateOf("") }
    val filtered = remember(options, query) {
        val q = query.trim().lowercase()
        val base = options.sortedWith(
            compareByDescending<ComputerSelectOption> { it.enabled }.thenByDescending { it.online },
        )
        if (q.isEmpty()) base
        else base.filter {
            q in it.name.lowercase() || q in it.subtitle.orEmpty().lowercase()
        }
    }

    Column(
        modifier = if (fullScreen) {
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .imePadding()
        } else {
            Modifier
                .fillMaxWidth()
                .heightIn(min = 360.dp, max = 560.dp)
        },
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
            }
            Text(
                "Choose Computer",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            Text(
                "${options.size}",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(end = 12.dp),
            )
        }

        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f))

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("Search computers…") },
            leadingIcon = { Icon(Icons.Default.Search, contentDescription = null) },
            trailingIcon = {
                if (query.isNotEmpty()) {
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Default.Close, contentDescription = "Clear search")
                    }
                }
            },
            singleLine = true,
            shape = MaterialTheme.shapes.large,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 10.dp),
        )

        if (filtered.isEmpty()) {
            Box(
                modifier = Modifier.fillMaxWidth().padding(32.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "No computers match \"$query\".",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxWidth().weight(1f),
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 16.dp),
            ) {
                itemsIndexed(filtered, key = { _, opt -> opt.id }) { idx, option ->
                    val isSelected = option.id == selectedId
                    val shape = when {
                        filtered.size == 1 -> RoundedCornerShape(18.dp)
                        idx == 0 -> RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp)
                        idx == filtered.lastIndex -> RoundedCornerShape(bottomStart = 18.dp, bottomEnd = 18.dp)
                        else -> RectangleShape
                    }
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable(enabled = option.enabled) { onSelect(option.id) }
                                .padding(horizontal = 14.dp, vertical = 13.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(9.dp)
                                    .clip(CircleShape)
                                    .background(
                                        if (option.online) SheprdColors.StatusIdle
                                        else MaterialTheme.colorScheme.outlineVariant,
                                    ),
                            )
                            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                                Text(
                                    text = option.name,
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                                    color = if (option.enabled) MaterialTheme.colorScheme.onSurface
                                    else MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                option.subtitle?.takeIf { it.isNotBlank() }?.let { sub ->
                                    Text(
                                        text = sub,
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            if (isSelected) {
                                Icon(
                                    Icons.Default.Check,
                                    contentDescription = "Selected",
                                    tint = MaterialTheme.colorScheme.primary,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        }
                        if (idx < filtered.lastIndex) {
                            HorizontalDivider(
                                modifier = Modifier.padding(horizontal = 14.dp),
                                color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f),
                            )
                        }
                    }
                }
            }
        }
    }
}
