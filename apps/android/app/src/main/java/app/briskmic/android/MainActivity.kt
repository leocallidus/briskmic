package app.briskmic.android

import android.Manifest
import android.app.Activity
import android.app.LocaleManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.net.Uri
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Bundle
import android.os.LocaleList
import android.os.SystemClock
import android.provider.Settings
import org.json.JSONArray
import org.json.JSONObject
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.*
import java.net.Inet4Address
import java.util.Locale
import kotlin.math.*

class MainActivity : ComponentActivity() {
    var screenVisible by mutableStateOf(false)
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(L10n.wrap(newBase))
    }
    override fun onStart() {
        super.onStart()
        screenVisible = true
    }
    override fun onStop() {
        screenVisible = false
        super.onStop()
    }
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AudioLaunch.attach(applicationContext)
        runCatching {
            NativeBridge.setDeviceName(Build.MODEL.trim().ifEmpty { "Android" })
        }
        enableEdgeToEdge()
        setContent { BriskRoot(screenVisible) }
    }
}

private val Mint = Color(0xFF74E6C1)
private val Navy = Color(0xFF020526)
private val Night = darkColorScheme(
    primary = Mint, onPrimary = Navy, background = Color(0xFF171A1E),
    surface = Color(0xFF171A1E), onSurface = Color(0xFFF2F5F7),
    onSurfaceVariant = Color(0xFFACB9C4), surfaceContainer = Color(0xFF22262B),
    surfaceContainerHigh = Color(0xFF292F35), primaryContainer = Color(0xFF1E3A33),
    onPrimaryContainer = Mint, error = Color(0xFFFF868D), onError = Color(0xFF3B0008),
)
private val Day = lightColorScheme(
    primary = Color(0xFF006B56), onPrimary = Color.White, background = Color(0xFFF3F5F7),
    surface = Color(0xFFF3F5F7), onSurface = Color(0xFF15202A),
    onSurfaceVariant = Color(0xFF4E5E70), surfaceContainer = Color(0xFFFFFFFF),
    surfaceContainerHigh = Color(0xFFE8EDEE), primaryContainer = Color(0xFFD5F2E6),
    onPrimaryContainer = Color(0xFF00382B), error = Color(0xFFAD2336), onError = Color.White,
)
private val colors @Composable get() = MaterialTheme.colorScheme

private const val TR_WIFI = 2
private const val TR_ADB = 1
private const val TR_USB_NET = 3

@Stable
private class HistoryUiState {
    var open by mutableStateOf(false)
    var previewOpen by mutableStateOf(false)
    var compareOpen by mutableStateOf(false)
    var entries by mutableStateOf<List<HistoryIndexItem>>(emptyList())
    var total by mutableStateOf(0)
    var filterT by mutableStateOf(0)
    var filterD by mutableStateOf(0)
    var selected by mutableStateOf<List<String>>(emptyList())
    var replacePrompt by mutableStateOf<String?>(null)
    var detailId by mutableStateOf<String?>(null)
    var detailJson by mutableStateOf<String?>(null)
    var compareA by mutableStateOf<String?>(null)
    var compareB by mutableStateOf<String?>(null)
    var compareJson by mutableStateOf<String?>(null)
    var compareDir by mutableStateOf("")
    var compareBoundary by mutableStateOf(0)
    var error by mutableStateOf("")
    var notice by mutableStateOf("")
    var previewSessionJson by mutableStateOf<String?>(null)
    var previewExistingId by mutableStateOf("")
    var previewUpdate by mutableStateOf(false)
    var previewKey by mutableStateOf("")
    var deleteOne by mutableStateOf<HistoryIndexItem?>(null)
    var deleteAll by mutableStateOf<Int?>(null)
}

/** Process-wide per-direction ring history preserved across rotation and recreation. */
object AudioHistory {
    private class Series {
        var stream: Long = 0L
        var lastSample: Long = 0L
        val points = ArrayDeque<Pair<Float?, Float?>>()
    }
    private val mic = Series()
    private val speakers = Series()
    private fun series(dir: Int) = if (dir == 1) mic else speakers

    @Synchronized
    fun add(state: State, nowMs: Long) {
        for (dir in 1..2) {
            val d = state.direction(dir)
            val s = series(dir)
            if (d.stream != s.stream) {
                s.stream = d.stream
                s.points.clear()
                s.lastSample = 0L
            }
            if (d.stream != 0L && nowMs - s.lastSample >= 250) {
                s.lastSample = nowMs
                s.points.addLast(d.delay to d.average)
                while (s.points.size > 240) s.points.removeFirst()
            }
        }
    }

    @Synchronized
    fun points(dir: Int): List<Pair<Float?, Float?>> = series(dir).points.toList()
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun BriskRoot(screenVisible: Boolean) {
    val context = LocalContext.current
    LocalConfiguration.current
    var ui by remember { mutableStateOf(UiPrefs.load(context)) }
    val dark = ui.theme == 2 || ui.theme == 0 && isSystemInDarkTheme()
    MaterialExpressiveTheme(colorScheme = if (dark) Night else Day) {
        Surface(Modifier.fillMaxSize(), color = colors.background) {
            Dashboard(screenVisible, ui) { next ->
                val langChanged = next.language != ui.language
                ui = next
                UiPrefs.save(context, next)
                if (langChanged) {
                    if (Build.VERSION.SDK_INT >= 33) {
                        val lm = context.getSystemService(LocaleManager::class.java)
                        lm.applicationLocales = if (next.language == "system") {
                            LocaleList.getEmptyLocaleList()
                        } else {
                            LocaleList.forLanguageTags(next.language)
                        }
                    } else {
                        (context as? Activity)?.recreate()
                    }
                    AudioSessionService.refresh(context)
                }
            }
        }
    }
}

@Composable
private fun noticeString(code: String): String {
    if (code.isBlank()) return ""
    val context = LocalContext.current
    val resName = "notice_" + code.lowercase().replace('.', '_').replace('-', '_')
    val id = remember(code, context) {
        context.resources.getIdentifier(resName, "string", context.packageName)
    }
    return if (id != 0) stringResource(id) else stringResource(R.string.notice_unknown)
}

private fun phaseTitleRes(dir: Int, phase: String): Int {
    val mic = dir == NativeBridge.DIR_MIC
    return when (phase) {
        "Listening", "Connecting" -> R.string.st_listening
        "Pairing", "Confirm" -> R.string.st_pairing
        "Ready" -> R.string.st_ready
        "Preparing" -> R.string.st_preparing
        "Waiting" -> if (mic) R.string.st_waiting_mic else R.string.st_waiting_spk
        "Live" -> if (mic) R.string.st_live_mic else R.string.st_live_spk
        "Testing" -> if (mic) R.string.st_testing else R.string.st_testing_spk
        "Muted" -> R.string.st_muted
        "Paused" -> R.string.st_paused
        "Recovering" -> R.string.st_recovering
        "Stopping" -> R.string.st_stopping
        "Failed" -> R.string.st_failed
        "Review" -> R.string.st_testing
        else -> R.string.st_offline
    }
}

private fun fmtNumber(locale: Locale, v: Float, decimals: Int): String =
    String.format(locale, "%.${decimals}f", v)

@Composable
private fun msText(v: Float?, locale: Locale): String =
    if (v == null || !v.isFinite()) "—"
    else stringResource(R.string.unit_ms, fmtNumber(locale, v, 1))

@Composable
private fun pctText(v: Float?, locale: Locale): String =
    if (v == null || !v.isFinite()) "—"
    else stringResource(R.string.unit_pct, fmtNumber(locale, v, 2))

@Composable
private fun bufferText(fill: Int, target: Int): String =
    if (target <= 0) "—" else stringResource(R.string.unit_ms_buf, fill, target)

@Composable
private fun dbText(peak: Float, locale: Locale): String {
    val db = if (peak > 0f) 20f * log10(peak) else -120f
    val text = if (peak <= 0f) "−∞" else fmtNumber(locale, db, 1).replace('-', '−')
    return "$text dBFS"
}

@Composable
private fun actualDeviceName(dir: Int, generationKey: Long): String {
    val context = LocalContext.current
    val manager = remember(context) { context.getSystemService(AudioManager::class.java) }
    return remember(dir, generationKey, context) {
        runCatching {
            if (dir == NativeBridge.DIR_MIC) {
                val inputs = manager.getDevices(AudioManager.GET_DEVICES_INPUTS)
                inputs.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }?.productName?.toString() ?: ""
            } else {
                val outputs = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
                val wired = outputs.firstOrNull {
                    it.type == AudioDeviceInfo.TYPE_WIRED_HEADSET ||
                        it.type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES ||
                        it.type == AudioDeviceInfo.TYPE_USB_HEADSET
                }
                (wired ?: outputs.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER })?.productName?.toString() ?: ""
            }
        }.getOrDefault("")
    }
}

