package org.sheprd.remote.ui.components

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import org.sheprd.model.RowMarkdown

/**
 * An agent row's title or preview with its inline Markdown drawn
 * (`RowMarkdown`): bold, italic, monospaced code on a tint, and links underlined
 * in the accent colour, as the chat draws them. Links stay untappable; the whole row opens the chat.
 */
@Composable
internal fun rememberRowMarkdown(
    text: String,
    codeBg: Color = MaterialTheme.colorScheme.surfaceVariant,
): AnnotatedString {
    val linkColor = MaterialTheme.colorScheme.primary
    return remember(text, codeBg, linkColor) { rowMarkdown(text, codeBg, linkColor) }
}

private fun rowMarkdown(text: String, codeBg: Color, linkColor: Color): AnnotatedString = buildAnnotatedString {
    for (span in RowMarkdown.spans(text)) {
        val style = SpanStyle(
            fontWeight = if (span.bold) FontWeight.SemiBold else if (span.link) FontWeight.Medium else null,
            fontStyle = if (span.italic) FontStyle.Italic else null,
            fontFamily = if (span.code) FontFamily.Monospace else null,
            background = if (span.code) codeBg else Color.Unspecified,
            color = if (span.link) linkColor else Color.Unspecified,
            textDecoration = if (span.link) TextDecoration.Underline else null,
        )
        withStyle(style) { append(span.text) }
    }
}
