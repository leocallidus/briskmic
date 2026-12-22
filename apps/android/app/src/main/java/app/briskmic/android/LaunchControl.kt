package app.briskmic.android

/** Pure Kotlin authority for Android start consent: no Android imports, fully testable on the JVM. */
const val BRIDGE_SCHEMA = 3

/** Intent contract between the Activity-side launcher and the foreground service. */
object ConsentExtras {
    const val ACTION_START = "start"
    const val ACTION_STOP = "stop"
    const val ACTION_DISCONNECT = "disconnect"
    const val ACTION_REFRESH = "refresh"
    const val ATTEMPT = "attempt"
    const val SESSION = "session"
    const val EPOCH = "epoch"
    const val MODE = "mode"
    const val PURPOSE = "purpose"
    const val EXPIRES = "expires"
    const val PROFILE_ID = "profile_id"
    const val ATTEMPT_GENERATION = "attempt_generation"
    const val TRANSPORT = "transport"

    /**
     * Parses every field that binds a service start to the consent token.
     * Missing or malformed fields reject the intent instead of silently
     * falling back to defaults, otherwise fieldsMatch() can disagree with the
     * Activity and the service exits before calling startForeground().
     */
    fun parseToken(
        attempt: Long,
        session: Long,
        epoch: Long,
        mode: Int,
        purpose: Int,
        expiresAtMs: Long,
        profileId: String?,
        attemptGeneration: Long,
        transport: Int,
    ): ConsentToken? {
        if (attempt <= 0L || session <= 0L || epoch < 0L || expiresAtMs <= 0L) return null
        if (mode != 1 && mode != 2) return null
        if (purpose !in 1..3) return null
        if (profileId == null) return null
        if (attemptGeneration < 0L) return null
        if (transport !in 1..3) return null
        return ConsentToken(
            attempt = attempt,
            session = session,
            epoch = epoch,
            mode = mode,
            purpose = purpose,
            expiresAtMs = expiresAtMs,
            profileId = profileId,
            attemptGeneration = attemptGeneration,
            transport = transport,
        )
    }
}

object AudioPermissions {
    const val RECORD_AUDIO = "android.permission.RECORD_AUDIO"
    const val POST_NOTIFICATIONS = "android.permission.POST_NOTIFICATIONS"
}

data class DirectionView(
    val mode: Int,
    val online: Boolean,
    val active: Boolean,
    val busy: Boolean,
    val phase: String,
    val requested: Boolean,
    val outgoing: Boolean,
    val testRequested: Boolean,
    val purpose: Int,
    val stream: Long,
    val noticeCode: String = "",
)

data class SessionView(
    val online: Boolean,
    val trusted: Boolean,
    val session: Long,
    val consentEpoch: Long,
    val mode: Int,
    val purpose: Int,
    val active: Boolean,
    val requested: Boolean,
    val phase: String,
    val generation: Long = 0,
    val mic: DirectionView? = null,
    val speakers: DirectionView? = null,
    val duplexCapable: Boolean = false,
    val routeEligible: Boolean = false,
    val pendingIntent: Int = 0,
    val schema: Int = BRIDGE_SCHEMA,
    val profileId: String = "",
    val attemptGeneration: Long = 0,
    val transport: Int = 2,
)

data class ConsentToken(
    val attempt: Long,
    val session: Long,
    val epoch: Long,
    val mode: Int,
    val purpose: Int,
    val expiresAtMs: Long,
    val profileId: String = "",
    val attemptGeneration: Long = 0,
    val transport: Int = 2,
)

interface EngineView {
    fun view(): SessionView
}

interface PermissionChecker {
    fun granted(permission: String): Boolean
}

interface ServiceLauncher {
    fun start(token: ConsentToken): Boolean
}

sealed interface LaunchResult {
    data class RequestPermissions(val attempt: Long, val permissions: List<String>) : LaunchResult
    data class Started(val attempt: Long) : LaunchResult
    data class Rejected(val reason: String) : LaunchResult
    data object Idle : LaunchResult
}

/**
 * Process-wide one-shot consent table shared by Activity and Service.
 * Tokens are addressed by direction; issuing or revoking one direction never
 * invalidates a token for the other direction.
 */
class ConsentRegistry {
    private data class Entry(var token: ConsentToken, var claimed: Boolean)
    private val entries = mutableMapOf<Int, Entry>()

    @Synchronized
    fun issue(token: ConsentToken) {
        entries[token.mode] = Entry(token, false)
    }

    @Synchronized
    fun pending(): ConsentToken? = entries.values.firstOrNull()?.token

    @Synchronized
    fun pending(direction: Int): ConsentToken? = entries[direction]?.token

