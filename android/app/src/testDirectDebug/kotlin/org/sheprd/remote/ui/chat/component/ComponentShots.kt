package org.sheprd.remote.ui.chat.component

import android.app.Application
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import java.io.File
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.PaneKey
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.catalog.AgentViewSamples
import org.sheprd.remote.ui.theme.SheprdTheme

/**
 * Draws each catalog component on a 360 dp phone, light, dark, and with
 * text at 200%; with `-Psheprd.shots=DIR` it also leaves the pictures there.
 */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h1400dp-xhdpi")
class ComponentShots(private val name: String) {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private fun draw(appearance: AppAppearance, scale: Float, as_: String) {
        val store = ComponentStore { _, _ -> }
        val key = ComponentKey(PaneKey("a", "b"), name)
        val source = sources.getValue(name)
        compose.setContent {
            SheprdTheme(appearance = appearance) {
                val density = LocalDensity.current
                CompositionLocalProvider(
                    LocalDensity provides Density(density.density, scale),
                    LocalContentColor provides MaterialTheme.colorScheme.onSurface,
                ) {
                    Column(Modifier.background(MaterialTheme.colorScheme.background).fillMaxWidth().padding(Tokens.Space.xl)) {
                        ComponentFenceCard(store, key, source, onOpenLink = {}) {}
                    }
                }
            }
        }
        compose.awaits { store.slot(key, source)?.busy == false }
        compose.shoot("$name-$as_")
        store.close()
    }

    @Test
    fun dark() = draw(AppAppearance.DARK, 1f, "dark")

    @Test
    fun light() = draw(AppAppearance.LIGHT, 1f, "light")

    @Test
    fun largeText() = draw(AppAppearance.DARK, 2f, "text-200")

    companion object {
        private val sources: Map<String, String> = buildMap {
            AgentViewSamples.looks.forEach { put("look-$it", AgentViewSamples.release(it)) }
            put("charts", AgentViewSamples.CHARTS)
            put("wide-table", AgentViewSamples.WIDE)
            put("no-card", AgentViewSamples.LOOSE)
            put("controls", TestComponents.PLAIN)
            put("stopped", AgentViewSamples.BROKEN)
            File("../../design/components/fixtures").listFiles { file -> file.extension == "luau" }!!
                .forEach { put("fixture-${it.nameWithoutExtension}", it.readText()) }
        }

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun names(): List<Array<Any>> = sources.keys.map { arrayOf(it) }
    }
}
