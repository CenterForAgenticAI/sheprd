package org.sheprd.remote.ui.chat

import android.os.Build
import android.widget.Toast
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import org.sheprd.model.UpdateLine
import org.sheprd.remote.ui.components.copyText

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChatPrompt(
    text: String,
    onFork: (() -> Unit)? = null,
    /** Set when an update from Sheprd woke the turn: its line stands for the prompt. */
    line: UpdateLine? = null,
    onRun: (Boolean) -> Unit = {},
    onEdit: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    var actions by remember(text) { mutableStateOf(false) }
    val edit = onEdit?.takeUnless { line != null }
    val hold = if (text.isBlank() && edit == null && onFork == null) Modifier else Modifier
        .pointerInput(text) { detectTapGestures(onLongPress = { actions = true }) }
        .semantics {
            if (onFork != null || edit != null) {
                customActions = buildList {
                    if (onFork != null) add(CustomAccessibilityAction("Fork from this prompt") {
                        onFork()
                        true
                    })
                    if (edit != null) add(CustomAccessibilityAction("Edit and rewind") {
                        edit()
                        true
                    })
                }
            }
            onLongClick("Prompt actions") {
                actions = true
                true
            }
        }
    if (line != null) {
        AutomaticUpdateLine(line, remember(text) { AutomaticUpdates.of(text) }, text, onRun, onLongClick = { actions = true })
    } else {
        Surface(
            color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f),
            shape = MaterialTheme.shapes.large,
            modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = text,
                    style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                    modifier = Modifier.weight(1f).then(hold).padding(14.dp),
                )
                if (onFork != null || edit != null) {
                    IconButton(onClick = { actions = true }) {
                        Icon(Icons.Default.MoreHoriz, "Prompt actions")
                    }
                }
            }
        }
    }
    if (actions) {
        ModalBottomSheet(onDismissRequest = { actions = false }) {
            if (edit != null) {
                TextButton(onClick = {
                    actions = false
                    edit()
                }, modifier = Modifier.fillMaxWidth()) { Text("Edit and rewind") }
            }
            if (text.isNotBlank()) TextButton(onClick = {
                actions = false
                if (!copyText(context, "Prompt", text)) {
                    Toast.makeText(context, "Couldn't copy prompt", Toast.LENGTH_SHORT).show()
                } else if (Build.VERSION.SDK_INT < 33) {
                    Toast.makeText(context, "Prompt copied", Toast.LENGTH_SHORT).show()
                }
            }, modifier = Modifier.fillMaxWidth()) { Text("Copy prompt") }
            if (onFork != null) TextButton(onClick = {
                actions = false
                onFork()
            }, modifier = Modifier.fillMaxWidth()) { Text("Fork from this prompt") }
        }
    }
}
