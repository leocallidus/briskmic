package app.briskmic.android

import android.content.Context
import android.content.res.Configuration
import java.util.Locale

data class UiSettings(
    val schema: Int = 2,
    val theme: Int = 0,
    val language: String = "system",
    val layout: String = "standard",
)

/**
 * Pure migration from the P0 "ui" preferences (theme only, no schema, no
 * language/layout). Kept separate from PairVault so theme/history and trust
 * data migrate independently. Idempotent.
 */
object UiSettingsMigrator {
    const val SCHEMA = 2
    val LANGUAGES = setOf("system", "ru", "en")
    val LAYOUTS = setOf("standard", "compact", "diagnostics")

    fun migrate(raw: Map<String, Any?>): UiSettings {
        val schema = (raw["schema"] as? Number)?.toInt()
        val oldTheme = (raw["theme"] as? Number)?.toInt()?.coerceIn(0, 2)
        if (schema == SCHEMA) {
            val theme = (raw["theme"] as? Number)?.toInt()?.coerceIn(0, 2) ?: 0
            val language = (raw["language"] as? String)?.takeIf { it in LANGUAGES } ?: "system"
            val layout = (raw["layout"] as? String)?.takeIf { it in LAYOUTS } ?: "standard"
            return UiSettings(SCHEMA, theme, language, layout)
        }
        // P0 had only a theme history. If a theme was ever stored, preserve
        // Russian (the only P0 UI language); a fresh profile follows system.
        val migrated = oldTheme != null
        return UiSettings(
            schema = SCHEMA,
            theme = oldTheme ?: 0,
            language = if (migrated) "ru" else "system",
            layout = "standard",
        )
    }
}

object UiPrefs {
    private const val FILE = "ui"
    fun load(context: Context): UiSettings {
        val p = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
        val raw = mutableMapOf<String, Any?>()
        if (p.contains("schema")) raw["schema"] = p.getInt("schema", 0)
        if (p.contains("theme")) raw["theme"] = p.getInt("theme", 0)
        if (p.contains("language")) raw["language"] = p.getString("language", "system")
        if (p.contains("layout")) raw["layout"] = p.getString("layout", "standard")
        val migrated = UiSettingsMigrator.migrate(raw)
        if (!p.contains("schema") || p.getInt("schema", 0) != UiSettingsMigrator.SCHEMA) {
            p.edit()
                .putInt("schema", migrated.schema)
                .putInt("theme", migrated.theme)
                .putString("language", migrated.language)
                .putString("layout", migrated.layout)
                .apply()
        }
        return migrated
    }
    fun save(context: Context, settings: UiSettings) {
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit()
            .putInt("schema", UiSettingsMigrator.SCHEMA)
            .putInt("theme", settings.theme.coerceIn(0, 2))
            .putString("language", settings.language.takeIf { it in UiSettingsMigrator.LANGUAGES } ?: "system")
            .putString("layout", settings.layout.takeIf { it in UiSettingsMigrator.LAYOUTS } ?: "standard")
            .apply()
    }
}

/** One consistent language source for Activity, Compose, notifications and service. */
object L10n {
    fun locale(context: Context): Locale? {
        return when (UiPrefs.load(context).language) {
            "ru" -> Locale.forLanguageTag("ru")
            "en" -> Locale.forLanguageTag("en")
            else -> null
        }
    }
    fun wrap(context: Context): Context {
        val locale = locale(context) ?: return context
        val config = Configuration(context.resources.configuration)
        config.setLocale(locale)
        return context.createConfigurationContext(config)
    }
    fun str(context: Context, resId: Int): String = wrap(context).getString(resId)
    fun str(context: Context, resId: Int, vararg args: Any): String = wrap(context).getString(resId, *args)
}
