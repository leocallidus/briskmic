package app.briskmic.android

import android.annotation.SuppressLint
import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONObject
import java.nio.ByteBuffer
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

object NativeBridge {
    init { System.loadLibrary("briskmic") }

    const val SNAPSHOT_SCHEMA = BRIDGE_SCHEMA
    const val START = 1
    const val STOP = 2
    const val DISCONNECT = 3
    const val GAIN = 4
    const val VOLUME = 5
    const val PROFILE = 6
    const val MODE = 7
    const val FORGET = 8
    const val REQUEST = 9
    const val FAULT = 10
    const val DIR_MIC = 1
    const val DIR_SPEAKERS = 2

    external fun snapshot(): String
    external fun setDataDir(path: String): String
    external fun setDeviceName(name: String)
    external fun connectTransport(kind: Int, address: String, bind: String, code: String): String
    external fun validateUsbEndpoint(remote: String, bind: String, snapshotJson: String): String
    external fun command(cmd: Int, value: Int = 0)
    external fun stopDirection(direction: Int)
    external fun stopAll()
    external fun routeChanged(generation: Long, eligible: Boolean, reason: Int)
    external fun startAuthorized(
        attempt: Long,
        session: Long,
        epoch: Long,
        mode: Int,
        purpose: Int,
    ): Int
    external fun resourceClosed(id: Long)
    external fun key(): ByteArray
    external fun restore(key: ByteArray)
    external fun gate(direction: Int): Long
    external fun pcm(direction: Int, stream: Long, buffer: ByteBuffer, bytes: Int, channels: Int): Int

    external fun profilesJson(): String
    external fun profileClearSelection(): String
    external fun profileCreateAdoptingTrust(alias: String, rolePc: Int): String
    external fun profileSelect(id: String): String
    external fun profileRename(id: String, alias: String, expectedRevision: Long): String
    external fun profileUpdateParams(
        id: String,
        expectedRevision: Long,
        gain: Int,
        volume: Int,
        preset: Int,
        transport: Int,
    ): String
    external fun profileReplaceTrust(id: String, expectedRevision: Long): String
    external fun profileRemove(id: String): String
    external fun restoreSelectedTrust(slot: String, container: ByteArray): Int
    external fun encodeSlotContainer(slot: String, version: Long, payload: ByteArray): ByteArray
    external fun validateLegacyTrust(bytes: ByteArray): Int
    external fun takeSlotCleanup(): String

    external fun historyPreview(existingId: String): String
    external fun historySave(sessionJson: String): String
    external fun historyList(transportCode: Int, directionCode: Int): String
    external fun historyLoad(id: String): String
    external fun historyDeleteOne(id: String): String
    external fun historyDeleteAll(): String
    external fun historyCompare(
        aJson: String,
        bJson: String,
        boundaryCode: Int,
        langCode: Int,
    ): String

    fun state() = State(JSONObject(snapshot()))
}

private val ACTIVE_PHASES = setOf("Waiting", "Preparing", "Live", "Testing", "Stopping")
private val ONLINE_PHASES = ACTIVE_PHASES + setOf("Ready", "Paused", "Muted", "Review")

data class DirectionInfo(
    val mode: Int,
    val direction: String,
    val phase: String,
    val purpose: Int,
    val stream: Long,
    val online: Boolean,
    val active: Boolean,
    val requested: Boolean,
    val outgoing: Boolean,
    val testRequested: Boolean,
    val noticeCode: String,
    val noticeArg: String,
    val delay: Float?,
    val average: Float?,
    val loss: Float?,
    val rtt: Float?,
    val jitter: Float,
    val fill: Int,
    val target: Int,
    val peak: Float,
    val peakL: Float,
    val peakR: Float,
    val clipping: Boolean,
    val warn: Boolean,
    val elapsed: Int,
    val testMs: Int,
    val underruns: Int,
    val overruns: Int,
    val expected: Int,
    val missing: Int,
    val summaryFinal: Boolean = false,
    val boundary: Int = 0,
    val hasSummary: Boolean = false,
) {
    val busy: Boolean get() = active || phase == "Review"
    fun toView() = DirectionView(
        mode = mode,
        online = online,
        active = active,
        busy = busy,
        phase = phase,
        requested = requested,
        outgoing = outgoing,
        testRequested = testRequested,
        purpose = purpose,
        stream = stream,
        noticeCode = noticeCode,
    )
}

