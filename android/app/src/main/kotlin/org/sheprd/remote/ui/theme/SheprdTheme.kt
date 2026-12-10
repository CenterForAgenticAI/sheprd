package org.sheprd.remote.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.sheprd.model.AppAppearance
import org.sheprd.model.AppFont
import org.sheprd.model.AppTextSize
import org.sheprd.model.Home
import org.sheprd.remote.R
import org.sheprd.remote.ui.design.LocalIsDarkTheme
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.token

/**
 * Semantic status and brand colors, backed by the shared design tokens
 * (`ui/design/Tokens.kt`, generated from design/mobile-tokens.json) so they
 * match the iOS app. Status and tone colors follow the app's appearance.
 */
object SheprdColors {
    val StatusBlocked: Color @Composable @ReadOnlyComposable get() = Tokens.Status.blocked.current
    val StatusWorking: Color @Composable @ReadOnlyComposable get() = Tokens.Status.working.current
    val StatusDone: Color @Composable @ReadOnlyComposable get() = Tokens.Status.done.current
    val StatusIdle: Color @Composable @ReadOnlyComposable get() = Tokens.Status.idle.current
    val StatusUnknown: Color @Composable @ReadOnlyComposable get() = Tokens.Status.unknown.current

    val PrAttention: Color @Composable @ReadOnlyComposable get() = Tokens.Tone.attention.current
    val PrHeld: Color @Composable @ReadOnlyComposable get() = Tokens.Tone.held.current
    val PrMerged: Color @Composable @ReadOnlyComposable get() = Tokens.Tone.merged.current
    val PrQueued: Color @Composable @ReadOnlyComposable get() = Tokens.Tone.queued.current
    val PrReady: Color @Composable @ReadOnlyComposable get() = Tokens.Tone.ready.current
    val PrWaiting: Color @Composable @ReadOnlyComposable get() = Tokens.Tone.waiting.current
    val PrOther: Color @Composable @ReadOnlyComposable get() = Tokens.Tone.other.current

    val TerminalBackground = Color(0xFF0E1116)
    val TerminalSurface = Color(0xFF161B22)
    val TerminalForeground = Color(0xFFE6EDF3)

    @Composable
    @ReadOnlyComposable
    fun statusColor(status: Home.AgentStatus): Color = status.token().current

    @Composable
    @ReadOnlyComposable
    fun prToneColor(tone: Home.PullRequest.Tone): Color = tone.token().current

    /** A brand tile color for an agent mark (`AgentMark.named`), or null for a neutral tile. */
    fun agentTile(mark: String): Color? = Tokens.agent[mark]

    @Composable
    @ReadOnlyComposable
    fun repoTint(label: String): Color = Tokens.repoTint(label).current
}

private val BrandDarkScheme = darkColorScheme(
    primary = Color(0xFF8AB4F8),
    onPrimary = Color(0xFF062E6F),
    primaryContainer = Color(0xFF1E3A5F),
    onPrimaryContainer = Color(0xFFD3E3FD),
    secondary = Color(0xFF6DD5C3),
    onSecondary = Color(0xFF003730),
    secondaryContainer = Color(0xFF114B43),
    onSecondaryContainer = Color(0xFFB5F2E6),
    tertiary = Color(0xFFFFB784),
    background = Color(0xFF0F1218),
    surface = Color(0xFF131720),
    surfaceVariant = Color(0xFF1E2430),
    surfaceContainerLow = Color(0xFF171C26),
    surfaceContainer = Color(0xFF1C222E),
    surfaceContainerHigh = Color(0xFF232A38),
)

private val BrandLightScheme = lightColorScheme(
    primary = Color(0xFF1A56DB),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFDAE6FF),
    onPrimaryContainer = Color(0xFF0A245E),
    secondary = Color(0xFF0D7A6B),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFC8F3EA),
    onSecondaryContainer = Color(0xFF00201C),
    tertiary = Color(0xFFC4552D),
    background = Color(0xFFF6F8FC),
    surface = Color(0xFFFDFEFF),
    surfaceVariant = Color(0xFFE7ECF5),
    surfaceContainerLow = Color(0xFFF2F5FB),
    surfaceContainer = Color(0xFFECEFF7),
    surfaceContainerHigh = Color(0xFFE3E8F2),
)

private val ExpressiveShapes = Shapes(
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(12.dp),
    medium = RoundedCornerShape(18.dp),
    large = RoundedCornerShape(24.dp),
    extraLarge = RoundedCornerShape(32.dp),
)

private val FiraCodeFamily = FontFamily(
    Font(R.font.fira_code_regular, FontWeight.Normal),
    Font(R.font.fira_code_regular, FontWeight.Medium),
    Font(R.font.fira_code_bold, FontWeight.SemiBold),
    Font(R.font.fira_code_bold, FontWeight.Bold),
)