@Composable
private fun Dashboard(
    screenVisible: Boolean,
    ui: UiSettings,
    onUiChange: (UiSettings) -> Unit,
) {
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    val locale = remember(configuration) {
        configuration.locales.takeIf { it.size() > 0 }?.get(0) ?: Locale.getDefault()
    }
    val langCode = if (locale.language == "en") 1 else 0
    val scope = rememberCoroutineScope()
    val vault = remember { PairVault(context) }
    var state by remember { mutableStateOf(NativeBridge.state()) }
    var transport by rememberSaveable { mutableStateOf(TR_WIFI) }
    var address by rememberSaveable { mutableStateOf("") }
    var code by remember { mutableStateOf("") }
    var errorCode by remember { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    var showSettings by rememberSaveable { mutableStateOf(false) }
    var showProfilesDialog by remember { mutableStateOf(false) }
    var grantInFlight by rememberSaveable { mutableStateOf(false) }
    var ready by remember { mutableStateOf(false) }
    var metricsDir by rememberSaveable { mutableStateOf(state.mode) }
    var detailsOpen by rememberSaveable { mutableStateOf(false) }
    var profiles by remember { mutableStateOf<List<ProfileRow>>(emptyList()) }
    var profileError by remember { mutableStateOf("") }
    var profileMissing by remember { mutableStateOf(false) }
    var reconfirming by remember { mutableStateOf(false) }
    var rememberPair by rememberSaveable { mutableStateOf(true) }
    var profileSaving by remember { mutableStateOf(false) }
    var saveNotice by remember { mutableStateOf("") }
    var pendingSwitch by remember { mutableStateOf<String?>(null) }
    var switchTarget by remember { mutableStateOf<ProfileRow?>(null) }
    var renameTarget by remember { mutableStateOf<ProfileRow?>(null) }
    var renameText by remember { mutableStateOf("") }
    var renameError by remember { mutableStateOf("") }
    var forgetTarget by remember { mutableStateOf<ProfileRow?>(null) }
    var forgetError by remember { mutableStateOf("") }
    var replaceTarget by remember { mutableStateOf<ProfileRow?>(null) }
    var replaceError by remember { mutableStateOf("") }
    var lastAudio by remember { mutableStateOf<Triple<Int, Int, Int>?>(null) }
    var profileDirtyAt by remember { mutableStateOf(0L) }
    var usbSnapshot by remember { mutableStateOf<UsbSnapshotResult?>(null) }
    var usbRefresh by remember { mutableIntStateOf(0) }
    var tetherWarn by remember { mutableStateOf(false) }
    var localNetDenied by remember { mutableStateOf(false) }
    var lanGranted by remember {
        mutableStateOf(
            Build.VERSION.SDK_INT < 37 ||
                context.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED
        )
    }
    var pendingLanAction by rememberSaveable { mutableIntStateOf(0) }
    var discoveredPcs by remember { mutableStateOf<List<DiscoveredPc>>(emptyList()) }
    var autoFilledAddress by rememberSaveable { mutableStateOf("") }
    fun hasLanPermission(): Boolean = Build.VERSION.SDK_INT < 37 ||
        context.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED
    var lastSessionKey by remember { mutableStateOf("") }
    var lastAttempt by remember { mutableStateOf(0L) }
    var lastSavedKey by remember { mutableStateOf("") }
    var lastSavedId by remember { mutableStateOf("") }
    val hist = remember { HistoryUiState() }
    val graph = remember(metricsDir) { mutableStateListOf<Pair<Float?, Float?>>() }

    fun refreshProfiles() {
        val (list, err) = parseProfiles(NativeBridge.profilesJson())
        profiles = list
        profileError = err ?: ""
    }

    fun processSlotCleanup() {
        scope.launch {
            val raw = withContext(Dispatchers.IO) { NativeBridge.takeSlotCleanup() }
            val arr = runCatching { JSONArray(raw) }.getOrNull() ?: return@launch
            if (arr.length() == 0) return@launch
            val failed = withContext(Dispatchers.IO) {
                var f = 0
                for (i in 0 until arr.length()) {
                    val slot = arr.optString(i)
                    if (slot.isNotEmpty() && !runCatching { vault.deleteSlotDurable(slot) }.getOrDefault(false)) {
                        f++
                    }
                }
                f
            }
            if (failed > 0) errorCode = "pair_remove_pending"
        }
    }

    fun loadSelectedTrust(rec: ProfileRow) {
        scope.launch {
            val err = withContext(Dispatchers.IO) {
                try {
                    val bytes = vault.loadSlot(rec.slot)
                    if (bytes == null) "pair.secret_missing"
                    else if (NativeBridge.restoreSelectedTrust(rec.slot, bytes) != 0) "storage_corrupt"
                    else ""
                } catch (e: Exception) {
                    if (e.message == "storage.corrupt") "storage_corrupt" else "storage_unavailable"
                }
            }
            if (err.isEmpty()) {
                profileMissing = false
                errorCode = ""
                state = NativeBridge.state()
            } else {
                profileMissing = err == "pair.secret_missing" || err == "storage_corrupt"
                errorCode = err
            }
        }
    }

    fun persistSlot(rec: ProfileRow) {
        profileSaving = true
        scope.launch {
            val err = withContext(Dispatchers.IO) {
                try {
                    val key = NativeBridge.key()
                    if (key.isEmpty()) return@withContext "storage_unavailable"
                    val enc = try {
                        NativeBridge.encodeSlotContainer(rec.slot, rec.version, key)
                    } finally {
                        key.fill(0)
                    }
                    if (enc.isEmpty()) "storage_invalid" else {
                        vault.saveSlot(rec.slot, enc)
                        ""
                    }
                } catch (e: Exception) {
                    if (e.message == "storage.corrupt") "storage_corrupt" else "storage_unavailable"
                }
            }
            profileSaving = false
            if (err.isEmpty()) {
                saveNotice = "pair_saved"
                errorCode = ""
            } else {
                saveNotice = ""
                errorCode = err
            }
        }
    }

    fun saveSlotForProfile(id: String) {
        scope.launch {
            val raw = withContext(Dispatchers.IO) { NativeBridge.profilesJson() }
            val (list, _) = parseProfiles(raw)
            val rec = list.find { it.id == id }
            if (rec != null) {
                profiles = list
                persistSlot(rec)
            } else {
                errorCode = "storage_unavailable"
            }
        }
    }

    fun selectProfileNow(id: String) {
        val raw = NativeBridge.profileSelect(id)
        val err = parseErrorCode(raw)
        if (err != null) {
            if (err == "link.busy") {
                pendingSwitch = id
            } else {
                errorCode = err
                pendingSwitch = null
            }
            return
        }
        val rec = parseRecord(raw)
        refreshProfiles()
        profileMissing = false
        reconfirming = false
        saveNotice = ""
        lastAudio = rec?.let { Triple(it.gain, it.volume, it.preset) }
        if (rec != null) loadSelectedTrust(rec) else errorCode = "pair_unknown"
        state = NativeBridge.state()
    }

    fun newPair() {
        val err = NativeBridge.profileClearSelection()
        if (err.isNotEmpty()) {
            errorCode = err
            return
        }
        state = NativeBridge.state()
        refreshProfiles()
        profileMissing = false
        reconfirming = false
        saveNotice = ""
        errorCode = ""
        pendingSwitch = null
        lastAudio = Triple(0, 80, 1)
    }

    fun updateProfileParams() {
        val s = state
        if (s.profileId.isEmpty()) return
        val rec = profiles.find { it.id == s.profileId } ?: return
        val raw = NativeBridge.profileUpdateParams(
            rec.id,
            rec.revision,
            s.settings.optInt("gain", 0),
            s.settings.optInt("volume", 80),
            s.settings.optInt("profile", 1),
            s.transport,
        )
        val updated = parseRecord(raw)
        if (updated != null) {
            refreshProfiles()
            lastAudio = Triple(updated.gain, updated.volume, updated.preset)
        } else {
            refreshProfiles()
        }
    }

    fun refreshHistory() {
        val tCode = when (hist.filterT) {
            1 -> 2
            2 -> 3
            3 -> 1
            else -> 0
        }
        val dCode = when (hist.filterD) {
            1 -> 1
            2 -> 2
            else -> 0
        }
        scope.launch {
            val raw = withContext(Dispatchers.IO) { NativeBridge.historyList(tCode, dCode) }
            val err = parseErrorCode(raw)
            if (err != null) {
                hist.error = err
                hist.entries = emptyList()
                hist.total = 0
            } else {
                val (list, total) = parseHistoryList(raw)
                hist.entries = list
                hist.total = total
                hist.error = ""
            }
        }
    }

    fun openHistory() {
        hist.error = ""
        hist.notice = ""
        hist.previewOpen = false
        hist.compareOpen = false
        hist.replacePrompt = null
        hist.deleteOne = null
        hist.deleteAll = null
        hist.open = true
        refreshHistory()
    }

    fun openSavePreview() {
        hist.error = ""
        hist.notice = ""
        val online = !state.offline
        val baseKey = if (lastSessionKey.isNotEmpty() && lastAttempt == state.attemptGeneration) {
            "$lastSessionKey-${if (online) "slice" else "final"}"
        } else {
            "${state.attemptGeneration}-${state.session}-${if (online) "slice" else "final"}"
        }
        val existing = if (lastSavedKey == baseKey) lastSavedId else ""
        scope.launch {
            val raw = withContext(Dispatchers.IO) { NativeBridge.historyPreview(existing) }
            val root = runCatching { JSONObject(raw) }.getOrNull()
            if (root == null || root.has("error")) {
                val code = root?.optString("error") ?: "history_corrupt"
                hist.error = code
                errorCode = code
                hist.open = true
                refreshHistory()
                return@launch
            }
            val session = root.optJSONObject("session")?.toString()
            if (session == null) {
                errorCode = "history_corrupt"
                return@launch
            }
            hist.previewSessionJson = session
            hist.previewExistingId = existing
            hist.previewUpdate = root.optBoolean("updated", false)
            hist.previewKey = baseKey
            hist.previewOpen = true
            hist.compareOpen = false
            hist.open = true
        }
    }

    fun confirmPreviewSave() {
        val session = hist.previewSessionJson ?: return
        scope.launch {
            val raw = withContext(Dispatchers.IO) { NativeBridge.historySave(session) }
            val root = runCatching { JSONObject(raw) }.getOrNull()
            if (root == null || root.has("error") || !root.optBoolean("ok", false)) {
                hist.error = root?.optString("error") ?: "history_save_failed"
                return@launch
            }
            val id = root.optString("id")
            if (id.isNotEmpty()) {
                lastSavedKey = hist.previewKey
                lastSavedId = id
            }
            hist.previewOpen = false
            hist.previewSessionJson = null
            hist.error = ""
            hist.notice = "history_saved"
            refreshHistory()
        }
    }

    fun loadDetail(id: String) {
        if (hist.detailId == id) {
            hist.detailId = null
            hist.detailJson = null
            return
        }
        hist.detailId = id
        hist.detailJson = null
        scope.launch {
            val raw = withContext(Dispatchers.IO) { NativeBridge.historyLoad(id) }
            if (hist.detailId == id) hist.detailJson = raw
        }
    }

    fun recomputeCompare(boundaryCode: Int) {
        val a = hist.compareA ?: return
        val b = hist.compareB ?: return
        scope.launch {
            val raw = withContext(Dispatchers.IO) {
                NativeBridge.historyCompare(a, b, boundaryCode, langCode)
            }
            if (hist.compareA != a || hist.compareB != b) return@launch
            val root = runCatching { JSONObject(raw) }.getOrNull()
            if (root == null || root.has("error")) {
                hist.error = root?.optString("error") ?: "history_corrupt"
                hist.compareJson = null
            } else {
                hist.error = ""
                hist.compareJson = raw
            }
        }
    }

    fun openCompare() {
        if (hist.selected.size != 2) {
            hist.error = "history_select_two"
            return
        }
        val first = hist.selected[0]
        val second = hist.selected[1]
        scope.launch {
            val pair = withContext(Dispatchers.IO) {
                val aRaw = NativeBridge.historyLoad(first)
                val bRaw = NativeBridge.historyLoad(second)
                parseSessionSummary(aRaw)?.toString() to parseSessionSummary(bRaw)?.toString()
            }
            val a = pair.first
            val b = pair.second
            if (a == null || b == null) {
                hist.error = "history_unavailable"
                hist.selected = emptyList()
                hist.compareOpen = false
                return@launch
            }
            hist.compareA = a
            hist.compareB = b
            hist.compareDir = ""
            hist.compareBoundary = 0
            hist.compareOpen = true
            hist.detailId = null
            hist.detailJson = null
            hist.notice = ""
            recomputeCompare(0)
        }
    }

    fun swapCompare() {
        if (hist.compareOpen) {
            val oldA = hist.compareA
            hist.compareA = hist.compareB
            hist.compareB = oldA
            hist.selected = hist.selected.reversed()
            recomputeCompare(hist.compareBoundary)
        } else {
            hist.selected = hist.selected.reversed()
        }
    }

    fun confirmDelete() {
        val one = hist.deleteOne
        val all = hist.deleteAll
        if (one == null && all == null) return
        scope.launch {
            val raw = withContext(Dispatchers.IO) {
                when {
                    one != null -> NativeBridge.historyDeleteOne(one.id)
                    all != null -> NativeBridge.historyDeleteAll()
                    else -> ""
                }
            }
            val root = runCatching { JSONObject(raw) }.getOrNull()
            if (root == null || root.has("error")) {
                hist.error = root?.optString("error") ?: "storage_unavailable"
                return@launch
            }
            val failed = root.optInt("failed", 0)
            if (one != null) {
                hist.selected = hist.selected.filter { it != one.id }
                if (hist.detailId == one.id) {
                    hist.detailId = null
                    hist.detailJson = null
                }
                if (hist.selected.size != 2) {
                    hist.compareOpen = false
                    hist.compareJson = null
                }
                if (lastSavedId == one.id) {
                    lastSavedId = ""
                    lastSavedKey = ""
                }
                hist.deleteOne = null
            } else {
                hist.selected = emptyList()
                hist.detailId = null
                hist.detailJson = null
                hist.compareOpen = false
                hist.compareJson = null
                hist.deleteAll = null
                lastSavedId = ""
                lastSavedKey = ""
            }
            refreshHistory()
            hist.error = if (failed > 0) "history_delete_partial" else ""
            hist.notice = if (failed > 0) "" else "history_deleted"
        }
    }

    // Startup: open catalog, finish revocations, migrate legacy P1 slot, then
    // restore only the selected profile's secure slot.
    LaunchedEffect(Unit) {
        val initErr = withContext(Dispatchers.IO) {
            val dirErr = NativeBridge.setDataDir(context.filesDir.absolutePath)
            if (dirErr.isNotEmpty()) return@withContext dirErr
            val revoked = runCatching { vault.completeRevocations() }.getOrNull()
                ?: return@withContext "storage_unavailable"
            if (revoked.second > 0) return@withContext "pair_remove_pending"
            val migErr = runCatching { vault.migrateLegacyIfNeeded() }.getOrElse { "storage_unavailable" }
            if (!migErr.isNullOrBlank()) return@withContext migErr
            val cleanup = runCatching { JSONArray(NativeBridge.takeSlotCleanup()) }.getOrNull()
            if (cleanup != null) {
                for (i in 0 until cleanup.length()) {
                    val slot = cleanup.optString(i)
                    if (slot.isNotEmpty() &&
                        !runCatching { vault.deleteSlotDurable(slot) }.getOrDefault(false)
                    ) {
                        return@withContext "pair_remove_pending"
                    }
                }
            }
            ""
        }
        if (initErr.isNotEmpty()) errorCode = initErr
        refreshProfiles()
        state = NativeBridge.state()
        val catRaw = NativeBridge.profilesJson()
        val selId = selectedProfileId(catRaw)
        val rec = parseProfiles(catRaw).first.find { it.id == selId }
        if (rec != null && !state.trusted) {
            loadSelectedTrust(rec)
        } else if (rec != null) {
            lastAudio = Triple(rec.gain, rec.volume, rec.preset)
            profileMissing = false
        } else if (selId != null) {
            profileMissing = true
            if (errorCode.isEmpty()) errorCode = "pair_secret_missing"
        }
        ready = true
    }

    DisposableEffect(transport, screenVisible) {
        if (transport == TR_USB_NET && screenVisible) UsbNetPath.startWatch(context)
        onDispose {
            if (transport == TR_USB_NET) UsbNetPath.stopWatch()
        }
    }
    LaunchedEffect(transport, screenVisible, ready, usbRefresh) {
        if (transport != TR_USB_NET || !screenVisible || !ready) return@LaunchedEffect
        while (isActive) {
            usbSnapshot = withContext(Dispatchers.IO) { UsbNetPath.snapshot(context) }
            delay(800L)
        }
    }
    LaunchedEffect(screenVisible) {
        if (screenVisible) usbRefresh++
    }
    val usbCandidates = usbSnapshot?.candidates ?: emptyList()
    val usbCandidatesKey = usbCandidates.joinToString("|") { "${it.name}:${it.ipv4}/${it.prefix}" }
    val usbDiscoveryActive = transport == TR_USB_NET && screenVisible && ready &&
        state.offline && lanGranted && usbCandidates.isNotEmpty()
    LaunchedEffect(usbDiscoveryActive, usbCandidatesKey) {
        if (!usbDiscoveryActive) {
            discoveredPcs = emptyList()
            return@LaunchedEffect
        }
        val candidates = usbSnapshot?.candidates ?: emptyList()
        val socket = withContext(Dispatchers.IO) { UsbPcDiscovery.openSocket() }
        if (socket == null) {
            discoveredPcs = emptyList()
            return@LaunchedEffect
        }
        // Key -> (PC hostname, last seen monotonic ms). V1 packets keep the
        // previous hostname; V2 packets fill it in.
        val seen = mutableMapOf<String, Pair<String, Long>>()
        try {
            while (isActive) {
                val got = withContext(Dispatchers.IO) { UsbPcDiscovery.receive(socket) }
                val now = SystemClock.elapsedRealtime()
                if (got != null) {
                    if (isUsablePcAddress(got.ipv4) &&
                        candidates.any { sameUsbSubnet(got.ipv4, it.ipv4, it.prefix) }
                    ) {
                        val key = "${got.ipv4}:${got.port}"
                        val host = got.hostname.ifBlank { seen[key]?.first.orEmpty() }
                        seen[key] = host to now
                    }
                }
                seen.entries.removeAll { now - it.value.second > 3500L }
                val list = seen.keys.sorted().mapNotNull { key ->
                    val idx = key.lastIndexOf(':')
                    val ip = key.substring(0, idx)
                    val port = key.substring(idx + 1).toIntOrNull() ?: return@mapNotNull null
                    DiscoveredPc(ip, port, seen[key]?.first.orEmpty())
                }
                if (list != discoveredPcs) discoveredPcs = list
            }
        } finally {
            withContext(NonCancellable + Dispatchers.IO) { runCatching { socket.close() } }
        }
    }
    LaunchedEffect(discoveredPcs, transport, state.offline) {
        if (transport != TR_USB_NET || !state.offline) return@LaunchedEffect
        val single = discoveredPcs.singleOrNull()
        if (single != null) {
            if (address.isBlank() || address == autoFilledAddress) {
                address = single.endpoint
                autoFilledAddress = single.endpoint
                if (errorCode == "error_pc_not_found") errorCode = ""
            }
        } else {
            if (autoFilledAddress.isNotEmpty() && address == autoFilledAddress) address = ""
            autoFilledAddress = ""
        }
    }

    LaunchedEffect(screenVisible, ready) {
        if (!screenVisible || !ready) return@LaunchedEffect
        var prev = -1L
        var lastHist = 0L
        while (isActive) {
            val next = NativeBridge.state()
            AudioLaunch.controller.onSnapshot(next.toView())
            val lanOkNow = hasLanPermission()
            if (lanGranted != lanOkNow) lanGranted = lanOkNow
            if (localNetDenied && lanOkNow) {
                localNetDenied = false
                if (errorCode == "error.lan_denied" || errorCode == "usb_net.permission") errorCode = ""
            }
            if (!next.offline && next.transport != TR_ADB && !lanOkNow) {
                if (!localNetDenied) {
                    localNetDenied = true
                    errorCode = "usb_net.permission"
                    AudioLaunch.controller.cancel()
                    NativeBridge.stopAll()
                    NativeBridge.command(NativeBridge.DISCONNECT)
                }
            }
            val prevTrusted = state.trusted
            val prevProfile = state.profileId
            if (next.generation != prev || prev == -1L) {
                if (next.attemptGeneration != lastAttempt || lastAttempt == 0L) {
                    lastAttempt = next.attemptGeneration
                    lastSessionKey = ""
                }
                if (next.session != 0L && lastSessionKey.isEmpty()) {
                    lastSessionKey = "${next.attemptGeneration}-${next.session}"
                }
                if (next.trusted && !prevTrusted) {
                    if (next.profileId.isEmpty()) {
                        if (rememberPair) {
                            scope.launch {
                                val raw = withContext(Dispatchers.IO) {
                                    NativeBridge.profileCreateAdoptingTrust("", 1)
                                }
                                val rec = parseRecord(raw)
                                if (rec != null) {
                                    refreshProfiles()
                                    persistSlot(rec)
                                } else {
                                    errorCode = parseErrorCode(raw) ?: "storage_unavailable"
                                }
                            }
                        } else {
                            saveNotice = "pair_temporary"
                        }
                    } else {
                        reconfirming = false
                        saveSlotForProfile(next.profileId)
                    }
                }
                if (next.profileId != prevProfile) {
                    if (next.profileId.isEmpty()) {
                        profileMissing = false
                        reconfirming = false
                    }
                    refreshProfiles()
                }
                if (next.profileId != prevProfile ||
                    next.trusted != prevTrusted ||
                    next.profileRevision != state.profileRevision
                ) {
                    processSlotCleanup()
                }
                if (next.offline) {
                    searching = false
                }
                state = next
                prev = next.generation
                if (next.profileId.isNotEmpty() && next.trusted) {
                    val cur = Triple(
                        next.settings.optInt("gain", 0),
                        next.settings.optInt("volume", 80),
                        next.settings.optInt("profile", 1),
                    )
                    if (lastAudio != null && cur != lastAudio) {
                        lastAudio = cur
                        profileDirtyAt = SystemClock.elapsedRealtime()
                    }
                }
            }
            if (pendingSwitch != null && next.offline) {
                val target = pendingSwitch!!
                val raw = NativeBridge.profileSelect(target)
                val err = parseErrorCode(raw)
                if (err == null) {
                    pendingSwitch = null
                    val rec = parseRecord(raw)
                    refreshProfiles()
                    profileMissing = false
                    reconfirming = false
                    saveNotice = ""
                    lastAudio = rec?.let { Triple(it.gain, it.volume, it.preset) }
                    if (rec != null) loadSelectedTrust(rec) else errorCode = "pair_unknown"
                    state = NativeBridge.state()
                } else if (err != "link.busy") {
                    pendingSwitch = null
                    errorCode = err
                }
            }
            val nowMs = SystemClock.elapsedRealtime()
            if (profileDirtyAt > 0 && nowMs - profileDirtyAt > 600) {
                profileDirtyAt = 0L
                updateProfileParams()
            }
            val now = SystemClock.elapsedRealtime()
            if (now - lastHist >= 250) {
                AudioHistory.add(next, now)
                lastHist = now
                val fresh = AudioHistory.points(metricsDir)
                graph.clear()
                graph.addAll(fresh)
            }
            delay(if (next.micDirection.active || next.speakersDirection.active) 50L else 200L)
        }
    }

    val consent = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        grantInFlight = false
        when (val result = AudioLaunch.controller.onPermissionResult(screenVisible)) {
            is LaunchResult.Started -> errorCode = ""
            is LaunchResult.Rejected -> errorCode = result.reason
            else -> {}
        }
    }
    fun handleLaunch(result: LaunchResult) {
        when (result) {
            is LaunchResult.RequestPermissions -> {
                grantInFlight = true
                consent.launch(result.permissions.toTypedArray())
            }
            is LaunchResult.Started -> errorCode = ""
            is LaunchResult.Rejected -> errorCode = result.reason
            LaunchResult.Idle -> {}
        }
    }
    val launchDirection: (Int) -> Unit = { dir ->
        handleLaunch(AudioLaunch.controller.requestStartDirection(dir, screenVisible))
    }
    val stopDirection: (Int) -> Unit = { dir ->
        errorCode = ""
        AudioLaunch.controller.cancelDirection(dir)
        NativeBridge.stopDirection(dir)
    }
    val stopAll: () -> Unit = {
        errorCode = ""
        AudioLaunch.controller.cancel()
        NativeBridge.stopAll()
    }
    fun selectMetrics(dir: Int) {
        metricsDir = dir
        val anyFlow = state.micDirection.active || state.speakersDirection.active ||
            state.micDirection.outgoing || state.speakersDirection.outgoing ||
            state.micDirection.busy || state.speakersDirection.busy
        if (!anyFlow && state.online && state.mode != dir && !state.duplexActive) {
            NativeBridge.command(NativeBridge.MODE, dir)
        }
    }
    fun connect() {
        errorCode = ""
        val endpoint = address.trim().let { if (':' in it) it else "$it:47619" }
        val err = when (transport) {
            TR_ADB -> NativeBridge.connectTransport(1, "", "", code)
            TR_WIFI -> NativeBridge.connectTransport(2, endpoint, "", code)
            else -> {
                val snap = usbSnapshot
                if (snap?.bindIpv4 == null) {
                    "usb_net_waiting"
                } else {
                    val bad = NativeBridge.validateUsbEndpoint(address.trim(), snap.bindIpv4, snap.json)
                    if (bad.isNotEmpty()) bad
                    else NativeBridge.connectTransport(3, address.trim(), snap.bindIpv4, code)
                }
            }
        }
        if (err.isNotEmpty()) errorCode = err
    }
    val network = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        lanGranted = hasLanPermission()
        val action = pendingLanAction
        pendingLanAction = 0
        if (!ok) {
            errorCode = "error.lan_denied"
            localNetDenied = true
        } else {
            localNetDenied = false
            if (action == 1) searching = true else if (action == 2) connect()
        }
    }
    fun requestLan(action: Int) {
        errorCode = ""
        if (hasLanPermission()) {
            lanGranted = true
            localNetDenied = false
            if (action == 1) searching = true else if (action == 2) connect()
            return
        }
        pendingLanAction = action
        network.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
    }
    fun withNetwork(discover: Boolean) {
        if (transport == TR_ADB) {
            // ADB uses the loopback path and must not require LAN permission.
            lanGranted = hasLanPermission()
            localNetDenied = false
            errorCode = ""
            if (discover) searching = true else connect()
            return
        }
        requestLan(if (discover) 1 else 2)
    }
    fun openAppSettings() {
        runCatching {
            context.startActivity(
                Intent(
                    Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.parse("package:${context.packageName}")
                ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        }
    }
    fun openTetherSettings() {
        val direct = Intent("android.settings.TETHER_SETTINGS")
        if (direct.resolveActivity(context.packageManager) != null) {
            runCatching { context.startActivity(direct.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        } else {
            val wireless = Intent(Settings.ACTION_WIRELESS_SETTINGS)
            runCatching { context.startActivity(wireless.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        }
    }
    if (searching && screenVisible) {
        Discovery(
            { address = it; searching = false; errorCode = "" },
            { searching = false; errorCode = "error_pc_not_found" },
        )
    }
    val profileReady = state.profileId.isEmpty() || state.trusted || reconfirming
    val hasEndpoint = when (transport) {
        TR_WIFI -> address.isNotBlank()
        TR_ADB -> true
        else -> address.isNotBlank() && usbSnapshot?.bindIpv4 != null
    }
    val canConnect = ready && !grantInFlight && !profileSaving && profileReady &&
        (state.trusted && !reconfirming || code.length == 8) && hasEndpoint

    Box(Modifier.fillMaxSize().safeDrawingPadding()) {
        if (hist.open) {
            HistoryScreen(
                hist = hist,
                state = state,
                langCode = langCode,
                onClose = { hist.open = false; hist.compareOpen = false; hist.previewOpen = false },
                onSavePreview = { openSavePreview() },
                onPreviewSave = { confirmPreviewSave() },
                onPreviewCancel = { hist.previewOpen = false; hist.error = ""; hist.notice = "" },
                onRefresh = { refreshHistory() },
                onSelect = { id ->
                    hist.notice = ""
                    if (hist.selected.contains(id)) {
                        hist.selected = hist.selected.filter { it != id }
                        hist.compareOpen = false
                    } else if (hist.selected.size >= 2) {
                        hist.replacePrompt = id
                    } else {
                        hist.selected = hist.selected + id
                        hist.compareOpen = false
                    }
                },
                onReplace = { slot, id ->
                    hist.selected = if (slot == 0) listOf(id, hist.selected[1]) else listOf(hist.selected[0], id)
                    hist.replacePrompt = null
                    hist.compareOpen = false
                },
                onCancelReplace = { hist.replacePrompt = null },
                onSwap = { swapCompare() },
                onCompare = { openCompare() },
                onBoundary = { code ->
                    hist.compareBoundary = code
                    recomputeCompare(code)
                },
                onDirection = { hist.compareDir = it },
                onDetail = { loadDetail(it) },
                onDeleteOne = { hist.deleteOne = it },
                onDeleteAll = { hist.deleteAll = hist.total },
                onCancelDelete = { hist.deleteOne = null; hist.deleteAll = null },
                onConfirmDelete = { confirmDelete() },
                onFilterT = { hist.filterT = it; refreshHistory() },
                onFilterD = { hist.filterD = it; refreshHistory() },
                onBackCompare = { hist.compareOpen = false; hist.compareJson = null },
                onStop = stopDirection,
                onStopAll = stopAll,
                onOpenSettings = { showSettings = true },
            )
        } else {
            Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
                Row(
                    Modifier.fillMaxWidth().padding(top = 10.dp, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Image(
                        painterResource(R.drawable.ic_mark),
                        stringResource(R.string.cd_logo),
                        Modifier.size(40.dp).background(Navy, RoundedCornerShape(13.dp)),
                    )
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text(
                            stringResource(R.string.app_name),
                            fontSize = 23.sp,
                            fontWeight = FontWeight.Bold,
                            letterSpacing = (-0.7).sp,
                        )
                        if (state.peerName.isNotBlank()) {
                            val trLabel = stringResource(
                                when (state.transport) {
                                    2 -> R.string.transport_wifi_lan
                                    1 -> R.string.transport_usb_adb
                                    else -> R.string.transport_usb_network
                                }
                            )
                            Text(
                                "$trLabel · ${state.peerName}",
                                fontSize = 11.sp,
                                color = colors.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    TextButton(onClick = { showProfilesDialog = true }) {
                        Text(stringResource(R.string.profiles_title), color = colors.onSurfaceVariant, fontSize = 12.sp)
                    }
                    TextButton(onClick = { openHistory() }) {
                        Text(stringResource(R.string.history_open), color = colors.onSurfaceVariant, fontSize = 12.sp)
                    }
                    TextButton(onClick = { showSettings = true }) {
                        Text(stringResource(R.string.settings), color = colors.onSurfaceVariant, fontSize = 12.sp)
                    }
                }
                if (!state.schemaOk) {
                    Text(
                        noticeString("launch.schema"),
                        color = colors.error,
                        modifier = Modifier.padding(vertical = 6.dp),
                    )
                }
                if (state.offline) {
                    OfflineBody(
                        modifier = Modifier.weight(1f).fillMaxWidth(),
                        state = state,
                        transport = transport,
                        onTransport = {
                            transport = it
                            searching = false
                            errorCode = ""
                            localNetDenied = false
                            discoveredPcs = emptyList()
                            if (it == TR_USB_NET) {
                                usbRefresh++
                                if (!hasLanPermission() && pendingLanAction == 0) {
                                    pendingLanAction = 3
                                    network.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
                                }
                            }
                        },
                        profiles = profiles,
                        profileMissing = profileMissing,
                        reconfirming = reconfirming,
                        rememberPair = rememberPair,
                        onRemember = { rememberPair = it },
                        onNewPair = { newPair() },
                        onSelectProfile = { rec ->
                            if (state.online) switchTarget = rec else selectProfileNow(rec.id)
                        },
                        onRenameProfile = { renameTarget = it; renameText = it.alias; renameError = "" },
                        onForgetProfile = { forgetTarget = it; forgetError = "" },
                        onReplaceTrust = { replaceTarget = it; replaceError = "" },
                        address = address,
                        onAddress = { address = it },
                        code = code,
                        onCode = { code = it.filter { c -> c in '0'..'9' }.take(8) },
                        usbSnapshot = usbSnapshot,
                        onRefreshUsb = {
                            usbRefresh++
                            UsbNetPath.startWatch(context)
                        },
                        onOpenTetherHelp = { tetherWarn = true },
                        searching = searching,
                        errorCode = errorCode,
                        profileError = profileError,
                        saveNotice = saveNotice,
                        canConnect = canConnect,
                        onSearch = { withNetwork(true) },
                        onConnect = { errorCode = ""; withNetwork(false) },
                        onOpenSettings = { openAppSettings() },
                        localNetDenied = localNetDenied,
                        lanGranted = lanGranted,
                        onRequestLan = { requestLan(3) },
                        discoveredPcs = discoveredPcs,
                        onSelectPc = { picked ->
                            address = picked
                            autoFilledAddress = picked
                            errorCode = ""
                        },
                    )
                } else {
                    val callbacks = BodyCallbacks(
                        metricsDir = metricsDir,
                        onMetrics = ::selectMetrics,
                        onGain = { NativeBridge.command(NativeBridge.GAIN, it) },
                        onVolume = { NativeBridge.command(NativeBridge.VOLUME, it) },
                        onProfile = { NativeBridge.command(NativeBridge.PROFILE, it) },
                        onDetails = { detailsOpen = !detailsOpen },
                        locale = locale,
                    )
                    val modifier = Modifier.weight(1f).fillMaxWidth()
                    when (ui.layout) {
                        "compact" -> CompactBody(modifier, state, graph, detailsOpen, callbacks)
                        "diagnostics" -> DiagnosticsBody(modifier, state, graph, callbacks)
                        else -> StandardBody(modifier, state, graph, detailsOpen, callbacks)
                    }
                    if (state.micDirection.noticeCode.isNotBlank() && metricsDir == 1) {
                        Text(
                            noticeString(state.micDirection.noticeCode),
                            color = colors.primary,
                            fontSize = 13.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    if (state.speakersDirection.noticeCode.isNotBlank() && metricsDir == 2) {
                        Text(
                            noticeString(state.speakersDirection.noticeCode),
                            color = colors.primary,
                            fontSize = 13.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    if (state.noticeCode.isNotBlank()) {
                        Text(
                            noticeString(state.noticeCode),
                            color = if (state.phase == "Failed") colors.error else colors.primary,
                            fontSize = 13.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    if (errorCode.isNotBlank()) {
                        Text(
                            noticeString(errorCode),
                            color = colors.error,
                            fontSize = 13.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    if (saveNotice.isNotBlank()) {
                        Text(
                            noticeString(saveNotice),
                            color = colors.primary,
                            fontSize = 13.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    if (profileSaving) {
                        Text(
                            stringResource(R.string.profiles_loading),
                            color = colors.onSurfaceVariant,
                            fontSize = 12.sp,
                        )
                    }
                    BottomActions(
                        state = state,
                        metricsDir = metricsDir,
                        onLaunch = launchDirection,
                        onStopDirection = stopDirection,
                        onStopAll = stopAll,
                        onDisconnect = {
                            errorCode = ""
                            AudioLaunch.controller.cancel()
                            NativeBridge.command(NativeBridge.DISCONNECT)
                        },
                        onError = { errorCode = it },
                    )
                }
            }
        }
    }
    if (showSettings) {
        SettingsDialog(
            ui = ui,
            state = state,
            onUiChange = onUiChange,
            onDismiss = { showSettings = false },
            onStopMic = { stopDirection(1) },
            onPauseSpeakers = { stopDirection(2) },
            onStopAll = stopAll,
            onOpenHistory = { showSettings = false; openHistory() },
            onSaveSession = { showSettings = false; openSavePreview() },
            onForget = {
                val rec = profiles.find { it.id == state.profileId }
                if (rec != null) {
                    forgetTarget = rec
                    forgetError = ""
                } else {
                    AudioLaunch.controller.cancel()
                    NativeBridge.command(NativeBridge.FORGET)
                }
                showSettings = false
            },
        )
    }
    // ---- Profile dialogs (with immediate stop available) ----
    if (showProfilesDialog) {
        AlertDialog(
            onDismissRequest = { showProfilesDialog = false },
            title = { Text(stringResource(R.string.profiles_title)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuickStopRow(state, stopDirection, stopAll)
                    SavedProfilesCard(
                        state = state,
                        profiles = profiles,
                        profileMissing = profileMissing,
                        reconfirming = reconfirming,
                        onNewPair = { newPair(); showProfilesDialog = false },
                        onSelect = { rec ->
                            showProfilesDialog = false
                            if (state.online) switchTarget = rec else selectProfileNow(rec.id)
                        },
                        onRename = { renameTarget = it; renameText = it.alias; renameError = "" },
                        onForget = { forgetTarget = it; forgetError = "" },
                        onReplace = { replaceTarget = it; replaceError = "" },
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = { showProfilesDialog = false }) { Text(stringResource(R.string.done)) }
            },
        )
    }
    renameTarget?.let { rec ->
        AlertDialog(
            onDismissRequest = { renameTarget = null },
            title = { Text(stringResource(R.string.profiles_rename)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuickStopRow(state, stopDirection, stopAll)
                    Text(stringResource(R.string.profiles_alias_hint), color = colors.onSurfaceVariant, fontSize = 13.sp)
                    OutlinedTextField(
                        value = renameText,
                        onValueChange = { renameText = it },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (renameError.isNotBlank()) Text(noticeString(renameError), color = colors.error)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val raw = NativeBridge.profileRename(rec.id, renameText, rec.revision)
                    val err = parseErrorCode(raw)
                    if (err != null) renameError = err else {
                        refreshProfiles(); renameTarget = null
                    }
                }) { Text(stringResource(R.string.done)) }
            },
            dismissButton = { TextButton(onClick = { renameTarget = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    forgetTarget?.let { rec ->
        AlertDialog(
            onDismissRequest = { forgetTarget = null },
            title = { Text(stringResource(R.string.profiles_forget)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuickStopRow(state, stopDirection, stopAll)
                    Text(rec.alias, fontWeight = FontWeight.SemiBold)
                    Text(stringResource(R.string.dlg_forget_details))
                    Text(stringResource(R.string.profiles_forget_history_note), color = colors.onSurfaceVariant, fontSize = 13.sp)
                    if (forgetError.isNotBlank()) Text(noticeString(forgetError), color = colors.error)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val selected = rec.id == state.profileId
                    if (selected) {
                        AudioLaunch.controller.cancel()
                        NativeBridge.stopAll()
                    }
                    val raw = NativeBridge.profileRemove(rec.id)
                    val err = parseErrorCode(raw)
                    if (err != null) {
                        forgetError = err
                    } else {
                        val removed = parseRecord(raw)
                        scope.launch {
                            val ok = withContext(Dispatchers.IO) {
                                if (removed == null) false else runCatching { vault.deleteSlotDurable(removed.slot) }.getOrDefault(false)
                            }
                            if (!ok) errorCode = "pair_remove_pending" else saveNotice = "pair_removed"
                            if (selected) {
                                profileMissing = false
                                reconfirming = false
                                lastAudio = Triple(0, 80, 1)
                            }
                            refreshProfiles()
                            state = NativeBridge.state()
                            forgetTarget = null
                        }
                    }
                }) { Text(stringResource(R.string.dlg_forget_button), color = colors.error) }
            },
            dismissButton = { TextButton(onClick = { forgetTarget = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    replaceTarget?.let { rec ->
        AlertDialog(
            onDismissRequest = { replaceTarget = null },
            title = { Text(stringResource(R.string.profiles_replace_confirm)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuickStopRow(state, stopDirection, stopAll)
                    Text(stringResource(R.string.pair_replace_details))
                    if (replaceError.isNotBlank()) Text(noticeString(replaceError), color = colors.error)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val raw = NativeBridge.profileReplaceTrust(rec.id, rec.revision)
                    val err = parseErrorCode(raw)
                    if (err != null) replaceError = err else {
                        val oldSlot = runCatching { JSONObject(raw).optString("old_slot") }.getOrNull().orEmpty()
                        if (oldSlot.isNotEmpty()) {
                            scope.launch {
                                withContext(Dispatchers.IO) { runCatching { vault.deleteSlotDurable(oldSlot) } }
                            }
                        }
                        profileMissing = false
                        reconfirming = true
                        lastAudio = Triple(0, 80, 1)
                        saveNotice = ""
                        refreshProfiles()
                        state = NativeBridge.state()
                        replaceTarget = null
                    }
                }) { Text(stringResource(R.string.profiles_replace_confirm)) }
            },
            dismissButton = { TextButton(onClick = { replaceTarget = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    switchTarget?.let { rec ->
        AlertDialog(
            onDismissRequest = { switchTarget = null },
            title = { Text(stringResource(R.string.profiles_switch_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuickStopRow(state, stopDirection, stopAll)
                    Text(stringResource(R.string.profiles_switch_details))
                    Text(rec.alias, fontWeight = FontWeight.SemiBold)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    AudioLaunch.controller.cancel()
                    pendingSwitch = rec.id
                    NativeBridge.command(NativeBridge.DISCONNECT)
                    switchTarget = null
                }) { Text(stringResource(R.string.profiles_switch_confirm)) }
            },
            dismissButton = { TextButton(onClick = { switchTarget = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    if (tetherWarn) {
        AlertDialog(
            onDismissRequest = { tetherWarn = false },
            title = { Text(stringResource(R.string.usb_net_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuickStopRow(state, stopDirection, stopAll)
                    Text(stringResource(R.string.usb_net_warn_traffic))
                    Text(stringResource(R.string.usb_net_settings_steps), color = colors.onSurfaceVariant, fontSize = 13.sp)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    tetherWarn = false
                    openTetherSettings()
                }) { Text(stringResource(R.string.usb_net_open_settings)) }
            },
            dismissButton = { TextButton(onClick = { tetherWarn = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    if (deleteConfirmActive(hist)) {
        val one = hist.deleteOne
        val all = hist.deleteAll
        AlertDialog(
            onDismissRequest = { hist.deleteOne = null; hist.deleteAll = null },
            title = { Text(stringResource(R.string.history_delete_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuickStopRow(state, stopDirection, stopAll)
                    if (one != null) {
                        Text(stringResource(R.string.history_delete_one_details))
                        Text(
                            "${formatLocalDateTime(one.savedAtUtc)} · ${one.directions.joinToString(" + ")}",
                            color = colors.onSurfaceVariant,
                            fontSize = 13.sp,
                        )
                    } else if (all != null) {
                        Text(stringResource(R.string.history_delete_all_details, all))
                        Text(stringResource(R.string.history_delete_filter_note), color = colors.onSurfaceVariant, fontSize = 13.sp)
                    }
                    Text(stringResource(R.string.history_delete_keep_trust), color = colors.onSurfaceVariant, fontSize = 13.sp)
                    if (hist.error.isNotBlank()) Text(noticeString(hist.error), color = colors.error)
                }
            },
            confirmButton = {
                TextButton(onClick = { confirmDelete() }) { Text(stringResource(R.string.history_delete_confirm), color = colors.error) }
            },
            dismissButton = {
                TextButton(onClick = { hist.deleteOne = null; hist.deleteAll = null }) { Text(stringResource(R.string.cancel)) }
            },
        )
    }
}

private fun deleteConfirmActive(hist: HistoryUiState): Boolean = hist.deleteOne != null || hist.deleteAll != null

@Composable
private fun CompactActionButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    primary: Boolean = false,
    danger: Boolean = false,
) {
    val label: @Composable () -> Unit = {
        Text(
            text,
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            softWrap = false,
            textAlign = TextAlign.Center,
            color = if (danger) colors.error else Color.Unspecified,
        )
    }
    val padding = PaddingValues(horizontal = 10.dp, vertical = 4.dp)
    if (primary) {
        Button(
            onClick = onClick,
            enabled = enabled,
            shape = RoundedCornerShape(14.dp),
            contentPadding = padding,
            modifier = modifier.heightIn(min = 44.dp),
        ) { label() }
    } else {
        OutlinedButton(
            onClick = onClick,
            enabled = enabled,
            shape = RoundedCornerShape(14.dp),
            contentPadding = padding,
            colors = if (danger) ButtonDefaults.outlinedButtonColors(contentColor = colors.error)
            else ButtonDefaults.outlinedButtonColors(),
            modifier = modifier.heightIn(min = 44.dp),
        ) { label() }
    }
}

@Composable
private fun HistoryPill(
    text: String,
    modifier: Modifier = Modifier,
    emphasized: Boolean = false,
    alert: Boolean = false,
) {
    Surface(
        shape = RoundedCornerShape(8.dp),
        color = when {
            alert -> colors.error.copy(alpha = 0.16f)
            emphasized -> colors.primary
            else -> colors.surfaceContainerHigh
        },
        contentColor = when {
            alert -> colors.error
            emphasized -> colors.onPrimary
            else -> colors.onSurfaceVariant
        },
        modifier = modifier,
    ) {
        Text(
            text,
            fontSize = 11.sp,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun QuickStopRow(state: State, onStop: (Int) -> Unit, onStopAll: () -> Unit) {
    val micBusy = state.micDirection.busy || state.micDirection.outgoing ||
        state.micDirection.phase == "Live" || state.micDirection.phase == "Waiting"
    val spkBusy = state.speakersDirection.busy || state.speakersDirection.outgoing ||
        state.speakersDirection.phase == "Live" || state.speakersDirection.phase == "Waiting"
    val any = micBusy || spkBusy || state.micDirection.active || state.speakersDirection.active
    Surface(
        shape = RoundedCornerShape(18.dp),
        color = colors.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            Modifier.padding(6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedButton(
                onClick = { onStop(1) },
                enabled = micBusy,
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 2.dp),
                modifier = Modifier.weight(1f).heightIn(min = 44.dp),
            ) {
                Text(
                    stringResource(R.string.act_mic_mute),
                    fontSize = 11.sp,
                    maxLines = 2,
                    textAlign = TextAlign.Center,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            OutlinedButton(
                onClick = { onStop(2) },
                enabled = spkBusy,
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 2.dp),
                modifier = Modifier.weight(1f).heightIn(min = 44.dp),
            ) {
                Text(
                    stringResource(R.string.act_spk_pause),
                    fontSize = 11.sp,
                    maxLines = 2,
                    textAlign = TextAlign.Center,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            OutlinedButton(
                onClick = onStopAll,
                enabled = any,
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 2.dp),
                colors = ButtonDefaults.outlinedButtonColors(contentColor = colors.error),
                modifier = Modifier.weight(1f).heightIn(min = 44.dp),
            ) {
                Text(
                    stringResource(R.string.stop_all),
                    fontSize = 11.sp,
                    maxLines = 2,
                    textAlign = TextAlign.Center,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun SavedProfilesCard(
    state: State,
    profiles: List<ProfileRow>,
    profileMissing: Boolean,
    reconfirming: Boolean,
    onNewPair: () -> Unit,
    onSelect: (ProfileRow) -> Unit,
    onRename: (ProfileRow) -> Unit,
    onForget: (ProfileRow) -> Unit,
    onReplace: (ProfileRow) -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(26.dp),
        color = colors.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    stringResource(R.string.profiles_title),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                CompactActionButton(
                    text = stringResource(R.string.profiles_add_short),
                    onClick = onNewPair,
                    modifier = Modifier.padding(start = 8.dp),
                )
            }
            if (profiles.isEmpty()) {
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = colors.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(R.string.profiles_new), fontWeight = FontWeight.Medium, fontSize = 14.sp)
                        Text(stringResource(R.string.history_empty), color = colors.onSurfaceVariant, fontSize = 12.sp)
                    }
                }
            }
            for (rec in profiles) {
                val selected = rec.id == state.profileId
                Surface(
                    shape = RoundedCornerShape(18.dp),
                    color = if (selected) colors.primaryContainer else colors.surfaceContainerHigh,
                    contentColor = if (selected) colors.onPrimaryContainer else colors.onSurface,
                    modifier = Modifier.fillMaxWidth().semantics { this.selected = selected },
                ) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                rec.alias,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 16.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            if (selected) {
                                HistoryPill(stringResource(R.string.profiles_selected), emphasized = true)
                            }
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            HistoryPill(
                                when (rec.lastTransport) {
                                    1 -> stringResource(R.string.transport_usb_adb)
                                    2 -> stringResource(R.string.transport_wifi_lan)
                                    3 -> stringResource(R.string.transport_usb_network)
                                    else -> stringResource(R.string.history_unknown)
                                }
                            )
                        }
                        if (!selected) {
                            Button(
                                onClick = { onSelect(rec) },
                                shape = RoundedCornerShape(14.dp),
                                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                                modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp),
                            ) {
                                Text(
                                    stringResource(R.string.profiles_connect),
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 1,
                                )
                            }
                        }
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            CompactActionButton(
                                text = stringResource(R.string.profiles_rename),
                                onClick = { onRename(rec) },
                                modifier = Modifier.weight(1f),
                            )
                            CompactActionButton(
                                text = stringResource(R.string.profiles_forget),
                                onClick = { onForget(rec) },
                                modifier = Modifier.weight(1f),
                                danger = true,
                            )
                        }
                        if (selected && profileMissing && !reconfirming) {
                            Text(stringResource(R.string.pair_secret_missing), color = colors.error, fontSize = 12.sp)
                            CompactActionButton(
                                text = stringResource(R.string.profiles_replace_confirm),
                                onClick = { onReplace(rec) },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                        if (selected && reconfirming) {
                            Text(stringResource(R.string.pair_enter_code_new), color = colors.primary, fontSize = 12.sp)
                        }
                    }
                }
            }
        }
    }
}

private data class BodyCallbacks(
    val metricsDir: Int,
    val onMetrics: (Int) -> Unit,
    val onGain: (Int) -> Unit,
    val onVolume: (Int) -> Unit,
    val onProfile: (Int) -> Unit,
    val onDetails: () -> Unit,
    val locale: Locale,
)

@Composable
private fun OfflineBody(
    modifier: Modifier,
    state: State,
    transport: Int,
    onTransport: (Int) -> Unit,
    profiles: List<ProfileRow>,
    profileMissing: Boolean,
    reconfirming: Boolean,
    rememberPair: Boolean,
    onRemember: (Boolean) -> Unit,
    onNewPair: () -> Unit,
    onSelectProfile: (ProfileRow) -> Unit,
    onRenameProfile: (ProfileRow) -> Unit,
    onForgetProfile: (ProfileRow) -> Unit,
    onReplaceTrust: (ProfileRow) -> Unit,
    address: String,
    onAddress: (String) -> Unit,
    code: String,
    onCode: (String) -> Unit,
    usbSnapshot: UsbSnapshotResult?,
    onRefreshUsb: () -> Unit,
    onOpenTetherHelp: () -> Unit,
    searching: Boolean,
    errorCode: String,
    profileError: String,
    saveNotice: String,
    canConnect: Boolean,
    onSearch: () -> Unit,
    onConnect: () -> Unit,
    onOpenSettings: () -> Unit,
    localNetDenied: Boolean,
    lanGranted: Boolean,
    onRequestLan: () -> Unit,
    discoveredPcs: List<DiscoveredPc>,
    onSelectPc: (String) -> Unit,
) {
    Column(modifier) {
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                stringResource(R.string.connect_title),
                style = MaterialTheme.typography.headlineMedium,
                fontWeight = FontWeight.SemiBold,
            )
            Text(stringResource(R.string.connect_subtitle), color = colors.onSurfaceVariant)
            if (profileError.isNotBlank()) {
                Text(noticeString(profileError), color = colors.error)
            }
            SavedProfilesCard(
                state = state,
                profiles = profiles,
                profileMissing = profileMissing,
                reconfirming = reconfirming,
                onNewPair = onNewPair,
                onSelect = onSelectProfile,
                onRename = onRenameProfile,
                onForget = onForgetProfile,
                onReplace = onReplaceTrust,
            )
            TransportPicker(transport, onTransport)
            Surface(shape = RoundedCornerShape(26.dp), color = colors.surfaceContainer, modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    ConnectionGraphic(transport != TR_ADB)
                    Text(
                        stringResource(
                            when (transport) {
                                TR_WIFI -> R.string.wifi_title
                                TR_ADB -> R.string.usb_adb_title
                                else -> R.string.usb_net_title
                            }
                        ),
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.Bold,
                    )
                    when (transport) {
                        TR_WIFI -> {
                            OutlinedTextField(
                                value = address,
                                onValueChange = onAddress,
                                label = { Text(stringResource(R.string.wifi_address_label)) },
                                placeholder = { Text(stringResource(R.string.wifi_address_placeholder)) },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            OutlinedButton(
                                onClick = onSearch,
                                enabled = !searching,
                                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                            ) {
                                Text(stringResource(if (searching) R.string.searching else R.string.find_computer))
                            }
                        }
                        TR_ADB -> Text(stringResource(R.string.usb_adb_hint), color = colors.onSurfaceVariant)
                        else -> {
                            Text(stringResource(R.string.usb_net_warn_traffic), color = colors.error, fontSize = 13.sp)
                            Text(stringResource(R.string.usb_net_settings_steps), color = colors.onSurfaceVariant, fontSize = 13.sp)
                            OutlinedButton(
                                onClick = onOpenTetherHelp,
                                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                            ) { Text(stringResource(R.string.usb_net_open_settings)) }
                            OutlinedButton(
                                onClick = onRefreshUsb,
                                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                            ) { Text(stringResource(R.string.usb_net_check_again)) }
                            val candidates = usbSnapshot?.candidates ?: emptyList()
                            if (candidates.isNotEmpty()) {
                                val label = candidates.joinToString(" · ") {
                                    "${it.name} ${it.ipv4}/${it.prefix}"
                                }
                                Text(
                                    stringResource(R.string.usb_net_modem_found, label),
                                    color = colors.primary,
                                    fontSize = 13.sp,
                                )
                            } else {
                                Text(
                                    stringResource(R.string.usb_net_modem_missing),
                                    color = colors.error,
                                    fontSize = 13.sp,
                                )
                            }
                            if (lanGranted && candidates.isNotEmpty()) {
                                Text(
                                    stringResource(R.string.usb_net_pcs_title),
                                    fontWeight = FontWeight.SemiBold,
                                    fontSize = 13.sp,
                                )
                                if (discoveredPcs.isEmpty()) {
                                    Text(
                                        stringResource(R.string.usb_net_pcs_searching),
                                        color = colors.onSurfaceVariant,
                                        fontSize = 13.sp,
                                    )
                                } else {
                                    discoveredPcs.forEach { pc ->
                                        val selected = address.trim() == pc.endpoint
                                        Surface(
                                            onClick = { onSelectPc(pc.endpoint) },
                                            shape = RoundedCornerShape(14.dp),
                                            color = if (selected) colors.primaryContainer
                                            else colors.surfaceContainerHigh,
                                            contentColor = if (selected) colors.onPrimaryContainer
                                            else colors.onSurface,
                                            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                                        ) {
                                            Row(
                                                Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                            ) {
                                                Text(
                                                    pc.displayName,
                                                    fontWeight = FontWeight.SemiBold,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                    modifier = Modifier.weight(1f),
                                                )
                                                Text(
                                                    pc.endpoint,
                                                    fontSize = 12.sp,
                                                    fontFamily = FontFamily.Monospace,
                                                    color = if (selected) colors.onPrimaryContainer
                                                    else colors.onSurfaceVariant,
                                                    maxLines = 1,
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                            OutlinedTextField(
                                value = address,
                                onValueChange = onAddress,
                                label = { Text(stringResource(R.string.usb_net_address_label)) },
                                placeholder = { Text(stringResource(R.string.usb_net_address_placeholder)) },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }
            if (transport != TR_ADB && Build.VERSION.SDK_INT >= 37 && !lanGranted) {
                if (localNetDenied) {
                    Text(
                        stringResource(
                            if (transport == TR_USB_NET) R.string.usb_net_permission_rationale
                            else R.string.notice_error_lan_denied
                        ),
                        color = colors.error,
                        fontSize = 13.sp,
                    )
                    OutlinedButton(
                        onClick = onOpenSettings,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) { Text(stringResource(R.string.settings)) }
                } else if (transport == TR_USB_NET) {
                    Text(
                        stringResource(R.string.usb_net_permission_rationale),
                        color = colors.error,
                        fontSize = 13.sp,
                    )
                    Button(
                        onClick = onRequestLan,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) { Text(stringResource(R.string.usb_net_lan_allow)) }
                }
            }
            if (!state.trusted || reconfirming) {
                OutlinedTextField(
                    value = code,
                    onValueChange = onCode,
                    label = { Text(stringResource(R.string.code_label)) },
                    placeholder = { Text(stringResource(R.string.code_placeholder)) },
                    singleLine = true,
                    textStyle = MaterialTheme.typography.titleLarge.copy(letterSpacing = 4.sp),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                    shape = RoundedCornerShape(20.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                Text(stringResource(R.string.trusted_pair_note), color = colors.primary)
            }
            if (state.profileId.isEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = rememberPair, onCheckedChange = onRemember)
                    Text(stringResource(R.string.pair_remember))
                }
            }
            if (errorCode.isNotBlank()) {
                Text(noticeString(errorCode), color = colors.error)
            }
            if (saveNotice.isNotBlank()) {
                Text(noticeString(saveNotice), color = colors.primary)
            }
        }
        Button(
            onClick = onConnect,
            enabled = canConnect,
            shape = RoundedCornerShape(30.dp),
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 10.dp).heightIn(min = 56.dp),
        ) {
            Text(stringResource(R.string.connect_title), fontSize = 17.sp, fontWeight = FontWeight.Bold)
        }
    }
}

@Composable
private fun TransportPicker(transport: Int, onTransport: (Int) -> Unit) {
    val options = listOf(
        TR_WIFI to stringResource(R.string.transport_wifi_lan),
        TR_ADB to stringResource(R.string.transport_usb_adb),
        TR_USB_NET to stringResource(R.string.transport_usb_network),
    )
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for ((code, label) in options) {
            val selected = code == transport
            Surface(
                onClick = { onTransport(code) },
                shape = RoundedCornerShape(18.dp),
                color = if (selected) colors.primaryContainer else colors.surfaceContainer,
                contentColor = if (selected) colors.onPrimaryContainer else colors.onSurface,
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics {
                    this.selected = selected
                    contentDescription = label
                },
            ) {
                Row(
                    Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(selected = selected, onClick = null)
                    Spacer(Modifier.width(8.dp))
                    Text(label, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal)
                }
            }
        }
    }
}

@Composable
private fun DirectionSegments(state: State, metricsDir: Int, onMetrics: (Int) -> Unit) {
    val names = listOf(stringResource(R.string.tab_mic), stringResource(R.string.tab_spk))
    val selected = if (metricsDir == 1) 0 else 1
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Segments(names, selected) { onMetrics(if (it == 0) 1 else 2) }
        if (state.micDirection.active && state.speakersDirection.active) {
            Text(
                stringResource(R.string.duplex_both_active),
                color = colors.primary,
                fontSize = 13.sp,
            )
        } else if (state.duplexCapable && !state.routeEligible &&
            (state.micDirection.active || state.speakersDirection.active)
        ) {
            Text(
                noticeString("duplex.not_eligible"),
                color = colors.onSurfaceVariant,
                fontSize = 13.sp,
            )
        }
    }
}

@Composable
private fun DirectionCard(
    state: State,
    dir: Int,
    callbacks: BodyCallbacks,
    full: Boolean = true,
) {
    val d = state.direction(dir)
    val mic = dir == NativeBridge.DIR_MIC
    val settingKey = if (mic) "gain" else "volume"
    val amount = state.settings.optInt(settingKey, if (mic) 0 else 80)
    // Local drag/optimistic state must survive snapshot polling (generation
    // changes every update). Clearing it immediately on release made the
    // slider snap back until the next engine snapshot arrived.
    var drag by remember(settingKey, state.profileId) { mutableStateOf<Float?>(null) }
    var pending by remember(settingKey, state.profileId) { mutableStateOf<Int?>(null) }
    LaunchedEffect(amount, pending) {
        if (pending != null && amount == pending) pending = null
    }
    LaunchedEffect(pending, settingKey, state.profileId) {
        if (pending != null) {
            delay(1500L)
            if (pending != null && amount != pending) pending = null
        }
    }
    val v = drag ?: (pending ?: amount).toFloat()
    val range = if (mic) -12f..24f else 0f..100f
    val db = if (d.peak > 0f) 20f * log10(d.peak) else -120f
    val levelLabel = stringResource(R.string.cd_level, db.roundToInt())
    val outputName = actualDeviceName(dir, state.routeGeneration)
    val dirLabel = stringResource(if (mic) R.string.tab_mic else R.string.tab_spk)
    val phaseLabel = stringResource(phaseTitleRes(dir, d.phase))
    val clippingText = stringResource(R.string.clipping_reduce)
    val sliderLabel = stringResource(if (mic) R.string.gain else R.string.volume)
    Surface(
        shape = RoundedCornerShape(24.dp),
        color = colors.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            Modifier.padding(if (full) 18.dp else 12.dp).semantics {
                contentDescription = dirLabel
                stateDescription = phaseLabel
            },
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(
                        if (mic) stringResource(R.string.route_mic) else stringResource(R.string.route_spk),
                        fontWeight = FontWeight.Medium,
                    )
                    Text(
                        stringResource(phaseTitleRes(dir, d.phase)),
                        color = if (d.phase == "Live" || d.phase == "Ready" && d.online) colors.primary
                        else colors.onSurfaceVariant,
                        fontSize = 13.sp,
                    )
                }
                Text(
                    dbText(d.peak, callbacks.locale),
                    fontWeight = FontWeight.SemiBold,
                    color = if (d.clipping) colors.error else colors.primary,
                )
            }
            if (outputName.isNotBlank()) {
                Text(
                    stringResource(if (mic) R.string.input_device else R.string.playback_device, outputName),
                    color = colors.onSurfaceVariant,
                    fontSize = 12.sp,
                )
            }
            if (full) {
                if (mic) {
                    MeterBar(d.peak, levelLabel)
                } else {
                    MeterBar(d.peakL, levelLabel + " L")
                    MeterBar(d.peakR, levelLabel + " R")
                }
            } else {
                Text(
                    stringResource(phaseTitleRes(dir, d.phase)),
                    color = colors.onSurfaceVariant,
                    fontSize = 13.sp,
                )
            }
            if (mic && d.clipping) {
                Text(clippingText, color = colors.error, fontSize = 13.sp)
            }
            if (d.noticeCode.isNotBlank()) {
                Text(noticeString(d.noticeCode), color = colors.onSurfaceVariant, fontSize = 12.sp)
            }
            if (full) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        stringResource(if (mic) R.string.gain else R.string.volume),
                        modifier = Modifier.weight(1f),
                    )
                    val valueText = if (mic) {
                        val signed = if (v.roundToInt() > 0) "+${v.roundToInt()}" else v.roundToInt().toString()
                        stringResource(R.string.unit_db, signed)
                    } else {
                        "${v.roundToInt()} %"
                    }
                    Text(valueText, color = colors.primary, fontWeight = FontWeight.Medium)
                }
                Slider(
                    value = v.coerceIn(range.start, range.endInclusive),
                    onValueChange = { drag = it; pending = null },
                    onValueChangeFinished = {
                        val value = (drag ?: (pending ?: amount).toFloat()).roundToInt()
                        drag = null
                        pending = value
                        if (mic) callbacks.onGain(value) else callbacks.onVolume(value)
                    },
                    valueRange = range,
                    steps = 0,
                    modifier = Modifier.fillMaxWidth().semantics {
                        stateDescription = sliderLabel
                    },
                )
                Row(horizontalArrangement = Arrangement.End, modifier = Modifier.fillMaxWidth()) {
                    TextButton(
                        onClick = {
                            drag = null
                            val reset = if (mic) 0 else 80
                            pending = reset
                            if (mic) callbacks.onGain(0) else callbacks.onVolume(80)
                        },
                        modifier = Modifier.heightIn(min = 48.dp),
                    ) { Text(stringResource(R.string.reset)) }
                }
                val profiles = listOf(
                    stringResource(R.string.profile_auto),
                    stringResource(R.string.profile_fast),
                    stringResource(R.string.profile_stable),
                )
                val selectedProfile = (state.settings.optInt("profile", 1) - 1).coerceIn(0, 2)
                Column {
                    Text(stringResource(R.string.profile_title), fontSize = 13.sp, color = colors.onSurfaceVariant)
                    Segments(profiles, selectedProfile) { callbacks.onProfile(it + 1) }
                }
            }
        }
    }
}

@Composable
private fun MeterBar(peak: Float, label: String) {
    val db = if (peak > 0f) 20f * log10(peak) else -120f
    val primary = colors.primary
    val base = colors.surfaceContainerHigh
    Canvas(
        Modifier.fillMaxWidth().height(18.dp).semantics { contentDescription = label }
    ) {
        val step = size.width / 36f
        repeat(36) { i ->
            val active = peak > 0f && i < (db + 60f) / 60f * 36f
            drawRoundRect(
                if (active) primary else base,
                Offset(step * i, 0f),
                Size(step * 0.67f, size.height),
                androidx.compose.ui.geometry.CornerRadius(3f),
            )
        }
    }
}

@Composable
private fun MetricsSummary(state: State, dir: Int, locale: Locale, compact: Boolean = false) {
    val d = state.direction(dir)
    val title = stringResource(if (dir == 1) R.string.metrics_mic else R.string.metrics_spk)
    Surface(shape = RoundedCornerShape(22.dp), color = colors.surfaceContainer) {
        Column(
            Modifier.fillMaxWidth().padding(if (compact) 12.dp else 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(title, fontWeight = FontWeight.SemiBold, fontSize = if (compact) 14.sp else 16.sp)
            Row(Modifier.fillMaxWidth()) {
                StatCell(stringResource(R.string.stat_now), msText(d.delay, locale), Modifier.weight(1f))
                StatCell(stringResource(R.string.stat_average), msText(d.average, locale), Modifier.weight(1f))
            }
            Row(Modifier.fillMaxWidth()) {
                StatCell(stringResource(R.string.stat_loss), pctText(d.loss, locale), Modifier.weight(1f))
                StatCell(stringResource(R.string.stat_buffer), bufferText(d.fill, d.target), Modifier.weight(1f))
            }
            if (d.warn) {
                Text(stringResource(R.string.warn_unstable), color = colors.error, fontSize = 13.sp)
            }
        }
    }
}

@Composable
private fun StatCell(label: String, value: String, modifier: Modifier = Modifier) {
    Column(modifier.padding(vertical = 2.dp)) {
        Text(label, color = colors.onSurfaceVariant, fontSize = 12.sp)
        Text(value, fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
    }
}

@Composable
private fun GraphCard(
    state: State,
    dir: Int,
    points: List<Pair<Float?, Float?>>,
    locale: Locale,
    height: Int,
) {
    val graphDescription = stringResource(R.string.cd_graph)
    val hint = stringResource(R.string.graph_hint)
    val emptyText = stringResource(R.string.graph_empty)
    val statNow = stringResource(R.string.stat_now)
    val statAvg = stringResource(R.string.stat_average)
    val statLoss = stringResource(R.string.stat_loss)
    val d = state.direction(dir)
    val graphState = "$hint; $statNow ${d.delay ?: "—"}; $statAvg ${d.average ?: "—"}; $statLoss ${d.loss ?: "—"}"
    val accent = colors.primary
    val second = colors.onSurfaceVariant
    val grid = colors.surfaceContainerHigh
    Surface(shape = RoundedCornerShape(22.dp), color = colors.surfaceContainer) {
        Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(
                Modifier.fillMaxWidth().height(height.dp).semantics {
                    contentDescription = graphDescription
                    stateDescription = graphState
                }
            ) {
                Canvas(Modifier.fillMaxSize()) {
                    val max = maxOf(100f, points.maxOfOrNull { maxOf(it.first ?: 0f, it.second ?: 0f) } ?: 0f)
                    repeat(3) { k ->
                        val y = size.height * k / 2f
                        drawLine(grid, Offset(0f, y), Offset(size.width, y), 2f)
                    }
                    for (i in 1 until points.size) {
                        fun draw(a: Float?, b: Float?, color: Color, stroke: Float) {
                            if (a != null && b != null) {
                                val x1 = size.width * (240 - points.size + i - 1) / 239f
                                val x2 = size.width * (240 - points.size + i) / 239f
                                drawLine(
                                    color,
                                    Offset(x1, size.height * (1f - a / max)),
                                    Offset(x2, size.height * (1f - b / max)),
                                    stroke,
                                )
                            }
                        }
                        draw(points[i - 1].first, points[i].first, accent, 3f)
                        draw(points[i - 1].second, points[i].second, second, 2f)
                    }
                }
                if (points.isEmpty()) {
                    Text(
                        emptyText,
                        color = colors.onSurfaceVariant,
                        modifier = Modifier.align(Alignment.Center),
                        fontSize = 13.sp,
                    )
                }
            }
            Text(hint, color = colors.onSurfaceVariant, fontSize = 12.sp)
            Text(
                "${stringResource(R.string.stat_rtt)} ${msText(d.rtt, locale)} · " +
                    "${stringResource(R.string.stat_jitter)} ${msText(d.jitter, locale)}",
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
            )
        }
    }
}

@Composable
private fun DiagnosticsDetails(state: State, dir: Int, locale: Locale) {
    val d = state.direction(dir)
    Surface(shape = RoundedCornerShape(22.dp), color = colors.surfaceContainer) {
        Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(Modifier.fillMaxWidth()) {
                StatCell(stringResource(R.string.stat_rtt), msText(d.rtt, locale), Modifier.weight(1f))
                StatCell(stringResource(R.string.stat_jitter), msText(d.jitter, locale), Modifier.weight(1f))
            }
            Row(Modifier.fillMaxWidth()) {
                StatCell(stringResource(R.string.stat_underruns), d.underruns.toString(), Modifier.weight(1f))
                StatCell(stringResource(R.string.stat_overruns), d.overruns.toString(), Modifier.weight(1f))
            }
            Row(Modifier.fillMaxWidth()) {
                StatCell(stringResource(R.string.stat_missing), d.missing.toString(), Modifier.weight(1f))
                StatCell(stringResource(R.string.stat_expected), d.expected.toString(), Modifier.weight(1f))
            }
            Row(Modifier.fillMaxWidth()) {
                StatCell(
                    stringResource(R.string.stat_window),
                    stringResource(R.string.unit_seconds, fmtNumber(locale, d.elapsed / 1000f, 1)),
                    Modifier.weight(1f),
                )
            }
        }
    }
}

@Composable
private fun StandardBody(
    modifier: Modifier,
    state: State,
    graph: List<Pair<Float?, Float?>>,
    detailsOpen: Boolean,
    callbacks: BodyCallbacks,
) {
    val dir = callbacks.metricsDir
    val other = if (dir == 1) 2 else 1
    val otherD = state.direction(other)
    Column(modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                stringResource(
                    when (state.transport) {
                        2 -> R.string.status_wifi_pc
                        3 -> R.string.status_usb_network_pc
                        else -> R.string.status_usb_pc
                    }
                ),
                color = colors.primary,
                fontWeight = FontWeight.Bold,
                fontSize = 12.sp,
                letterSpacing = 1.2.sp,
            )
        }
        DirectionSegments(state, dir, callbacks.onMetrics)
        DirectionCard(state, dir, callbacks, full = true)
        if (otherD.active || otherD.busy || otherD.outgoing || otherD.requested) {
            DirectionCard(state, other, callbacks, full = false)
        }
        MetricsSummary(state, dir, callbacks.locale)
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            TextButton(onClick = callbacks.onDetails, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(if (detailsOpen) stringResource(R.string.done) else stringResource(R.string.details))
            }
        }
        if (detailsOpen) {
            GraphCard(state, dir, graph, callbacks.locale, 120)
            DiagnosticsDetails(state, dir, callbacks.locale)
        }
        Spacer(Modifier.height(4.dp))
    }
}

@Composable
private fun CompactBody(
    modifier: Modifier,
    state: State,
    graph: List<Pair<Float?, Float?>>,
    detailsOpen: Boolean,
    callbacks: BodyCallbacks,
) {
    val dir = callbacks.metricsDir
    Column(modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // Two short status rows for duplex/simplex.
        for (d in listOf(1, 2)) {
            val info = state.direction(d)
            val rowLabel = stringResource(if (d == 1) R.string.tab_mic else R.string.tab_spk)
            val rowPhase = stringResource(phaseTitleRes(d, info.phase))
            Surface(shape = RoundedCornerShape(16.dp), color = colors.surfaceContainer) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 9.dp)
                        .semantics { contentDescription = rowLabel; stateDescription = rowPhase },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        rowLabel,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f),
                        fontSize = 14.sp,
                    )
                    Text(
                        stringResource(phaseTitleRes(d, info.phase)),
                        color = if (info.active) colors.primary else colors.onSurfaceVariant,
                        fontSize = 13.sp,
                    )
                }
            }
        }
        DirectionSegments(state, dir, callbacks.onMetrics)
        MetricsSummary(state, dir, callbacks.locale, compact = true)
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.End,
        ) {
            TextButton(onClick = callbacks.onDetails, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(if (detailsOpen) stringResource(R.string.done) else stringResource(R.string.details))
            }
        }
        if (detailsOpen) {
            DirectionCard(state, dir, callbacks, full = true)
            GraphCard(state, dir, graph, callbacks.locale, 90)
        }
        Spacer(Modifier.height(4.dp))
    }
}

@Composable
private fun DiagnosticsBody(
    modifier: Modifier,
    state: State,
    graph: List<Pair<Float?, Float?>>,
    callbacks: BodyCallbacks,
) {
    val dir = callbacks.metricsDir
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (d in listOf(1, 2)) {
            val info = state.direction(d)
            Surface(shape = RoundedCornerShape(16.dp), color = colors.surfaceContainer) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        stringResource(if (d == 1) R.string.tab_mic else R.string.tab_spk),
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f),
                        fontSize = 14.sp,
                    )
                    Text(
                        stringResource(phaseTitleRes(d, info.phase)),
                        color = if (info.active) colors.primary else colors.onSurfaceVariant,
                        fontSize = 13.sp,
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        dbText(info.peak, callbacks.locale),
                        fontSize = 12.sp,
                        color = colors.primary,
                    )
                }
            }
        }
        DirectionSegments(state, dir, callbacks.onMetrics)
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            MetricsSummary(state, dir, callbacks.locale)
            GraphCard(state, dir, graph, callbacks.locale, 200)
            DiagnosticsDetails(state, dir, callbacks.locale)
            DirectionCard(state, dir, callbacks, full = true)
            Spacer(Modifier.height(4.dp))
        }
    }
}

@Composable
private fun BottomActions(
    state: State,
    metricsDir: Int,
    onLaunch: (Int) -> Unit,
    onStopDirection: (Int) -> Unit,
    onStopAll: () -> Unit,
    onDisconnect: () -> Unit,
    onError: (String) -> Unit,
) {
    fun labelRes(dir: Int): Int {
        val d = state.direction(dir)
        return when {
            d.phase == "Stopping" -> R.string.act_stopping
            dir == 1 && d.phase == "Testing" -> R.string.act_finish_check
            d.phase == "Preparing" -> R.string.act_cancel
            d.outgoing -> R.string.act_cancel
            dir == 1 && (d.phase == "Live" || d.phase == "Waiting") -> R.string.act_mic_mute
            dir == 2 && (d.phase == "Live" || d.phase == "Waiting") -> R.string.act_spk_pause
            dir == 1 -> if (d.purpose == 2 || d.testRequested) R.string.act_mic_check
                else if (state.speakersDirection.active && state.duplexCapable && state.routeEligible) R.string.duplex_add_mic
                else R.string.act_mic_enable
            else -> when {
                d.phase == "Paused" && (d.requested || d.purpose == 3) -> R.string.act_spk_resume
                d.requested || d.purpose == 3 -> R.string.act_spk_play
                else -> R.string.act_spk_ask_pc
            }
        }
    }
    fun perform(dir: Int) {
        val d = state.direction(dir)
        if (d.phase == "Stopping") return
        if (d.busy || d.phase == "Preparing" || d.phase == "Testing" || d.phase == "Review" || d.outgoing) {
            AudioLaunch.controller.cancelDirection(dir)
            NativeBridge.stopDirection(dir)
            return
        }
        if (dir == 1) {
            if (d.phase == "Live" || d.phase == "Waiting") onStopDirection(1) else onLaunch(1)
        } else {
            when {
                d.phase == "Live" || d.phase == "Waiting" -> onStopDirection(2)
                d.requested || d.purpose == 3 -> onLaunch(2)
                state.micDirection.active -> onError("launch.ask_pc_add")
                else -> {
                    AudioLaunch.controller.cancel()
                    NativeBridge.command(NativeBridge.REQUEST)
                }
            }
        }
    }
    val anyActive = state.micDirection.active || state.speakersDirection.active ||
        state.micDirection.outgoing || state.speakersDirection.outgoing ||
        state.micDirection.requested || state.speakersDirection.requested ||
        state.micDirection.busy || state.speakersDirection.busy
    val dirs = buildList {
        add(metricsDir)
        for (dir in listOf(1, 2)) {
            val d = state.direction(dir)
            if ((d.active || d.busy || d.outgoing || d.phase == "Review") && dir !in this) add(dir)
        }
    }
    Surface(
        color = colors.surfaceContainer,
        shape = RoundedCornerShape(22.dp),
        modifier = Modifier.fillMaxWidth().padding(top = 4.dp, bottom = 6.dp),
    ) {
        Column(
            Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            for (dir in dirs) {
                val d = state.direction(dir)
                val label = stringResource(labelRes(dir))
                val dirName = stringResource(if (dir == 1) R.string.tab_mic else R.string.tab_spk)
                val stopLike = d.busy || d.outgoing ||
                    (dir == 1 && (d.phase == "Live" || d.phase == "Waiting")) ||
                    (dir == 2 && (d.phase == "Live" || d.phase == "Waiting"))
                Button(
                    onClick = { perform(dir) },
                    enabled = d.phase != "Stopping",
                    shape = RoundedCornerShape(if (stopLike) 16.dp else 26.dp),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics {
                        contentDescription = label
                        stateDescription = dirName
                    },
                ) {
                    Text(
                        label,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Bold,
                        textAlign = TextAlign.Center,
                    )
                }
            }
            OutlinedButton(
                onClick = onStopAll,
                enabled = anyActive,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp),
            ) {
                Text(stringResource(R.string.stop_all), fontWeight = FontWeight.SemiBold)
            }
            TextButton(
                onClick = onDisconnect,
                modifier = Modifier.fillMaxWidth().heightIn(min = 40.dp),
            ) {
                Text(stringResource(R.string.finish_session), color = colors.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun SettingsDialog(
    ui: UiSettings,
    state: State,
    onUiChange: (UiSettings) -> Unit,
    onDismiss: () -> Unit,
    onStopMic: () -> Unit,
    onPauseSpeakers: () -> Unit,
    onStopAll: () -> Unit,
    onOpenHistory: () -> Unit,
    onSaveSession: () -> Unit,
    onForget: () -> Unit,
) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val scroll = rememberScrollState()
    LaunchedEffect(tab) { scroll.scrollTo(0) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.settings)) },
        text = {
            Column(
                Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Segments(
                    listOf(
                        stringResource(R.string.settings_tab_general),
                        stringResource(R.string.settings_tab_help),
                        stringResource(R.string.settings_tab_about),
                    ),
                    tab,
                ) { tab = it }
                Column(
                    Modifier.weight(1f, fill = false).verticalScroll(scroll),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    when (tab) {
                        0 -> {
                            if (state.online) {
                                val micBusy = state.micDirection.busy || state.micDirection.outgoing
                                val spkBusy = state.speakersDirection.busy || state.speakersDirection.outgoing
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    OutlinedButton(
                                        onClick = onStopMic,
                                        enabled = micBusy,
                                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    ) { Text(stringResource(R.string.act_mic_mute), fontSize = 13.sp) }
                                    OutlinedButton(
                                        onClick = onPauseSpeakers,
                                        enabled = spkBusy,
                                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    ) { Text(stringResource(R.string.act_spk_pause), fontSize = 13.sp) }
                                }
                                OutlinedButton(
                                    onClick = onStopAll,
                                    enabled = micBusy || spkBusy,
                                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                                ) { Text(stringResource(R.string.stop_all)) }
                            }
                            Text(stringResource(R.string.theme))
                            Segments(
                                listOf(
                                    stringResource(R.string.theme_system),
                                    stringResource(R.string.theme_light),
                                    stringResource(R.string.theme_dark),
                                ),
                                ui.theme,
                            ) { onUiChange(ui.copy(theme = it)) }
                            Text(stringResource(R.string.language))
                            Segments(
                                listOf(
                                    stringResource(R.string.lang_system),
                                    stringResource(R.string.lang_ru),
                                    stringResource(R.string.lang_en),
                                ),
                                when (ui.language) { "ru" -> 1; "en" -> 2; else -> 0 },
                            ) { onUiChange(ui.copy(language = listOf("system", "ru", "en")[it])) }
                            Text(stringResource(R.string.layout))
                            Segments(
                                listOf(
                                    stringResource(R.string.layout_standard),
                                    stringResource(R.string.layout_compact),
                                    stringResource(R.string.layout_diagnostics),
                                ),
                                when (ui.layout) { "compact" -> 1; "diagnostics" -> 2; else -> 0 },
                            ) { onUiChange(ui.copy(layout = listOf("standard", "compact", "diagnostics")[it])) }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedButton(
                                    onClick = onSaveSession,
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                ) { Text(stringResource(R.string.history_save), fontSize = 12.sp) }
                                OutlinedButton(
                                    onClick = onOpenHistory,
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                ) { Text(stringResource(R.string.history_open), fontSize = 12.sp) }
                            }
                            Text(stringResource(R.string.settings_usb_note), color = colors.onSurfaceVariant)
                            if (state.trusted) {
                                OutlinedButton(
                                    onClick = onForget,
                                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                                ) { Text(stringResource(R.string.forget_computer)) }
                            }
                        }
                        1 -> SettingsHelpTab()
                        else -> SettingsAboutTab()
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(stringResource(R.string.done))
            }
        },
    )
}

@Composable
private fun SettingsInfoCard(titleRes: Int, bodyRes: Int) {
    Surface(
        shape = RoundedCornerShape(20.dp),
        color = colors.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                stringResource(titleRes),
                fontWeight = FontWeight.SemiBold,
                fontSize = 15.sp,
            )
            Text(
                stringResource(bodyRes),
                fontSize = 13.sp,
                lineHeight = 19.sp,
            )
        }
    }
}

@Composable
private fun SettingsHelpTab() {
    SettingsInfoCard(R.string.help_usage_title, R.string.help_usage)
    Text(
        stringResource(R.string.help_problems_title),
        fontWeight = FontWeight.SemiBold,
        fontSize = 15.sp,
        modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
    )
    SettingsInfoCard(R.string.help_problem_connect_title, R.string.help_problem_connect)
    SettingsInfoCard(R.string.help_problem_vpn_title, R.string.help_problem_vpn)
    SettingsInfoCard(R.string.help_problem_audio_title, R.string.help_problem_audio)
    SettingsInfoCard(R.string.help_problem_tether_title, R.string.help_problem_tether)
    Text(
        stringResource(R.string.help_offline_note),
        color = colors.onSurfaceVariant,
        fontSize = 12.sp,
        modifier = Modifier.padding(horizontal = 4.dp),
    )
}

@Composable
private fun rememberPackageVersion(): String {
    val context = LocalContext.current
    return remember(context) {
        @Suppress("DEPRECATION")
        runCatching {
            context.packageManager.getPackageInfo(context.packageName, 0).versionName
        }.getOrNull()?.takeIf { it.isNotBlank() } ?: "0.1.0"
    }
}

@Composable
private fun SettingsAboutTab() {
    val uriHandler = LocalUriHandler.current
    val version = rememberPackageVersion()
    Surface(
        shape = RoundedCornerShape(22.dp),
        color = colors.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Surface(
                    shape = RoundedCornerShape(18.dp),
                    color = Color(0xFF020526),
                    modifier = Modifier.size(64.dp),
                ) {
                    Image(
                        painterResource(R.drawable.ic_mark),
                        stringResource(R.string.cd_logo),
                        Modifier.fillMaxSize().padding(11.dp),
                    )
                }
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        stringResource(R.string.app_name),
                        fontSize = 22.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        stringResource(R.string.about_version, version),
                        color = colors.onSurfaceVariant,
                        fontSize = 13.sp,
                    )
                }
            }
            Text(
                stringResource(R.string.about_desc),
                fontSize = 13.sp,
                lineHeight = 19.sp,
            )
        }
    }
    SettingsInfoCard(R.string.about_components_title, R.string.about_components)
    Surface(
        shape = RoundedCornerShape(20.dp),
        color = colors.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
            Text(
                stringResource(R.string.about_author_title),
                fontWeight = FontWeight.SemiBold,
                fontSize = 15.sp,
            )
            Text("leocallidus", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            Text(
                "https://github.com/leocallidus",
                color = colors.primary,
                fontSize = 13.sp,
                modifier = Modifier.clickable {
                    runCatching { uriHandler.openUri("https://github.com/leocallidus") }
                },
            )
            Text(
                stringResource(R.string.about_created),
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
            )
        }
    }
}

@Composable
private fun Segments(
    names: List<String>,
    selected: Int,
    enabled: Boolean = true,
    onSelect: (Int) -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().background(colors.surfaceContainerHigh, RoundedCornerShape(26.dp)).padding(4.dp)
    ) {
        names.forEachIndexed { index, name ->
            val chosen = index == selected
            Surface(
                onClick = { onSelect(index) },
                enabled = enabled,
                shape = RoundedCornerShape(22.dp),
                color = if (chosen) colors.primary else Color.Transparent,
                contentColor = if (chosen) colors.onPrimary else colors.onSurface,
                modifier = Modifier.weight(1f).heightIn(min = 48.dp).semantics {
                    this.selected = chosen
                    contentDescription = name
                },
            ) {
                Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 2.dp)) {
                    Text(
                        name,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 13.sp,
                        lineHeight = 15.sp,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun ConnectionGraphic(usb: Boolean) {
    val accent = colors.primary
    Canvas(Modifier.fillMaxWidth().height(70.dp)) {
        val h = size.height
        val w = size.width
        val bold = Stroke(width = 2.6.dp.toPx(), cap = StrokeCap.Round)
        drawRoundRect(accent, Offset(0f, h * 0.1f), Size(h * 0.44f, h * 0.8f), androidx.compose.ui.geometry.CornerRadius(h * 0.1f), style = bold)
        drawCircle(accent, h * 0.025f, Offset(h * 0.22f, h * 0.81f))
        drawRoundRect(accent, Offset(w - h * 1.05f, h * 0.15f), Size(h * 1.05f, h * 0.64f), androidx.compose.ui.geometry.CornerRadius(h * 0.08f), style = bold)
        drawLine(accent, Offset(w - h * 0.74f, h * 0.90f), Offset(w - h * 0.34f, h * 0.90f), bold.width, StrokeCap.Round)
        val start = h * 0.68f
        val width = w - h * 1.95f
        if (width > 0) repeat(21) { i ->
            val x = start + i * width / 20
            val v = h * (0.01f + 0.29f * abs(sin(i * 0.77f)) * sin(i * 0.157f))
            drawLine(accent, Offset(x, h / 2 - v), Offset(x, h / 2 + v), if (usb) bold.width else bold.width * 0.72f, StrokeCap.Round)
        }
    }
}

@Suppress("DEPRECATION")
@Composable
private fun Discovery(found: (String) -> Unit, failed: () -> Unit) {
    val nsd = LocalContext.current.getSystemService(NsdManager::class.java)
    val main = rememberCoroutineScope()
    LaunchedEffect(Unit) { delay(5000); failed() }
    DisposableEffect(nsd) {
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(type: String) {}
            override fun onDiscoveryStopped(type: String) {}
            override fun onStartDiscoveryFailed(type: String, error: Int) { main.launch { failed() } }
            override fun onStopDiscoveryFailed(type: String, error: Int) {}
            override fun onServiceLost(service: NsdServiceInfo) {}
            override fun onServiceFound(service: NsdServiceInfo) {
                nsd.resolveService(service, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo, error: Int) {}
                    override fun onServiceResolved(info: NsdServiceInfo) {
                        val host = info.host as? Inet4Address ?: return
                        val address = host.hostAddress ?: return
                        main.launch { found(address + ":" + info.port) }
                    }
                })
            }
        }
        runCatching {
            nsd.discoverServices("_briskmic._udp.", NsdManager.PROTOCOL_DNS_SD, listener)
        }.onFailure { failed() }
        onDispose { runCatching { nsd.stopServiceDiscovery(listener) } }
    }
}

@Composable
private fun HistoryScreen(
    hist: HistoryUiState,
    state: State,
    langCode: Int,
    onClose: () -> Unit,
    onSavePreview: () -> Unit,
    onPreviewSave: () -> Unit,
    onPreviewCancel: () -> Unit,
    onRefresh: () -> Unit,
    onSelect: (String) -> Unit,
    onReplace: (Int, String) -> Unit,
    onCancelReplace: () -> Unit,
    onSwap: () -> Unit,
    onCompare: () -> Unit,
    onBoundary: (Int) -> Unit,
    onDirection: (String) -> Unit,
    onDetail: (String) -> Unit,
    onDeleteOne: (HistoryIndexItem) -> Unit,
    onDeleteAll: () -> Unit,
    onCancelDelete: () -> Unit,
    onConfirmDelete: () -> Unit,
    onFilterT: (Int) -> Unit,
    onFilterD: (Int) -> Unit,
    onBackCompare: () -> Unit,
    onStop: (Int) -> Unit,
    onStopAll: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    Column(Modifier.fillMaxSize().padding(horizontal = 14.dp)) {
        Surface(
            shape = RoundedCornerShape(24.dp),
            color = colors.surfaceContainer,
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 6.dp),
        ) {
            Row(
                Modifier.padding(start = 16.dp, end = 8.dp, top = 10.dp, bottom = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        stringResource(R.string.history_title),
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        stringResource(R.string.history_privacy_note),
                        color = colors.onSurfaceVariant,
                        fontSize = 11.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                TextButton(
                    onClick = onClose,
                    modifier = Modifier.heightIn(min = 44.dp),
                ) { Text(stringResource(R.string.history_close), fontWeight = FontWeight.Medium) }
            }
        }
        QuickStopRow(state, onStop, onStopAll)
        if (hist.notice.isNotBlank()) {
            Text(
                noticeString(hist.notice),
                color = colors.primary,
                fontSize = 13.sp,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
            )
        }
        if (hist.error.isNotBlank()) {
            Text(
                noticeString(hist.error),
                color = colors.error,
                fontSize = 13.sp,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
            )
        }
        Box(Modifier.fillMaxWidth().weight(1f).padding(top = 4.dp)) {
            when {
                hist.previewOpen -> SavePreviewContent(hist, langCode, onPreviewSave, onPreviewCancel)
                hist.compareOpen -> CompareContent(
                    hist = hist,
                    langCode = langCode,
                    onBoundary = onBoundary,
                    onDirection = onDirection,
                    onSwap = onSwap,
                    onBack = onBackCompare,
                )
                else -> HistoryListContent(
                    hist = hist,
                    langCode = langCode,
                    onSavePreview = onSavePreview,
                    onRefresh = onRefresh,
                    onSelect = onSelect,
                    onReplace = onReplace,
                    onCancelReplace = onCancelReplace,
                    onSwap = onSwap,
                    onCompare = onCompare,
                    onDetail = onDetail,
                    onDeleteOne = onDeleteOne,
                    onDeleteAll = onDeleteAll,
                    onFilterT = onFilterT,
                    onFilterD = onFilterD,
                )
            }
        }
    }
}

@Composable
private fun HistoryListContent(
    hist: HistoryUiState,
    langCode: Int,
    onSavePreview: () -> Unit,
    onRefresh: () -> Unit,
    onSelect: (String) -> Unit,
    onReplace: (Int, String) -> Unit,
    onCancelReplace: () -> Unit,
    onSwap: () -> Unit,
    onCompare: () -> Unit,
    onDetail: (String) -> Unit,
    onDeleteOne: (HistoryIndexItem) -> Unit,
    onDeleteAll: () -> Unit,
    onFilterT: (Int) -> Unit,
    onFilterD: (Int) -> Unit,
) {
    val locale = Locale.forLanguageTag(if (langCode == 1) "en" else "ru")
    Column(Modifier.fillMaxSize()) {
        Surface(
            shape = RoundedCornerShape(20.dp),
            color = colors.surfaceContainer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    stringResource(R.string.history_filter_transport),
                    color = colors.onSurfaceVariant,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Medium,
                )
                FilterRow(
                    options = listOf(
                        stringResource(R.string.history_all),
                        stringResource(R.string.transport_wifi_lan),
                        stringResource(R.string.transport_usb_network),
                        stringResource(R.string.transport_usb_adb),
                    ),
                    selected = hist.filterT,
                    onSelect = onFilterT,
                )
                Text(
                    stringResource(R.string.history_filter_direction),
                    color = colors.onSurfaceVariant,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Medium,
                )
                FilterRow(
                    options = listOf(
                        stringResource(R.string.history_all),
                        stringResource(R.string.tab_mic),
                        stringResource(R.string.tab_spk),
                    ),
                    selected = hist.filterD,
                    onSelect = onFilterD,
                )
                Row(
                    Modifier.fillMaxWidth().padding(top = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        stringResource(R.string.history_shown_total, hist.entries.size, hist.total),
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                        modifier = Modifier.weight(1f),
                    )
                    if (hist.total > 0) {
                        CompactActionButton(
                            text = stringResource(R.string.history_delete_all),
                            onClick = onDeleteAll,
                            danger = true,
                        )
                    }
                }
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(top = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CompactActionButton(
                text = stringResource(R.string.history_save),
                onClick = onSavePreview,
                primary = true,
                modifier = Modifier.weight(1f),
            )
            CompactActionButton(
                text = stringResource(R.string.history_refresh),
                onClick = onRefresh,
            )
        }
        Surface(
            shape = RoundedCornerShape(18.dp),
            color = if (hist.selected.isEmpty()) colors.surfaceContainer
            else colors.primaryContainer,
            contentColor = if (hist.selected.isEmpty()) colors.onSurface
            else colors.onPrimaryContainer,
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            if (hist.selected.isEmpty()) stringResource(R.string.history_select_hint)
                            else stringResource(R.string.history_selected_count, hist.selected.size),
                            fontWeight = if (hist.selected.isEmpty()) FontWeight.Normal
                            else FontWeight.SemiBold,
                            fontSize = 13.sp,
                        )
                        if (hist.selected.size == 1) {
                            Text(
                                stringResource(R.string.history_select_hint),
                                fontSize = 11.sp,
                                color = if (hist.selected.isEmpty()) colors.onSurfaceVariant
                                else colors.onPrimaryContainer.copy(alpha = 0.78f),
                            )
                        }
                    }
                    if (hist.selected.size == 2) {
                        CompactActionButton(
                            text = stringResource(R.string.compare_swap_label),
                            onClick = onSwap,
                        )
                    }
                }
                Button(
                    onClick = onCompare,
                    enabled = hist.selected.size == 2,
                    shape = RoundedCornerShape(14.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp),
                ) {
                    Text(
                        stringResource(R.string.history_compare),
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                    )
                }
            }
        }
        if (hist.entries.isEmpty() && hist.total == 0) {
            Surface(
                shape = RoundedCornerShape(22.dp),
                color = colors.surfaceContainer,
                modifier = Modifier.fillMaxWidth().padding(top = 10.dp),
            ) {
                Column(
                    Modifier.padding(horizontal = 20.dp, vertical = 28.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        stringResource(R.string.history_empty),
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 16.sp,
                    )
                    Text(
                        stringResource(R.string.history_privacy_note),
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        } else {
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState())
                    .padding(top = 10.dp, bottom = 16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                for (entry in hist.entries) {
                    val pos = hist.selected.indexOf(entry.id)
                    val label = when (pos) {
                        0 -> "A"
                        1 -> "B"
                        else -> null
                    }
                    val transportText = when (entry.transport) {
                        1 -> stringResource(R.string.transport_usb_adb)
                        2 -> stringResource(R.string.transport_wifi_lan)
                        3 -> stringResource(R.string.transport_usb_network)
                        else -> stringResource(R.string.history_unknown)
                    }
                    val micLabel = stringResource(R.string.tab_mic)
                    val spkLabel = stringResource(R.string.tab_spk)
                    val dirLabels = entry.directions.map {
                        when (it) {
                            "Mic" -> micLabel
                            "Speakers" -> spkLabel
                            else -> it
                        }
                    }
                    Surface(
                        shape = RoundedCornerShape(20.dp),
                        color = if (label != null) colors.primaryContainer else colors.surfaceContainer,
                        contentColor = if (label != null) colors.onPrimaryContainer else colors.onSurface,
                        border = if (label != null) BorderStroke(1.dp, colors.primary) else null,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            Modifier.padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                if (label != null) {
                                    HistoryPill(label, emphasized = true)
                                }
                                Text(
                                    formatLocalDateTime(entry.savedAtUtc),
                                    fontWeight = FontWeight.SemiBold,
                                    fontSize = 15.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                                if (!entry.complete) {
                                    HistoryPill(stringResource(R.string.history_incomplete), alert = true)
                                }
                            }
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                modifier = Modifier.horizontalScroll(rememberScrollState()),
                            ) {
                                HistoryPill(transportText)
                                for (dir in dirLabels) {
                                    HistoryPill(dir)
                                }
                            }
                            Text(
                                "${stringResource(R.string.history_active)}: " +
                                    stringResource(
                                        R.string.unit_seconds,
                                        fmtNumber(locale, entry.activeUs / 1_000_000f, 1),
                                    ),
                                color = colors.onSurfaceVariant,
                                fontSize = 12.sp,
                            )
                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                val isSelected = label != null
                                CompactActionButton(
                                    text = stringResource(
                                        if (isSelected) R.string.history_unselect
                                        else R.string.history_select,
                                    ),
                                    onClick = { onSelect(entry.id) },
                                    modifier = Modifier.weight(1f),
                                    primary = !isSelected,
                                )
                                CompactActionButton(
                                    text = stringResource(R.string.history_details),
                                    onClick = { onDetail(entry.id) },
                                    modifier = Modifier.weight(1f),
                                )
                                CompactActionButton(
                                    text = stringResource(R.string.history_delete_one),
                                    onClick = { onDeleteOne(entry) },
                                    modifier = Modifier.weight(1f),
                                    danger = true,
                                )
                            }
                            if (hist.detailId == entry.id) {
                                Box(
                                    Modifier.fillMaxWidth().height(1.dp)
                                        .background(colors.onSurface.copy(alpha = 0.12f))
                                )
                                val raw = hist.detailJson
                                val root = raw?.let { runCatching { JSONObject(it) }.getOrNull() }
                                if (root == null || root.has("error") || !root.optBoolean("ok", false)) {
                                    Text(
                                        stringResource(R.string.history_unavailable),
                                        color = colors.error,
                                        fontSize = 13.sp,
                                    )
                                } else {
                                    val session = root.optJSONObject("session")
                                    if (session != null) {
                                        SessionSummaryView(session, langCode, compact = true)
                                    }
                                }
                            }
                        }
                    }
                }
                if (hist.entries.isEmpty()) {
                    Surface(
                        shape = RoundedCornerShape(18.dp),
                        color = colors.surfaceContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            stringResource(R.string.history_filter_empty),
                            color = colors.onSurfaceVariant,
                            fontSize = 13.sp,
                            modifier = Modifier.padding(16.dp),
                        )
                    }
                }
                hist.replacePrompt?.let { third ->
                    Surface(
                        shape = RoundedCornerShape(18.dp),
                        color = colors.surfaceContainerHigh,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(
                                stringResource(R.string.history_replace_prompt),
                                fontWeight = FontWeight.Medium,
                                fontSize = 13.sp,
                            )
                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                CompactActionButton(
                                    text = stringResource(R.string.history_replace_a),
                                    onClick = { onReplace(0, third) },
                                    modifier = Modifier.weight(1f),
                                )
                                CompactActionButton(
                                    text = stringResource(R.string.history_replace_b),
                                    onClick = { onReplace(1, third) },
                                    modifier = Modifier.weight(1f),
                                )
                                CompactActionButton(
                                    text = stringResource(R.string.cancel),
                                    onClick = onCancelReplace,
                                    modifier = Modifier.weight(1f),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun FilterRow(options: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        options.forEachIndexed { i, label ->
            FilterChip(
                selected = i == selected,
                onClick = { onSelect(i) },
                label = {
                    Text(
                        label,
                        fontSize = 12.sp,
                        maxLines = 1,
                        fontWeight = if (i == selected) FontWeight.SemiBold else FontWeight.Normal,
                    )
                },
                shape = RoundedCornerShape(10.dp),
                colors = FilterChipDefaults.filterChipColors(
                    containerColor = colors.surfaceContainerHigh,
                    labelColor = colors.onSurfaceVariant,
                    selectedContainerColor = colors.primaryContainer,
                    selectedLabelColor = colors.onPrimaryContainer,
                ),
                modifier = Modifier.heightIn(min = 40.dp)
                    .semantics { this.selected = i == selected },
            )
        }
    }
}

@Composable
private fun SavePreviewContent(
    hist: HistoryUiState,
    langCode: Int,
    onSave: () -> Unit,
    onCancel: () -> Unit,
) {
    val raw = hist.previewSessionJson
    val session = raw?.let { runCatching { JSONObject(it) }.getOrNull() }
    Column(Modifier.fillMaxSize()) {
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Surface(
                shape = RoundedCornerShape(18.dp),
                color = colors.surfaceContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        stringResource(R.string.history_preview_title),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        stringResource(R.string.history_preview_note),
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                    )
                    Text(
                        stringResource(R.string.history_privacy_note),
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                    )
                }
            }
            if (session != null) {
                SessionSummaryView(session, langCode, compact = false)
            } else {
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = colors.surfaceContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        stringResource(R.string.history_unavailable),
                        color = colors.error,
                        modifier = Modifier.padding(14.dp),
                    )
                }
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CompactActionButton(
                text = stringResource(
                    if (hist.previewUpdate) R.string.history_update
                    else R.string.history_save_confirm,
                ),
                onClick = onSave,
                primary = true,
                modifier = Modifier.weight(1f),
            )
            CompactActionButton(
                text = stringResource(R.string.cancel),
                onClick = onCancel,
            )
        }
    }
}

@Composable
private fun SummaryRow(label: String, value: String) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
        Text(
            label,
            color = colors.onSurfaceVariant,
            fontSize = 12.sp,
            modifier = Modifier.weight(0.46f),
        )
        Text(
            value,
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            textAlign = TextAlign.End,
            modifier = Modifier.weight(0.54f),
        )
    }
}

@Composable
private fun SummaryMetric(
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    sub: String? = null,
) {
    Column(modifier.padding(vertical = 2.dp)) {
        Text(
            label,
            color = colors.onSurfaceVariant,
            fontSize = 11.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(value, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1)
        if (sub != null) {
            Text(sub, color = colors.onSurfaceVariant, fontSize = 10.sp, maxLines = 1)
        }
    }
}

@Composable
private fun SessionSummaryView(session: JSONObject, langCode: Int, compact: Boolean) {
    val locale = Locale.forLanguageTag(if (langCode == 1) "en" else "ru")
    val payload = session.optJSONObject("payload") ?: return
    val cond = payload.optJSONObject("conditions")
    Column(
        Modifier.fillMaxWidth().padding(vertical = 2.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (cond != null) {
            val transport = when (cond.optString("transport", "")) {
                "wifi_lan" -> stringResource(R.string.transport_wifi_lan)
                "usb_adb" -> stringResource(R.string.transport_usb_adb)
                "usb_network" -> stringResource(R.string.transport_usb_network)
                else -> stringResource(R.string.history_unknown)
            }
            val capture = when (cond.optString("capture", "")) {
                "current_slice" -> stringResource(R.string.capture_slice)
                "completed" -> stringResource(R.string.capture_completed)
                "interrupted" -> stringResource(R.string.capture_interrupted)
                else -> stringResource(R.string.history_unknown)
            }
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = colors.surfaceContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        stringResource(R.string.history_conditions),
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 13.sp,
                    )
                    SummaryRow(stringResource(R.string.cond_transport), transport)
                    SummaryRow(stringResource(R.string.cond_capture), capture)
                    SummaryRow(
                        stringResource(R.string.cond_duplex),
                        if (cond.optBoolean("duplex", false)) stringResource(R.string.yes)
                        else stringResource(R.string.no),
                    )
                    SummaryRow(
                        stringResource(R.string.cond_app_version),
                        cond.optString("app_version", "—"),
                    )
                    SummaryRow(
                        stringResource(R.string.cond_os),
                        cond.optString("os_family", "unknown"),
                    )
                }
            }
        }
        for ((name, res) in listOf("mic" to R.string.tab_mic, "speakers" to R.string.tab_spk)) {
            val d = payload.optJSONObject(name) ?: continue
            val s = d.optJSONObject("summary") ?: continue
            val active = s.optLong("active_us", 0) / 1_000_000f
            val expected = s.optLong("expected", 0)
            val missing = s.optLong("missing", 0)
            val lossPct = if (expected > 0) 100.0 * missing / expected else null
            val app = s.optJSONObject("app")
            val p50 = if (app != null && !app.isNull("p50_us")) app.optLong("p50_us") / 1000f else null
            val p95 = if (app != null && !app.isNull("p95_us")) app.optLong("p95_us") / 1000f else null
            val rttN = s.optLong("rtt_n", 0)
            val rtt = if (rttN > 0) s.optLong("rtt_sum_us", 0) / rttN / 1000f else null
            val jitter = if (s.isNull("jitter_p95_us")) null else s.optLong("jitter_p95_us") / 1000f
            val fill = if (s.isNull("fill_us")) null else (s.optLong("fill_us") / 1000f).roundToInt()
            val target = if (s.isNull("target_us")) null else (s.optLong("target_us") / 1000f).roundToInt()
            val incomplete = !d.isNull("incomplete_reason") || !s.optBoolean("final_stream", true)
            val activeText = stringResource(
                R.string.unit_seconds,
                fmtNumber(locale, active, 1),
            )
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = colors.surfaceContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            stringResource(res),
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                            modifier = Modifier.weight(1f),
                        )
                        if (incomplete) {
                            HistoryPill(stringResource(R.string.history_incomplete), alert = true)
                        }
                    }
                    Text(
                        "${stringResource(R.string.history_active)}: $activeText",
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                    )
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        SummaryMetric(
                            label = "p50",
                            value = p50?.let { "≈ ${msText(it, locale)}" } ?: "—",
                            modifier = Modifier.weight(1f),
                        )
                        SummaryMetric(
                            label = "p95",
                            value = p95?.let { msText(it, locale) } ?: "—",
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        SummaryMetric(
                            label = stringResource(R.string.history_loss),
                            value = lossPct?.let { fmtNumber(locale, it.toFloat(), 2) + " %" } ?: "—",
                            sub = "$missing / $expected",
                            modifier = Modifier.weight(1f),
                        )
                        SummaryMetric(
                            label = stringResource(R.string.history_buffer),
                            value = if (fill != null && target != null) {
                                stringResource(R.string.unit_ms_buf, fill, target)
                            } else "—",
                            modifier = Modifier.weight(1f),
                        )
                    }
                    if (!compact) {
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            SummaryMetric(
                                label = stringResource(R.string.history_rtt),
                                value = rtt?.let { msText(it, locale) } ?: "—",
                                modifier = Modifier.weight(1f),
                            )
                            SummaryMetric(
                                label = stringResource(R.string.history_jitter),
                                value = jitter?.let { msText(it, locale) } ?: "—",
                                modifier = Modifier.weight(1f),
                            )
                        }
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            SummaryMetric(
                                label = stringResource(R.string.history_underruns),
                                value = s.optLong("underruns", 0).toString(),
                                modifier = Modifier.weight(1f),
                            )
                            SummaryMetric(
                                label = stringResource(R.string.history_overruns),
                                value = s.optLong("overruns", 0).toString(),
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun CompareContent(
    hist: HistoryUiState,
    langCode: Int,
    onBoundary: (Int) -> Unit,
    onDirection: (String) -> Unit,
    onSwap: () -> Unit,
    onBack: () -> Unit,
) {
    val root = hist.compareJson?.let { runCatching { JSONObject(it) }.getOrNull() }
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Surface(
            shape = RoundedCornerShape(18.dp),
            color = colors.surfaceContainer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        stringResource(R.string.compare_title),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f),
                    )
                    CompactActionButton(
                        text = stringResource(R.string.history_back),
                        onClick = onBack,
                    )
                }
                CompactActionButton(
                    text = stringResource(R.string.compare_swap_label),
                    onClick = onSwap,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
        if (root == null) {
            Text(noticeString(hist.error.ifBlank { "history_unavailable" }), color = colors.error)
            return@Column
        }
        val conditions = root.optJSONArray("conditions") ?: JSONArray()
        if (conditions.length() > 0) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = colors.surfaceContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        stringResource(R.string.compare_conditions),
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 13.sp,
                    )
                    for (i in 0 until conditions.length()) {
                        val c = conditions.optJSONObject(i) ?: continue
                        SummaryRow(
                            c.optString("label"),
                            "A: ${c.optString("a")} · B: ${c.optString("b")}",
                        )
                    }
                }
            }
        }
        val dirs = root.optJSONArray("directions") ?: JSONArray()
        if (dirs.length() == 0) {
            Text(stringResource(R.string.compare_direction), color = colors.error)
            return@Column
        }
        if (dirs.length() > 1) {
            val labels = mutableListOf<String>()
            val codes = mutableListOf<String>()
            for (i in 0 until dirs.length()) {
                val d = dirs.optJSONObject(i) ?: continue
                val code = d.optString("direction")
                codes.add(code)
                labels.add(
                    stringResource(
                        when (code) {
                            "mic" -> R.string.tab_mic
                            else -> R.string.tab_spk
                        }
                    )
                )
            }
            val current = codes.indexOf(hist.compareDir).let { if (it >= 0) it else 0 }
            Segments(labels, current) { onDirection(codes[it]) }
        }
        val chosen = (0 until dirs.length()).mapNotNull { dirs.optJSONObject(it) }
            .firstOrNull { it.optString("direction") == hist.compareDir }
            ?: dirs.optJSONObject(0)
        if (chosen == null) return@Column
        val boundaries = chosen.optJSONArray("available_boundaries") ?: JSONArray()
        if (boundaries.length() > 1) {
            val options = mutableListOf<Pair<Int, String>>()
            for (i in 0 until boundaries.length()) {
                val b = boundaries.optInt(i)
                if (b == 2) options.add(2 to stringResource(R.string.compare_between_apps))
                if (b == 1) options.add(1 to stringResource(R.string.compare_full_path))
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((code, label) in options) {
                    val selected = hist.compareBoundary == code
                    FilterChip(
                        selected = selected,
                        onClick = { onBoundary(code) },
                        label = { Text(label, fontSize = 12.sp, maxLines = 1) },
                        shape = RoundedCornerShape(10.dp),
                        colors = FilterChipDefaults.filterChipColors(
                            containerColor = colors.surfaceContainer,
                            selectedContainerColor = colors.primaryContainer,
                            selectedLabelColor = colors.onPrimaryContainer,
                        ),
                        modifier = Modifier.heightIn(min = 40.dp),
                    )
                }
            }
        }
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = colors.surfaceContainer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                SummaryRow(
                    stringResource(R.string.compare_details_boundary),
                    "A — ${chosen.optString("boundary_a")} · B — ${chosen.optString("boundary_b")}",
                )
                if (chosen.isNull("boundary")) {
                    Text(stringResource(R.string.compare_boundary), color = colors.error, fontSize = 12.sp)
                }
                Text(chosen.optString("sentence"), fontWeight = FontWeight.Medium, fontSize = 13.sp)
            }
        }
        val rows = chosen.optJSONArray("rows") ?: JSONArray()
        for (i in 0 until rows.length()) {
            val r = rows.optJSONObject(i) ?: continue
            val label = r.optString("label")
            val a = r.optString("a")
            val b = r.optString("b")
            val delta = r.optString("delta")
            val reason = if (r.isNull("reason")) null else r.optString("reason")
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = colors.surfaceContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            label,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 13.sp,
                            modifier = Modifier.weight(1f),
                        )
                        if (reason != null) {
                            HistoryPill("—", alert = true)
                        } else {
                            HistoryPill("${stringResource(R.string.compare_delta)}: $delta", emphasized = true)
                        }
                    }
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SummaryMetric(
                            label = stringResource(R.string.compare_a),
                            value = a,
                            modifier = Modifier.weight(1f),
                        )
                        SummaryMetric(
                            label = stringResource(R.string.compare_b),
                            value = b,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    if (reason != null) {
                        Text(reason, fontSize = 12.sp, color = colors.error)
                    }
                }
            }
        }
        if (!chosen.optBoolean("complete_a", true) || !chosen.optBoolean("complete_b", true)) {
            Text(stringResource(R.string.history_incomplete), color = colors.error, fontSize = 13.sp)
        }
        Surface(
            shape = RoundedCornerShape(14.dp),
            color = colors.surfaceContainerHigh,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    stringResource(R.string.compare_winner_note),
                    color = colors.onSurfaceVariant,
                    fontSize = 12.sp,
                )
                val notes = root.optJSONArray("notes") ?: JSONArray()
                for (i in 0 until notes.length()) {
                    Text(
                        notes.optString(i),
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                    )
                }
            }
        }
    }
}