private fun JSONObject.optFloatOrNull(name: String): Float? {
    if (!has(name) || isNull(name)) return null
    val d = optDouble(name, Double.NaN)
    return if (d.isFinite()) d.toFloat() else null
}

class State(val raw: JSONObject) {
    val schema: Int = raw.optInt("schema", 0)
    val schemaOk: Boolean get() = schema == NativeBridge.SNAPSHOT_SCHEMA

    private fun parseDirection(name: String, mode: Int): DirectionInfo {
        val o = raw.optJSONObject(name)
        val defaultDirection = if (mode == 1) "Mic" else "Speakers"
        val phase = o?.optString("phase", "Idle") ?: "Idle"
        val direction = o?.optString("direction", defaultDirection) ?: defaultDirection
        return DirectionInfo(
            mode = mode,
            direction = direction,
            phase = phase,
            purpose = o?.optInt("purpose", 1) ?: 1,
            stream = o?.optLong("stream", 0L) ?: 0L,
            online = ONLINE_PHASES.contains(phase),
            active = ACTIVE_PHASES.contains(phase),
            requested = o?.optBoolean("requested", false) ?: false,
            outgoing = o?.optBoolean("outgoing", false) ?: false,
            testRequested = o?.optBoolean("test_requested", false) ?: false,
            noticeCode = o?.optString("notice_code", "") ?: "",
            noticeArg = o?.optString("notice_arg", "") ?: "",
            delay = o?.optFloatOrNull("delay"),
            average = o?.optFloatOrNull("average"),
            loss = o?.optFloatOrNull("loss"),
            rtt = o?.optFloatOrNull("rtt"),
            jitter = o?.optDouble("jitter", 0.0)?.toFloat() ?: 0f,
            fill = o?.optInt("fill", 0) ?: 0,
            target = o?.optInt("target", 0) ?: 0,
            peak = o?.optDouble("peak", 0.0)?.toFloat() ?: 0f,
            peakL = o?.optDouble("peak_l", 0.0)?.toFloat() ?: 0f,
            peakR = o?.optDouble("peak_r", 0.0)?.toFloat() ?: 0f,
            clipping = o?.optBoolean("clipping", false) ?: false,
            warn = o?.optBoolean("warn", false) ?: false,
            elapsed = o?.optInt("elapsed", 0) ?: 0,
            testMs = o?.optInt("test_ms", 0) ?: 0,
            underruns = o?.optInt("underruns", 0) ?: 0,
            overruns = o?.optInt("overruns", 0) ?: 0,
            expected = o?.optInt("expected", 0) ?: 0,
            missing = o?.optInt("missing", 0) ?: 0,
            summaryFinal = o?.optBoolean("summary_final", false) ?: false,
            boundary = o?.optInt("boundary", 0) ?: 0,
            hasSummary = o?.has("summary") == true && !o.isNull("summary"),
        )
    }

    val micDirection: DirectionInfo = parseDirection("mic", NativeBridge.DIR_MIC)
    val speakersDirection: DirectionInfo = parseDirection("speakers", NativeBridge.DIR_SPEAKERS)

