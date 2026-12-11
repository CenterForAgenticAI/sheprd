package org.sheprd.luau

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The cases both phones and the desktop are held to
 * (`design/components/fixtures`), replayed as
 * `crates/sheprd-mods/src/tests/phone.rs` does.
 */
class ComponentFixtureTests {
    private val fixtures = File(System.getProperty("sheprd.components"), "fixtures")
        .listFiles { file -> file.extension == "luau" }!!
        .sorted()

    @Test
    fun everyFixtureDrawsAsRecorded() {
        assertTrue("${fixtures.size} fixtures", fixtures.size >= 3)
        for (source in fixtures) {
            val steps = Json.parseToJsonElement(source.resolveSibling("${source.nameWithoutExtension}.json").readText()).jsonArray
            Component.load(source.readText()).use { component ->
                steps.map { it.jsonObject }.forEachIndexed { index, step ->
                    val at = "${source.name} step $index"
                    step["send"]?.let { assertEquals(at, step.getValue("effects"), component.updateJson(it)) }
                    assertEquals(at, step.getValue("view"), component.viewJson())
                }
            }
        }
    }

    @Test
    fun everyFixtureReadsAsTheModelTheAppDraws() {
        for (source in fixtures) {
            val steps = Json.parseToJsonElement(source.resolveSibling("${source.nameWithoutExtension}.json").readText()).jsonArray
            Component.load(source.readText()).use { component ->
                for (step in steps.map { it.jsonObject }) {
                    step["send"]?.let { assertEquals(step.getValue("effects").jsonArray.size, component.update(it).size) }
                    assertEquals(step["view"] == JsonNull, component.view() == null)
                }
            }
        }
    }
}
