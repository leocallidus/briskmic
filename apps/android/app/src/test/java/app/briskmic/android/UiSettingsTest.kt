package app.briskmic.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UiSettingsTest {
    @Test
    fun freshProfileFollowsSystemWithStandardLayout() {
        val s = UiSettingsMigrator.migrate(emptyMap())
        assertEquals(2, s.schema)
        assertEquals(0, s.theme)
        assertEquals("system", s.language)
        assertEquals("standard", s.layout)
    }

    @Test
    fun p0ThemeHistoryMigratesToSchema2AndKeepsRussian() {
        val s = UiSettingsMigrator.migrate(mapOf("theme" to 2))
        assertEquals(2, s.schema)
        assertEquals(2, s.theme)
        assertEquals("ru", s.language)
        assertEquals("standard", s.layout)
        // Idempotent: migrating the schema 2 result keeps all fields.
        val again = UiSettingsMigrator.migrate(
            mapOf("schema" to s.schema, "theme" to s.theme, "language" to s.language, "layout" to s.layout)
        )
        assertEquals(s, again)
    }

    @Test
    fun schema2ValidatesValuesAndRejectsUnknowns() {
        val s = UiSettingsMigrator.migrate(
            mapOf("schema" to 2, "theme" to 9, "language" to "de", "layout" to "wide")
        )
        assertEquals(2, s.schema)
        assertEquals(2, s.theme)
        assertEquals("system", s.language)
        assertEquals("standard", s.layout)
        val valid = UiSettingsMigrator.migrate(
            mapOf("schema" to 2, "theme" to 1, "language" to "en", "layout" to "diagnostics")
        )
        assertTrue(valid.language == "en" && valid.layout == "diagnostics" && valid.theme == 1)
        assertFalse(valid.language == "ru")
    }

    @Test
    fun duplexAllowlistKeepsUnverifiedWiredRouteClosed() {
        // No physical acoustic bench was executed for this build: even a wired
        // headset plus built-in mic must stay in single-direction mode.
        assertFalse(DuplexAllowlist.isAllowed(3, 1))
        val key = DuplexAllowlist.routeKey(3, 1)
        assertTrue(key.contains("rate=48000"))
        assertTrue(key.contains("method=1"))
        // Route eligibility remains false until a verified entry with the
        // current methodology version is added locally.
        assertTrue(DuplexAllowlist.verifiedRoutes.isEmpty())
    }
}