    val mic: Boolean = raw.optString("mode", "Mic") != "Speakers"
    val mode: Int = if (mic) NativeBridge.DIR_MIC else NativeBridge.DIR_SPEAKERS
    val phase: String = raw.optString("phase", "Idle")
    val trusted: Boolean = raw.optBoolean("trusted", false)
    val requested: Boolean = raw.optBoolean("requested", false)
    val test: Boolean = raw.optBoolean("test_requested", false)
    val transport: Int = parseTransport(raw.opt("transport"))
    val wifi: Boolean get() = transport == 2
    val stream: Long = raw.optLong("stream", 0L)
    val session: Long = raw.optLong("session", 0L)
    val consentEpoch: Long = raw.optLong("consent_epoch", 0L)
    val attemptGeneration: Long = raw.optLong("attempt_generation", 0L)
    val purpose: Int = if (test) (if (mic) 2 else 3) else 1
    val noticeCode: String = raw.optString("notice_code", "")
    val noticeArg: String = raw.optString("notice_arg", "")
    val info: String get() = noticeCode
    val active: Boolean = ACTIVE_PHASES.contains(phase)
    val offline: Boolean = phase == "Idle" || phase == "Failed"
    val online: Boolean = ACTIVE_PHASES.contains(phase) || ONLINE_PHASES.contains(phase)
    val settings: JSONObject = raw.optJSONObject("settings") ?: JSONObject()
    val level: Float = raw.optDouble("peak", 0.0).toFloat()
    val duplexCapable: Boolean = raw.optBoolean("duplex_capable", false)
    val duplexActive: Boolean = raw.optBoolean("duplex_active", false)
    val routeEligible: Boolean = raw.optBoolean("route_eligible", false)
    val routeGeneration: Long = raw.optLong("route_generation", 0L)
    val extension: Boolean = raw.optBoolean("extension", false)
    val summaries: Boolean = raw.optBoolean("summaries", false)
    val pendingAdd: Int = directionOf(raw.optString("pending_add", ""))
    val pendingIntent: Int = directionOf(raw.optString("pending_intent", ""))
    val generation: Long = raw.optLong("generation", 0L)
    val profileId: String = raw.optString("profile_id", "")
    val profileAlias: String = raw.optString("profile_alias", "")
    val profileRevision: Long = raw.optLong("profile_revision", 0L)
    val peerName: String = raw.optString("peer_name", "")
    val listenAddr: String = raw.optString("listen_addr", "")

    fun direction(dir: Int): DirectionInfo =
        if (dir == NativeBridge.DIR_MIC) micDirection else speakersDirection

    fun selectedDirection(): DirectionInfo = if (mic) micDirection else speakersDirection

    fun selectedValue(key: String): Float? {
        val d = selectedDirection()
        return when (key) {
            "delay" -> d.delay
            "average" -> d.average
            "loss" -> d.loss
            "rtt" -> d.rtt
            "jitter" -> d.jitter
            "peak" -> d.peak
            else -> raw.optFloatOrNull(key)
        }
    }

    fun value(key: String): Float? = selectedValue(key)

    fun directionValue(dir: Int, key: String): Float? {
        val d = direction(dir)
        return when (key) {
            "delay" -> d.delay
            "average" -> d.average
            "loss" -> d.loss
            "rtt" -> d.rtt
            "jitter" -> d.jitter
            "peak" -> d.peak
            else -> raw.optFloatOrNull(key)
        }
    }

    fun toView() = SessionView(
        online = online,
        trusted = trusted,
        session = session,
        consentEpoch = consentEpoch,
        mode = mode,
        purpose = purpose,
        active = active,
        requested = requested,
        phase = phase,
        generation = generation,
        mic = micDirection.toView(),
        speakers = speakersDirection.toView(),
        duplexCapable = duplexCapable,
        routeEligible = routeEligible,
        pendingIntent = pendingIntent,
        schema = schema,
        profileId = profileId,
        attemptGeneration = attemptGeneration,
        transport = transport,
    )

    companion object {
        private fun directionOf(s: String): Int = when (s) {
            "Mic" -> NativeBridge.DIR_MIC
            "Speakers" -> NativeBridge.DIR_SPEAKERS
            else -> 0
        }
    }
}

/**
 * Platform-encrypted profile vault. Each slot is AES-GCM encrypted by a
 * non-exportable Android Keystore key and bound to its slot name via AAD.
 * Revocation records pending deletions before touching a slot; legacy P1
 * single-slot storage is migrated once with a durable journal.
 */