    @Synchronized
    fun isValid(token: ConsentToken, nowMs: Long): Boolean {
        val e = entries[token.mode] ?: return false
        return e.token == token && !e.claimed && nowMs <= token.expiresAtMs
    }

    @Synchronized
    fun claim(token: ConsentToken, nowMs: Long): Boolean {
        if (!isValid(token, nowMs)) return false
        entries[token.mode]!!.claimed = true
        return true
    }

    @Synchronized
    fun isClaimed(token: ConsentToken): Boolean {
        val e = entries[token.mode] ?: return false
        return e.token == token && e.claimed
    }

    @Synchronized
    fun consume(token: ConsentToken) {
        if (entries[token.mode]?.token == token) entries.remove(token.mode)
    }

    @Synchronized
    fun revoke(token: ConsentToken) {
        if (entries[token.mode]?.token == token) entries.remove(token.mode)
    }

    @Synchronized
    fun revokeDirection(direction: Int) {
        entries.remove(direction)
    }

    @Synchronized
    fun revokeAll() {
        entries.clear()
    }

    /** Revoke when the underlying session, mode, purpose or trust changed. */
    @Synchronized
    fun observe(view: SessionView) {
        val it = entries.values.iterator()
        while (it.hasNext()) {
            val token = it.next().token
            if (!fieldsMatch(token, view)) it.remove()
        }
    }

    companion object {
        fun onlineFor(view: SessionView, mode: Int): Boolean {
            val d = if (mode == 1) view.mic else view.speakers
            return if (d != null) d.online else view.online && (view.mode == mode || view.mic == null && view.speakers == null)
        }
        fun activeFor(view: SessionView, mode: Int): Boolean {
            val d = if (mode == 1) view.mic else view.speakers
            return if (d != null) d.active || d.busy else view.active && view.mode == mode
        }
        fun requestedFor(view: SessionView, mode: Int): Boolean {
            val d = if (mode == 1) view.mic else view.speakers
            return if (d != null) d.requested else view.requested && view.mode == mode
        }
        fun testRequestedFor(view: SessionView, mode: Int): Boolean {
            val d = if (mode == 1) view.mic else view.speakers
            return d?.testRequested ?: (view.purpose != 1 && view.mode == mode)
        }
        fun phaseFor(view: SessionView, mode: Int): String {
            val d = if (mode == 1) view.mic else view.speakers
            return d?.phase ?: view.phase
        }
        fun expectedPurpose(view: SessionView, mode: Int): Int =
            if (testRequestedFor(view, mode)) {
                if (mode == 1) 2 else 3
            } else {
                if (view.mic == null && view.speakers == null) view.purpose else 1
            }

        fun fieldsMatch(token: ConsentToken, view: SessionView): Boolean {
            if (!view.online || !view.trusted || view.session == 0L) return false
            if (view.schema != BRIDGE_SCHEMA) return false
            if (view.session != token.session || view.consentEpoch != token.epoch) return false
            if (view.profileId != token.profileId || view.attemptGeneration != token.attemptGeneration ||
                view.transport != token.transport
            ) return false
            if (view.mic == null && view.speakers == null) {
                return view.mode == token.mode && view.purpose == token.purpose
            }
            val d = if (token.mode == 1) view.mic else view.speakers
            if (d == null || !d.online) return false
            val expected = expectedPurpose(view, token.mode)
            return token.purpose == expected
        }
    }
}

