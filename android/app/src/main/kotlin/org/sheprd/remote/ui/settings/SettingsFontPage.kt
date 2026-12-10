package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.sheprd.model.AppFont
import org.sheprd.model.AppTextSize
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsFootnote
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.settingsPositionFor
import org.sheprd.remote.ui.theme.resolveFontFamily

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun FontSettingsPage(
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val standardFonts = AppFont.entries.filterNot { it.isMonospace }
    val monoFonts = AppFont.entries.filter { it.isMonospace }
    val activeFamily = resolveFontFamily(settings.appFont)
    val monoFactor = if (settings.appFont.isMonospace) 0.94f else 1.0f
    val scale = settings.textSize.scale * monoFactor

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "preview") {
            SettingsSectionHeader(
                title = "Preview",
                trailing = "${settings.appFont.title} · ${settings.textSize.title}",
            )
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = "Sheprd · ${settings.appFont.title}",
                                fontFamily = activeFamily,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = (17.5f * scale).sp,
                                lineHeight = (24f * scale).sp,
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                            Text(
                                text = "The quick brown fox jumps over 0123456789 -> != []",
                                fontFamily = activeFamily,
                                fontSize = (14.5f * scale).sp,
                                lineHeight = (21f * scale).sp,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }

        item(key = "size") {
            SettingsSectionHeader(title = "Text Size", trailing = settings.textSize.title)
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        val sizes = AppTextSize.entries
                        sizes.forEachIndexed { idx, sz ->
                            val shortTitle = when (sz) {
                                AppTextSize.EXTRA_LARGE -> "XL"
                                else -> sz.title
                            }
                            SegmentedButton(
                                selected = settings.textSize == sz,
                                onClick = { onUpdate { it.copy(textSize = sz) } },
                                shape = SegmentedButtonDefaults.itemShape(idx, sizes.size),
                                label = {
                                    Text(
                                        text = shortTitle,
                                        maxLines = 1,
                                        softWrap = false,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                            )
                        }
                    }
                }
            }
        }

        item(key = "standard_fonts") {
            SettingsSectionHeader(title = "Standard Typefaces")
            SettingsExpressiveGroup {
                standardFonts.forEachIndexed { idx, font ->
                    FontChoiceRow(
                        font = font,
                        selected = settings.appFont == font,
                        position = settingsPositionFor(idx, standardFonts.size),
                        onClick = { onUpdate { it.copy(appFont = font) } },
                    )
                }
            }
        }

        item(key = "mono_fonts") {
            SettingsSectionHeader(
                title = "Monospace & Coding Fonts",
                trailing = "${monoFonts.size} fonts",
            )
            SettingsExpressiveGroup {
                monoFonts.forEachIndexed { idx, font ->
                    FontChoiceRow(
                        font = font,
                        selected = settings.appFont == font,
                        position = settingsPositionFor(idx, monoFonts.size),
                        onClick = { onUpdate { it.copy(appFont = font) } },
                    )
                }
            }
            SettingsFootnote("Monospace selections also style inline code blocks and diffs across the app.")
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun FontChoiceRow(
    font: AppFont,
    selected: Boolean,
    position: SettingsItemPosition,
    onClick: () -> Unit,
) {
    val family = resolveFontFamily(font)
    val containerColor = if (selected) {
        MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.42f)
    } else {
        MaterialTheme.colorScheme.surfaceContainer
    }
    SettingsCardItem(
        position = position,
        containerColor = containerColor,
        onClick = onClick,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            RadioButton(selected = selected, onClick = onClick)
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = font.title,
                    fontFamily = family,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = font.subtitle,
                    fontFamily = family,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (font.isMonospace) {
                Surface(
                    shape = RoundedCornerShape(8.dp),
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                ) {
                    Text(
                        text = "-> !=",
                        fontFamily = family,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                    )
                }
            }
        }
    }
}