@SuppressLint("UseKtx") // commit() results are checked for durable trust storage.
class PairVault(context: Context) {
    private val app = context.applicationContext
    private val legacyPrefs = app.getSharedPreferences("trust", Context.MODE_PRIVATE)
    private val vaultPrefs = app.getSharedPreferences("vault_v2", Context.MODE_PRIVATE)
    private val revPrefs = app.getSharedPreferences("revocations", Context.MODE_PRIVATE)
    private val migrationPrefs = app.getSharedPreferences("migration_v2", Context.MODE_PRIVATE)
    private val legacyAlias = "briskmic.pair.v1"
    private val vaultAlias = "briskmic.vault.v2"
    private val store by lazy { KeyStore.getInstance("AndroidKeyStore").apply { load(null) } }

    private fun wrappingKey(alias: String, create: Boolean): SecretKey? {
        val existing = try {
            store.getKey(alias, null) as? SecretKey
        } catch (_: Exception) {
            throw IllegalStateException("storage.unavailable")
        }
        if (existing != null) return existing
        if (!create) return null
        val gen = try {
            KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        } catch (_: Exception) {
            throw IllegalStateException("storage.unavailable")
        }
        try {
            gen.init(
                KeyGenParameterSpec.Builder(
                    alias,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .build()
            )
            return gen.generateKey()
        } catch (_: Exception) {
            throw IllegalStateException("storage.unavailable")
        }
    }

    private fun encrypt(alias: String, aad: ByteArray?, plain: ByteArray): String {
        val key = wrappingKey(alias, true) ?: throw IllegalStateException("storage.unavailable")
        val cipher = try {
            Cipher.getInstance("AES/GCM/NoPadding")
        } catch (_: Exception) {
            throw IllegalStateException("storage.unavailable")
        }
        try {
            cipher.init(Cipher.ENCRYPT_MODE, key)
            if (aad != null) cipher.updateAAD(aad)
            val body = cipher.doFinal(plain)
            return Base64.encodeToString(cipher.iv + body, Base64.NO_WRAP)
        } catch (_: Exception) {
            throw IllegalStateException("storage.unavailable")
        }
    }

    private fun decrypt(alias: String, aad: ByteArray?, blob: String): ByteArray {
        val bytes = try {
            Base64.decode(blob, Base64.NO_WRAP)
        } catch (_: Exception) {
            throw IllegalStateException("storage.corrupt")
        }
        if (bytes.size < 13) throw IllegalStateException("storage.corrupt")
        val key = wrappingKey(alias, false) ?: throw IllegalStateException("storage.unavailable")
        val cipher = try {
            Cipher.getInstance("AES/GCM/NoPadding")
        } catch (_: Exception) {
            throw IllegalStateException("storage.unavailable")
        }
        try {
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 0, 12))
            if (aad != null) cipher.updateAAD(aad)
            return cipher.doFinal(bytes, 12, bytes.size - 12)
        } catch (_: Exception) {
            throw IllegalStateException("storage.corrupt")
        }
    }

    fun loadLegacyRaw(): ByteArray? {
        val blob = legacyPrefs.getString("sealed", null) ?: return null
        return decrypt(legacyAlias, null, blob)
    }

    fun deleteLegacy() {
        check(legacyPrefs.edit().remove("sealed").commit()) { "storage.unavailable" }
        check(!legacyPrefs.contains("sealed")) { "storage.unavailable" }
        try { store.deleteEntry(legacyAlias) } catch (_: Exception) { /* unsealed copy is gone */ }
    }

    private fun slotKey(slot: String) = "slot:$slot"

    @Synchronized
    fun loadSlot(slot: String): ByteArray? {
        val blob = vaultPrefs.getString(slotKey(slot), null) ?: return null
        return decrypt(vaultAlias, slot.toByteArray(Charsets.UTF_8), blob)
    }

    @Synchronized
    fun saveSlot(slot: String, container: ByteArray) {
        require(slot.isNotEmpty() && slot.length <= 64) { "storage.invalid" }
        require(container.isNotEmpty() && container.size <= 8448) { "storage.invalid" }
        val blob = encrypt(vaultAlias, slot.toByteArray(Charsets.UTF_8), container)
        check(vaultPrefs.edit().putString(slotKey(slot), blob).commit()) { "storage.unavailable" }
        val back = loadSlot(slot) ?: throw IllegalStateException("storage.corrupt")
        check(back.contentEquals(container)) { "storage.corrupt" }
    }

    private fun slotStored(slot: String): Boolean = vaultPrefs.contains(slotKey(slot))

    private fun pendingSet(): MutableSet<String> =
        (revPrefs.getStringSet("pending", emptySet()) ?: emptySet()).toMutableSet()

    private fun savePending(set: Set<String>) {
        check(revPrefs.edit().putStringSet("pending", set).commit()) { "storage.unavailable" }
    }

    /** Durable forget: record intent first, delete, verify absence, clear mark. */
    @Synchronized
    fun deleteSlotDurable(slot: String): Boolean {
        val set = pendingSet()
        set.add(slot)
        savePending(set)
        val removed = runCatching {
            vaultPrefs.edit().remove(slotKey(slot)).commit()
        }.getOrDefault(false)
        val absent = !slotStored(slot)
        if (removed && absent) {
            val left = pendingSet()
            left.remove(slot)
            savePending(left)
            return true
        }
        return false
    }

    /** Finish pending revocations on startup. Returns (done, remaining). */
    @Synchronized
    fun completeRevocations(): Pair<Int, Int> {
        var done = 0
        val remaining = pendingSet().toMutableSet()
        for (slot in remaining.toList()) {
            val removed = runCatching { vaultPrefs.edit().remove(slotKey(slot)).commit() }.getOrDefault(false)
            val absent = !slotStored(slot)
            if (removed && absent) {
                remaining.remove(slot)
                done++
            }
        }
        savePending(remaining)
        return done to remaining.size
    }

    private fun soleSelectedProfile(catalog: JSONObject): Triple<String, String, Long>? {
        val profiles = catalog.optJSONArray("profiles") ?: return null
        if (profiles.length() != 1) return null
        val rec = profiles.optJSONObject(0) ?: return null
        val id = rec.optString("id", "")
        val selected = if (catalog.isNull("selected")) "" else catalog.optString("selected", "")
        if (id.isEmpty() || id != selected) return null
        val tr = rec.optJSONObject("trust_ref") ?: return null
        val slot = tr.optString("slot", "")
        val version = tr.optLong("version", 0L)
        if (slot.isEmpty() || version <= 0L) return null
        return Triple(id, slot, version)
    }

    private fun markProfileSole(stage: Int, sole: Triple<String, String, Long>): Boolean =
        migrationPrefs.edit()
            .putInt("stage", stage)
            .putString("id", sole.first)
            .putString("slot", sole.second)
            .putLong("version", sole.third)
            .commit()

    /**
     * Migrate the legacy P1 single sealed trust into one P2 profile using the
     * public JNI profile API. Returns null on success/no-op or an error code.
     *
     * Journal stages: 0 = untouched source, 1 = intent/creation in progress,
     * 2 = profile exists, new slot not yet written, 3 = new slot verified,
     * legacy cleanup pending. A crash at any point resumes with the same
     * profile ID or reconciles the sole selected profile without duplicating.
     */
    @Synchronized
    fun migrateLegacyIfNeeded(): String? {
        val catalogJson = NativeBridge.profilesJson()
        val catalog = runCatching { JSONObject(catalogJson) }.getOrNull() ?: return "storage_corrupt"
        if (catalog.has("error")) return catalog.optString("error", "storage_corrupt")
        val existingCount = catalog.optJSONArray("profiles")?.length() ?: 0
        var stage = migrationPrefs.getInt("stage", 0)
        val legacy = try {
            loadLegacyRaw()
        } catch (e: Exception) {
            return if (e.message == "storage.unavailable") "storage_unavailable" else "storage_corrupt"
        }
        if (legacy != null) {
            when (NativeBridge.validateLegacyTrust(legacy)) {
                0 -> {}
                1 -> return "pair_confirm_again"
                else -> return "storage_corrupt"
            }
        }
        if (stage == 0 && existingCount > 16) return "storage_corrupt"
        if (stage == 0 && existingCount > 0) {
            // Crash after profile creation but before stage 2 was committed.
            if (legacy == null) return null
            val sole = soleSelectedProfile(catalog) ?: return "pair_confirm_again"
            if (!markProfileSole(2, sole)) return "storage_unavailable"
            stage = 2
        }
        if (stage == 1) {
            if (existingCount > 0) {
                if (legacy == null) {
                    migrationPrefs.edit().clear().commit()
                    return null
                }
                val sole = soleSelectedProfile(catalog) ?: return "pair_confirm_again"
                if (!markProfileSole(2, sole)) return "storage_unavailable"
                stage = 2
            } else {
                if (!migrationPrefs.edit().putInt("stage", 0).commit()) return "storage_unavailable"
                stage = 0
            }
        }
        if (stage == 0) {
            if (existingCount > 0 || legacy == null) return null
            if (!migrationPrefs.edit().putInt("stage", 1).commit()) return "storage_unavailable"
            NativeBridge.restore(legacy)
            val created = runCatching {
                JSONObject(NativeBridge.profileCreateAdoptingTrust("", 1))
            }.getOrNull() ?: return "storage_unavailable"
            if (!created.optBoolean("ok", false)) {
                return created.optString("error", "storage_unavailable")
            }
            val rec = created.optJSONObject("record") ?: return "storage_corrupt"
            val tr = rec.optJSONObject("trust_ref") ?: return "storage_corrupt"
            val id = rec.optString("id", "")
            val slot = tr.optString("slot", "")
            val version = tr.optLong("version", 1L)
            if (id.isEmpty() || slot.isEmpty() || version <= 0L) return "storage_corrupt"
            if (!markProfileSole(2, Triple(id, slot, version))) return "storage_unavailable"
            stage = 2
        }
        if (stage == 2) {
            val slot = migrationPrefs.getString("slot", "").orEmpty()
            val version = migrationPrefs.getLong("version", 0L)
            if (slot.isEmpty() || version <= 0L) return "storage_corrupt"
            if (existingCount == 0) {
                // The profile was revoked/removed before migration completed:
                // never import the legacy secret again.
                if (runCatching { deleteSlotDurable(slot) }.getOrDefault(false)) {
                    return try {
                        deleteLegacy()
                        migrationPrefs.edit().clear().commit()
                        null
                    } catch (_: Exception) { "pair_cleanup_pending" }
                }
                if (!slotStored(slot)) {
                    return try {
                        deleteLegacy()
                        migrationPrefs.edit().clear().commit()
                        null
                    } catch (_: Exception) { "pair_cleanup_pending" }
                }
                return "pair_remove_pending"
            }
            if (legacy == null) {
                if (!slotStored(slot)) return "storage_corrupt"
                if (!migrationPrefs.edit().putInt("stage", 3).commit()) return "storage_unavailable"
                stage = 3
            } else {
                val container = NativeBridge.encodeSlotContainer(slot, version, legacy)
                if (container.isEmpty()) return "storage_corrupt"
                try {
                    saveSlot(slot, container)
                } catch (e: Exception) {
                    return if (e.message == "storage.corrupt") "storage_corrupt" else "storage_unavailable"
                }
                val stored = try {
                    loadSlot(slot)
                } catch (e: Exception) {
                    return if (e.message == "storage.corrupt") "storage_corrupt" else "storage_unavailable"
                } ?: return "storage_corrupt"
                if (!stored.contentEquals(container)) return "storage_corrupt"
                if (NativeBridge.restoreSelectedTrust(slot, stored) != 0) return "storage_corrupt"
                if (!migrationPrefs.edit().putInt("stage", 3).commit()) return "storage_unavailable"
                stage = 3
            }
        }
        if (stage == 3) {
            val slot = migrationPrefs.getString("slot", "").orEmpty()
            if (existingCount == 0 && slot.isNotEmpty()) {
                runCatching { deleteSlotDurable(slot) }
            }
            return try {
                deleteLegacy()
                if (!migrationPrefs.edit().clear().commit()) "storage_unavailable" else null
            } catch (_: Exception) {
                "pair_cleanup_pending"
            }
        }
        if (stage != 0) return "storage_corrupt"
        return null
    }
}
