package org.sheprd.remote.ui.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.theme.SheprdTheme

/**
 * A filled text field with no underline or outline: the container-high fill
 * in a rounded shape. Search uses a capsule; the composer uses `Tokens.Radius.lg`.
 */
@Composable
fun FilledField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    leadingIcon: ImageVector? = null,
    shape: Shape = RoundedCornerShape(Tokens.Radius.lg),
    singleLine: Boolean = false,
    maxLines: Int = if (singleLine) 1 else 5,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
) {
    val fill = MaterialTheme.colorScheme.surfaceContainerHigh
    TextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier,
        placeholder = { Text(placeholder, maxLines = 1) },
        leadingIcon = leadingIcon?.let { icon ->
            { Icon(icon, contentDescription = null, modifier = Modifier.size(Tokens.Icon.md)) }
        },
        singleLine = singleLine,
        maxLines = maxLines,
        visualTransformation = visualTransformation,
        keyboardOptions = keyboardOptions,
        shape = shape,
        colors = TextFieldDefaults.colors(
            focusedContainerColor = fill,
            unfocusedContainerColor = fill,
            disabledContainerColor = fill,
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
            disabledIndicatorColor = Color.Transparent,
        ),
    )
}

/** The search field: a filled capsule with a search glyph. */
@Composable
fun SearchField(value: String, onValueChange: (String) -> Unit, placeholder: String, modifier: Modifier = Modifier) {
    FilledField(
        value = value,
        onValueChange = onValueChange,
        placeholder = placeholder,
        modifier = modifier.fillMaxWidth(),
        leadingIcon = Icons.Rounded.Search,
        shape = RoundedCornerShape(50),
        singleLine = true,
    )
}

/**
 * The composer's layout, as on iOS: one capsule holding attach, the field,
 * then one trailing button that is the microphone while empty and send once
 * there is text.
 */
@Composable
fun ComposerBar(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    onAttach: () -> Unit,
    onSend: () -> Unit,
    onDictate: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Tokens.Radius.lg))
            .background(MaterialTheme.colorScheme.surfaceContainerHigh),
        verticalAlignment = Alignment.Bottom,
    ) {
        // A 56 field and 48 buttons: 4 above and below keeps each button on
        // the field's first line as the draft grows.
        val onFirstLine = Modifier.padding(vertical = 4.dp)
        IconCircleButton(Icons.Rounded.Add, "Attach", onClick = onAttach, modifier = onFirstLine)
        FilledField(value = value, onValueChange = onValueChange, placeholder = placeholder, modifier = Modifier.weight(1f))
        if (value.isBlank()) {
            IconCircleButton(Icons.Rounded.Mic, "Dictate", onClick = onDictate, modifier = onFirstLine)
        } else {
            IconCircleButton(Icons.Rounded.ArrowUpward, "Send", onClick = onSend, role = ButtonRole.PROMINENT, modifier = onFirstLine)
        }
    }
}

@Preview(name = "Fields")
@Composable
private fun FieldsPreview() {
    SheprdTheme {
        Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            var query by remember { mutableStateOf("") }
            SearchField(query, { query = it }, "Workspaces, chats, terminals")
            var draft by remember { mutableStateOf("Ship it") }
            ComposerBar(draft, { draft = it }, "Message Claude", onAttach = {}, onSend = {}, onDictate = {})
        }
    }
}
