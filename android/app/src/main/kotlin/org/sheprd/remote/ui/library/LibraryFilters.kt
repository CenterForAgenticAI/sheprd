package org.sheprd.remote.ui.library

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.FilterList
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.SmartToy
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.LibraryAuthor
import org.sheprd.model.LibraryMerge
import org.sheprd.model.LibraryQuery
import org.sheprd.model.LibraryShelf
import org.sheprd.remote.ui.design.Tokens

private val LibraryAuthor.label: String
    get() = when (this) {
        LibraryAuthor.USER -> "Sent by Me"
        LibraryAuthor.AGENT -> "Sent by Agents"
    }

private val LibraryAuthor.icon: ImageVector
    get() = when (this) {
        LibraryAuthor.USER -> Icons.Rounded.Person
        LibraryAuthor.AGENT -> Icons.Rounded.SmartToy
    }

/** The filter button, marked while a filter is on, with its menu: who sent it, computer, repository. */
@Composable
internal fun LibraryFilterButton(shelves: List<LibraryShelf>, query: LibraryQuery, onQuery: (LibraryQuery) -> Unit) {
    var shown by remember { mutableStateOf(false) }
    fun choose(next: LibraryQuery) {
        shown = false
        onQuery(next)
    }
    Box {
        IconButton(onClick = { shown = true }) {
            Box {
                Icon(
                    Icons.Rounded.FilterList,
                    contentDescription = if (query.filtered) "Filter the Library (active)" else "Filter the Library",
                    tint = if (query.filtered) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (query.filtered) {
                    Box(Modifier.align(Alignment.TopEnd).size(Tokens.Size.unreadDot).clip(CircleShape).background(MaterialTheme.colorScheme.primary))
                }
            }
        }
        DropdownMenu(expanded = shown, onDismissRequest = { shown = false }) {
            if (query.filtered) {
                DropdownMenuItem(
                    text = { Text("Show Everything") },
                    leadingIcon = { Icon(Icons.Rounded.Close, contentDescription = null, modifier = Modifier.size(Tokens.Icon.md)) },
                    onClick = { choose(query.copy(author = null, host = null, repository = null)) },
                )
                HorizontalDivider()
            }
            LibraryAuthor.entries.forEach { author ->
                FilterItem(author.label, author.icon, query.author == author) { choose(query.copy(author = author.takeIf { query.author != it })) }
            }
            val hosts = LibraryMerge.hosts(shelves)
            if (hosts.size > 1) {
                HorizontalDivider()
                hosts.forEach { host ->
                    FilterItem(host.label, Icons.Rounded.Computer, query.host == host.id) { choose(query.copy(host = host.id.takeIf { query.host != it })) }
                }
            }
            val repositories = LibraryMerge.repositories(shelves)
            if (repositories.isNotEmpty()) {
                HorizontalDivider()
                repositories.forEach { name ->
                    FilterItem(name, Icons.Rounded.Folder, query.repository == name) { choose(query.copy(repository = name.takeIf { query.repository != it })) }
                }
            }
        }
    }
}

@Composable
private fun FilterItem(label: String, icon: ImageVector, chosen: Boolean, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        leadingIcon = { Icon(icon, contentDescription = null, modifier = Modifier.size(Tokens.Icon.md)) },
        trailingIcon = if (chosen) ({ Icon(Icons.Rounded.Check, contentDescription = null, modifier = Modifier.size(Tokens.Icon.sm)) }) else null,
        onClick = onClick,
        modifier = Modifier.semantics { selected = chosen },
    )
}

/** The filters that are on, each cleared by a tap. */
@Composable
internal fun LibraryFilterChips(shelves: List<LibraryShelf>, query: LibraryQuery, onQuery: (LibraryQuery) -> Unit) {
    if (!query.filtered) return
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.xs),
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        query.author?.let { author -> Chip(author.label) { onQuery(query.copy(author = null)) } }
        query.host?.let { id ->
            val label = LibraryMerge.hosts(shelves).firstOrNull { it.id == id }?.label ?: "Computer"
            Chip(label) { onQuery(query.copy(host = null)) }
        }
        query.repository?.let { name -> Chip(name) { onQuery(query.copy(repository = null)) } }
    }
}

@Composable
private fun Chip(label: String, onClear: () -> Unit) {
    FilterChip(
        selected = true,
        onClick = onClear,
        label = { Text(label) },
        trailingIcon = { Icon(Icons.Rounded.Close, contentDescription = "Clear", modifier = Modifier.size(14.dp)) },
    )
}