class LaunchController(
    val registry: ConsentRegistry,
    private val engine: EngineView,
    private val permissions: PermissionChecker,
    private val service: ServiceLauncher,
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val sdk: Int = 37,
    private val ttlMs: Long = 120_000L,
) {
    private var nextAttempt: Long = 0
    private var permissionToken: ConsentToken? = null

    fun hasPendingPermission(): Boolean = permissionToken != null

    private fun required(mode: Int): List<String> = when (mode) {
        1 -> listOf(AudioPermissions.RECORD_AUDIO)
        else -> emptyList()
    }

    private fun optional(): List<String> =
        if (sdk >= 33) listOf(AudioPermissions.POST_NOTIFICATIONS) else emptyList()

    private fun authorized(token: ConsentToken): Boolean =
        required(token.mode).all { permissions.granted(it) }

    private fun launchable(token: ConsentToken, view: SessionView, now: Long): Boolean =
        now <= token.expiresAtMs &&
            ConsentRegistry.fieldsMatch(token, view) &&
            !ConsentRegistry.activeFor(view, token.mode) &&
            ConsentRegistry.phaseFor(view, token.mode) in setOf("Ready", "Muted", "Paused") &&
            (token.mode == 1 || ConsentRegistry.requestedFor(view, token.mode) || token.purpose != 1)

    fun requestStart(visible: Boolean, now: Long = clock()): LaunchResult {
        val view = engine.view()
        return requestStartDirection(view.mode, visible, now)
    }

    fun requestStartDirection(
        direction: Int,
        visible: Boolean,
        now: Long = clock(),
    ): LaunchResult {
        if (!visible) return LaunchResult.Rejected("launch.open_app")
        if (direction != 1 && direction != 2) return LaunchResult.Rejected("launch.unavailable")
        val view = engine.view()
        if (!view.schemaOkCompat()) return LaunchResult.Rejected("launch.schema")
        if (!view.online || !view.trusted || view.session == 0L) {
            return LaunchResult.Rejected("launch.unavailable")
        }
        if (permissionToken != null) return LaunchResult.Rejected("launch.permission_pending")
        val other = if (direction == 1) 2 else 1
        val otherActive = ConsentRegistry.activeFor(view, other)
        if (otherActive) {
            if (direction == 2 && !ConsentRegistry.requestedFor(view, 2)) {
                return LaunchResult.Rejected("launch.ask_pc_add")
            }
            if (!view.duplexCapable) return LaunchResult.Rejected("launch.duplex_unavailable")
            if (!view.routeEligible) return LaunchResult.Rejected("launch.route_unverified")
        }
        if (ConsentRegistry.activeFor(view, direction)) {
            return LaunchResult.Rejected("launch.busy")
        }
        val purpose = ConsentRegistry.expectedPurpose(view, direction)
        if (direction == 2 && !ConsentRegistry.requestedFor(view, 2) && purpose != 3) {
            return LaunchResult.Rejected("launch.ask_pc")
        }
        if (ConsentRegistry.phaseFor(view, direction) !in setOf("Ready", "Muted", "Paused")) {
            return LaunchResult.Rejected("launch.unavailable")
        }
        registry.revokeDirection(direction)
        permissionToken = null
        val attempt = ++nextAttempt
        val token = ConsentToken(
            attempt = attempt,
            session = view.session,
            epoch = view.consentEpoch,
            mode = direction,
            purpose = purpose,
            expiresAtMs = now + ttlMs,
            profileId = view.profileId,
            attemptGeneration = view.attemptGeneration,
            transport = view.transport,
        )
        registry.issue(token)
        val missing = (required(direction) + optional()).filter { !permissions.granted(it) }
        if (missing.isEmpty()) return launch(token, view, now)
        permissionToken = token
        return LaunchResult.RequestPermissions(attempt, missing)
    }

    fun onPermissionResult(visible: Boolean, now: Long = clock()): LaunchResult {
        val token = permissionToken ?: return LaunchResult.Rejected("launch.consent_done")
        if (!visible) {
            registry.revoke(token)
            permissionToken = null
            return LaunchResult.Rejected("launch.hidden")
        }
        if (now > token.expiresAtMs || !registry.isValid(token, now)) {
            registry.revoke(token)
            permissionToken = null
            return LaunchResult.Rejected("launch.expired")
        }
        val view = engine.view()
        if (!ConsentRegistry.fieldsMatch(token, view) || !launchable(token, view, now)) {
            registry.revoke(token)
            permissionToken = null
            return LaunchResult.Rejected("launch.stale")
        }
        if (!authorized(token)) {
            registry.revoke(token)
            permissionToken = null
            return LaunchResult.Rejected("launch.mic_denied")
        }
        permissionToken = null
        return launch(token, view, now)
    }

    private fun launch(token: ConsentToken, view: SessionView, now: Long): LaunchResult {
        if (!launchable(token, view, now) || !authorized(token)) {
            registry.revoke(token)
            return LaunchResult.Rejected("launch.stale")
        }
        if (!service.start(token)) {
            registry.revoke(token)
            return LaunchResult.Rejected("launch.service_failed")
        }
        return LaunchResult.Started(token.attempt)
    }

    /** Called on disconnect/forget/mode change before the native command. */
    fun cancel() {
        permissionToken = null
        registry.revokeAll()
    }

    fun cancelDirection(direction: Int) {
        if (permissionToken?.mode == direction) permissionToken = null
        registry.revokeDirection(direction)
    }

    fun onServiceStartFailed(token: ConsentToken) {
        registry.revoke(token)
    }

    /** Observe engine snapshots; ordinary statistics never change bound fields. */
    fun onSnapshot(view: SessionView) {
        registry.observe(view)
        val token = permissionToken
        if (token != null && registry.pending(token.mode)?.attempt != token.attempt) {
            permissionToken = null
        }
    }

    private fun SessionView.schemaOkCompat(): Boolean = schema == BRIDGE_SCHEMA
}
