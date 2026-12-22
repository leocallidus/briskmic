package app.briskmic.android

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.core.content.ContextCompat

/** Android wiring for the pure launch controller. One instance per process. */
@SuppressLint("StaticFieldLeak") // application context only; never an Activity
object AudioLaunch {
    val registry = ConsentRegistry()
    private var context: Context? = null

    fun attach(appContext: Context) {
        context = appContext.applicationContext
    }

    private val engine = object : EngineView {
        override fun view(): SessionView = NativeBridge.state().toView()
    }
    private val permissions = object : PermissionChecker {
        override fun granted(permission: String): Boolean =
            context?.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    }
    private val service = object : ServiceLauncher {
        override fun start(token: ConsentToken): Boolean {
            val ctx = context ?: return false
            val intent = Intent(ctx, AudioSessionService::class.java)
                .setAction(ConsentExtras.ACTION_START)
                .putExtra(ConsentExtras.ATTEMPT, token.attempt)
                .putExtra(ConsentExtras.SESSION, token.session)
                .putExtra(ConsentExtras.EPOCH, token.epoch)
                .putExtra(ConsentExtras.MODE, token.mode)
                .putExtra(ConsentExtras.PURPOSE, token.purpose)
                .putExtra(ConsentExtras.EXPIRES, token.expiresAtMs)
                .putExtra(ConsentExtras.PROFILE_ID, token.profileId)
                .putExtra(ConsentExtras.ATTEMPT_GENERATION, token.attemptGeneration)
                .putExtra(ConsentExtras.TRANSPORT, token.transport)
            return runCatching {
                ContextCompat.startForegroundService(ctx, intent)
                true
            }.getOrElse { false }
        }
    }

    val controller = LaunchController(
        registry = registry,
        engine = engine,
        permissions = permissions,
        service = service,
        clock = { SystemClock.elapsedRealtime() },
        sdk = Build.VERSION.SDK_INT,
    )
}