private val MonaspaceNeonFamily = FontFamily(
    Font(R.font.monaspace_neon_regular, FontWeight.Normal),
    Font(R.font.monaspace_neon_regular, FontWeight.Medium),
    Font(R.font.monaspace_neon_bold, FontWeight.SemiBold),
    Font(R.font.monaspace_neon_bold, FontWeight.Bold),
)

private val MonaspaceKryptonFamily = FontFamily(
    Font(R.font.monaspace_krypton_regular, FontWeight.Normal),
    Font(R.font.monaspace_krypton_regular, FontWeight.Medium),
    Font(R.font.monaspace_krypton_bold, FontWeight.SemiBold),
    Font(R.font.monaspace_krypton_bold, FontWeight.Bold),
)

private val VictorMonoFamily = FontFamily(
    Font(R.font.victor_mono_regular, FontWeight.Normal),
    Font(R.font.victor_mono_regular, FontWeight.Medium),
    Font(R.font.victor_mono_bold, FontWeight.SemiBold),
    Font(R.font.victor_mono_bold, FontWeight.Bold),
)

private val FantasqueMonoFamily = FontFamily(
    Font(R.font.fantasque_sans_mono_regular, FontWeight.Normal),
    Font(R.font.fantasque_sans_mono_regular, FontWeight.Medium),
    Font(R.font.fantasque_sans_mono_bold, FontWeight.SemiBold),
    Font(R.font.fantasque_sans_mono_bold, FontWeight.Bold),
)

val LocalCodeFontFamily = staticCompositionLocalOf<FontFamily> { FontFamily.Monospace }

fun resolveFontFamily(font: AppFont): FontFamily = when (font) {
    AppFont.SYSTEM -> FontFamily.SansSerif
    AppFont.ROUNDED -> FontFamily.SansSerif
    AppFont.SERIF -> FontFamily.Serif
    AppFont.MONO -> FontFamily.Monospace
    AppFont.FIRA_CODE -> FiraCodeFamily
    AppFont.MONASPACE_NEON -> MonaspaceNeonFamily
    AppFont.MONASPACE_KRYPTON -> MonaspaceKryptonFamily
    AppFont.VICTOR_MONO -> VictorMonoFamily
    AppFont.FANTASQUE -> FantasqueMonoFamily
}

fun buildSheprdTypography(font: AppFont, textSize: AppTextSize): Typography {
    val family = resolveFontFamily(font)
    // Monospace glyphs are slightly wider; keep them optically balanced while lifting overall readability.
    val monoFactor = if (font.isMonospace) 0.94f else 1.0f
    val s = textSize.scale * monoFactor
    val tracking = if (font.isMonospace) (-0.2).sp else 0.sp

    fun style(
        sizeSp: Float,
        lineSp: Float,
        weight: FontWeight = FontWeight.Normal,
    ): TextStyle = TextStyle(
        fontFamily = family,
        fontWeight = weight,
        fontSize = (sizeSp * s).sp,
        lineHeight = (lineSp * s).sp,
        letterSpacing = tracking,
    )

    return Typography(
        displaySmall = style(34f, 42f, FontWeight.SemiBold),
        headlineMedium = style(26f, 34f, FontWeight.SemiBold),
        headlineSmall = style(23f, 30f, FontWeight.SemiBold),
        titleLarge = style(21f, 28f, FontWeight.SemiBold),
        titleMedium = style(17.5f, 24f, FontWeight.SemiBold),
        titleSmall = style(16f, 22f, FontWeight.Medium),
        bodyLarge = style(16.5f, 24f, FontWeight.Normal),
        bodyMedium = style(15.5f, 22.5f, FontWeight.Normal),
        bodySmall = style(14f, 20f, FontWeight.Normal),
        labelLarge = style(14.5f, 20f, FontWeight.Medium),
        labelMedium = style(13f, 18f, FontWeight.Medium),
        labelSmall = style(12f, 16f, FontWeight.Medium),
    )
}

@Composable
fun SheprdTheme(
    appearance: AppAppearance = AppAppearance.SYSTEM,
    dynamicColor: Boolean = false,
    appFont: AppFont = AppFont.SYSTEM,
    textSize: AppTextSize = AppTextSize.STANDARD,
    content: @Composable () -> Unit,
) {
    val dark = when (appearance) {
        AppAppearance.SYSTEM -> isSystemInDarkTheme()
        AppAppearance.LIGHT -> false
        AppAppearance.DARK -> true
    }
    val context = LocalContext.current
    val scheme = when {
        dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> BrandDarkScheme
        else -> BrandLightScheme
    }
    val typography = remember(appFont, textSize) { buildSheprdTypography(appFont, textSize) }
    val codeFamily = remember(appFont) {
        if (appFont.isMonospace) resolveFontFamily(appFont) else FontFamily.Monospace
    }
    CompositionLocalProvider(LocalCodeFontFamily provides codeFamily, LocalIsDarkTheme provides dark) {
        MaterialTheme(
            colorScheme = scheme,
            typography = typography,
            shapes = ExpressiveShapes,
            content = content,
        )
    }
}
