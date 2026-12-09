package org.sheprd.remote.ui.design.catalog

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Laptop
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.sheprd.model.Home
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.LocalIsDarkTheme
import org.sheprd.remote.ui.design.Pill
import org.sheprd.remote.ui.design.ThemedColor
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.icon
import org.sheprd.remote.ui.design.token
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun FoundationsPage() {
    CatalogSection("Agent status") {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            CatalogSamples.statuses.forEach { Swatch(it.label, it.token()) }
        }
    }
    CatalogSection("Pull request tones") {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s), verticalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
            Home.PullRequest.Tone.entries.forEach { tone -> Pill(tone.label, tone = tone.token().current, icon = tone.icon()) }
        }
    }
    CatalogSection("Agent tiles") {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            (Tokens.agent.keys + "other").forEach { name ->
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                    AgentIcon(name)
                    CatalogCaption(name)
                }
            }
        }
    }
    CatalogSection("Repository palette") {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            Tokens.repo.forEachIndexed { i, c -> Swatch("repo $i", ThemedColor(c, c)) }
        }
        CatalogCaption("“sheprd” → repo ${Tokens.repo.indexOf(Tokens.repoTint("sheprd"))}, the same on iOS")
    }
    CatalogSection("Type roles") {
        val t = MaterialTheme.typography
        TypeRow("screenTitle · headlineMedium", "Home", t.headlineMedium)
        TypeRow("sectionTitle · titleMedium", "Pull requests", t.titleMedium)
        TypeRow("rowTitle · bodyLarge", "Fix relay retry", t.bodyLarge)
        TypeRow("rowPreview · bodyMedium", "Tests pass, pushing…", t.bodyMedium.copy(color = MaterialTheme.colorScheme.onSurfaceVariant))
        TypeRow("meta · labelSmall", "studio · relay-fix", t.labelSmall.copy(color = MaterialTheme.colorScheme.onSurfaceVariant))
        TypeRow("time · labelMedium tnum", "12m · 3", t.labelMedium.copy(fontFeatureSettings = "tnum"))
        TypeRow("pill · labelSmall semibold", "relay", t.labelSmall.copy(fontWeight = FontWeight.SemiBold))
        TypeRow("code · user mono 13", "cargo test", t.bodySmall.copy(fontFamily = LocalCodeFontFamily.current))
    }
    CatalogSection("Spacing") {
        listOf(
            "xxs" to Tokens.Space.xxs, "xs" to Tokens.Space.xs, "s" to Tokens.Space.s, "m" to Tokens.Space.m,
            "l" to Tokens.Space.l, "xl" to Tokens.Space.xl, "xxl" to Tokens.Space.xxl, "xxxl" to Tokens.Space.xxxl,
        ).forEach { (name, value) ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                Box(Modifier.width(value).height(Tokens.Space.l).background(MaterialTheme.colorScheme.primary))
                CatalogCaption("$name · ${value.value.toInt()}")
            }
        }
    }
    CatalogSection("Radii") {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            listOf("xs" to Tokens.Radius.xs, "sm" to Tokens.Radius.sm, "md" to Tokens.Radius.md, "lg" to Tokens.Radius.lg, "xl" to Tokens.Radius.xl).forEach { (name, r) ->
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                    Box(Modifier.size(56.dp).clip(RoundedCornerShape(r)).background(MaterialTheme.colorScheme.surfaceContainerHighest))
                    CatalogCaption("$name ${r.value.toInt()}")
                }
            }
        }
    }
    CatalogSection("Icon sizes") {
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xl)) {
            listOf(
                "badge" to Tokens.Icon.badge, "xs" to Tokens.Icon.xs, "sm" to Tokens.Icon.sm, "md" to Tokens.Icon.md,
                "lg" to Tokens.Icon.lg, "xl" to Tokens.Icon.xl,
            ).forEach { (name, size) -> IconSample(name, size) }
        }
        CatalogCaption("badge is only for the glyph inside a status badge; nothing else goes below xs. Touch targets are at least ${Tokens.Size.tapTarget.value.toInt()}.")
    }
}

@Composable
private fun Swatch(name: String, color: ThemedColor) {
    val dark = LocalIsDarkTheme.current
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs), modifier = Modifier.width(72.dp)) {
        Box(
            Modifier
                .size(44.dp)
                .clip(RoundedCornerShape(Tokens.Radius.sm))
                .background(color.current)
                .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(Tokens.Radius.sm)),
        )
        Text(name, style = MaterialTheme.typography.labelSmall, textAlign = TextAlign.Center, maxLines = 1)
        CatalogCaption(hex(color.pick(dark)))
    }
}

private fun hex(c: Color): String = "#%06X".format(c.toArgb() and 0xFFFFFF)

@Composable
private fun TypeRow(role: String, sample: String, style: TextStyle) {
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
        CatalogCaption(role)
        Text(sample, style = style)
    }
}

@Composable
private fun IconSample(name: String, size: Dp) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
        Icon(Icons.Rounded.Laptop, contentDescription = null, modifier = Modifier.size(size))
        CatalogCaption("$name ${size.value.toInt()}")
    }
}
