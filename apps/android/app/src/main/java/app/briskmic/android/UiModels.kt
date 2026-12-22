package app.briskmic.android

import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

data class ProfileRow(
    val id: String,
    val alias: String,
    val revision: Long,
    val gain: Int,
    val volume: Int,
    val preset: Int,
    val lastTransport: Int,
    val slot: String,
    val version: Long,
    val order: Long,
)

/**
 * Rust serializes TransportKind with serde rename_all=snake_case in snapshots
 * ({"transport":"usb_adb"}), while JNI calls and legacy fixtures use 1..3.
 * Accept both encodings so a string never silently falls back to Wi-Fi.
 */
internal fun parseTransport(value: Any?, default: Int = 2): Int {
    val code: Int? = when (value) {
        is Number -> value.toInt()
        is String -> when (value) {
            "usb_adb" -> 1
            "wifi_lan" -> 2
            "usb_network" -> 3
            else -> value.trim().toIntOrNull()
        }
        else -> null
    }
    return code?.takeIf { it in 1..3 } ?: default
}

private fun transportCode(name: String?): Int = parseTransport(name, 0)

fun parseProfiles(json: String): Pair<List<ProfileRow>, String?> {
    val root = runCatching { JSONObject(json) }.getOrNull() ?: return emptyList<ProfileRow>() to "pair_corrupt"
    if (root.has("error")) return emptyList<ProfileRow>() to root.optString("error")
    val arr = root.optJSONArray("profiles") ?: JSONArray()
    val out = mutableListOf<ProfileRow>()
    for (i in 0 until arr.length()) {
        val o = arr.optJSONObject(i) ?: continue
        val tr = o.optJSONObject("trust_ref") ?: continue
        out.add(
            ProfileRow(
                id = o.optString("id"),
                alias = o.optString("alias"),
                revision = o.optLong("record_revision", 1),
                gain = o.optInt("gain_db", 0),
                volume = o.optInt("volume_pct", 80),
                preset = o.optInt("buffer_preset", 1),
                lastTransport = transportCode(o.optString("last_transport", "")),
                slot = tr.optString("slot"),
                version = tr.optLong("version", 1),
                order = o.optLong("last_used_order", 1),
            )
        )
    }
    out.sortWith(compareByDescending<ProfileRow> { it.order }.thenBy { it.id })
    return out to null
}

fun selectedProfileId(json: String): String? {
    val root = runCatching { JSONObject(json) }.getOrNull() ?: return null
    return if (root.isNull("selected")) null else root.optString("selected", "").ifEmpty { null }
}

data class HistoryIndexItem(
    val id: String,
    val savedOrder: Long,
    val savedAtUtc: Long,
    val transport: Int,
    val directions: List<String>,
    val activeUs: Long,
    val complete: Boolean,
)

fun parseHistoryList(json: String): Pair<List<HistoryIndexItem>, Int> {
    val root = runCatching { JSONObject(json) }.getOrNull() ?: return emptyList<HistoryIndexItem>() to 0
    if (root.has("error")) return emptyList<HistoryIndexItem>() to 0
    val arr = root.optJSONArray("entries") ?: JSONArray()
    val out = mutableListOf<HistoryIndexItem>()
    for (i in 0 until arr.length()) {
        val o = arr.optJSONObject(i) ?: continue
        val dirs = mutableListOf<String>()
        o.optJSONArray("directions")?.let { a ->
            for (j in 0 until a.length()) dirs.add(a.optString(j))
        }
        out.add(
            HistoryIndexItem(
                id = o.optString("id"),
                savedOrder = o.optLong("saved_order", 0),
                savedAtUtc = o.optLong("saved_at_utc", 0),
                transport = transportCode(o.optString("transport", "")),
                directions = dirs,
                activeUs = o.optLong("active_us", 0),
                complete = o.optBoolean("complete", false),
            )
        )
    }
    return out to root.optInt("total", out.size)
}

fun formatLocalDateTime(utcSeconds: Long): String {
    val fmt = SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.getDefault())
    return fmt.format(Date(utcSeconds * 1000L))
}

fun parseSessionSummary(json: String): JSONObject? {
    val root = runCatching { JSONObject(json) }.getOrNull() ?: return null
    if (root.has("error")) return null
    return root.optJSONObject("session")
}

fun parseErrorCode(json: String): String? {
    val root = runCatching { JSONObject(json) }.getOrNull() ?: return "storage_unavailable"
    return if (root.has("error")) root.optString("error") else null
}

fun parseRecord(json: String): ProfileRow? {
    val root = runCatching { JSONObject(json) }.getOrNull() ?: return null
    if (root.has("error") || !root.optBoolean("ok", false)) return null
    val o = root.optJSONObject("record") ?: return null
    val tr = o.optJSONObject("trust_ref") ?: return null
    return ProfileRow(
        id = o.optString("id"),
        alias = o.optString("alias"),
        revision = o.optLong("record_revision", 1),
        gain = o.optInt("gain_db", 0),
        volume = o.optInt("volume_pct", 80),
        preset = o.optInt("buffer_preset", 1),
        lastTransport = transportCode(o.optString("last_transport", "")),
        slot = tr.optString("slot"),
        version = tr.optLong("version", 1),
        order = o.optLong("last_used_order", 1),
    )
}

fun responseError(json: String): String? = parseErrorCode(json)
