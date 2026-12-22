package app.briskmic.android

import android.Manifest
import android.app.*
import android.content.*
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.*
import android.media.AudioDeviceCallback
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import androidx.core.content.ContextCompat
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong

/**
 * Local allowlist of physically verified duplex combinations. A wired route
 * detected at runtime is necessary but not sufficient: the combination must
 * also appear here with the current methodology version. No acoustic bench
 * was executed for this build, so the list is intentionally empty and duplex
 * stays closed with an explicit explanation while single directions work.
 */
object DuplexAllowlist {
    const val METHOD_VERSION = 1
    val verifiedRoutes: Set<String> = emptySet()
    fun routeKey(outputType: Int, inputType: Int, echoMode: String = "none"): String =
        "out=$outputType;in=$inputType;rate=48000;fmt=pcm16;aec=$echoMode;method=$METHOD_VERSION"
    fun isAllowed(outputType: Int, inputType: Int, echoMode: String = "none"): Boolean =
        verifiedRoutes.contains(routeKey(outputType, inputType, echoMode))
}

/** Tracks the actual Android audio route; only verified wired output enables duplex. */
object AudioRouteState {
    val generation = AtomicLong(1)
    @Volatile var lastKey: String = ""
    @Volatile var eligible: Boolean = false
    @Volatile var reason: Int = 3
}

class AudioSessionService : Service() {
    private data class Slot(
        val direction: Int,
        val token: ConsentToken,
        @Volatile var running: Boolean = true,
        @Volatile var pending: Boolean = true,
        @Volatile var gate: Long = 0L,
        var thread: Thread? = null,
    )

    private val lock = Any()
    private val slots = mutableMapOf<Int, Slot>()
    private val audio by lazy { getSystemService(AudioManager::class.java) }
    private val attrs = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()
    private val focusListener = AudioManager.OnAudioFocusChangeListener { loss ->
        if (loss < 0) stopDirection(NativeBridge.DIR_SPEAKERS)
    }
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(attrs)
        .setOnAudioFocusChangeListener(focusListener)
        .build()
    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            refreshRoute(force = false)
            if (!AudioRouteState.eligible) {
                // Unverified route in duplex: close both engine gates first.
                NativeBridge.routeChanged(
                    AudioRouteState.generation.incrementAndGet(), false, 3
                )
            }
            stopDirection(NativeBridge.DIR_SPEAKERS)
        }
    }
    private val deviceCallback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>?) {
            refreshRoute(force = false)
        }
        override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>?) {
            refreshRoute(force = false)
        }
    }
    private var focusHeld = false
    private var noisyRegistered = false
    private var callbackRegistered = false
    private var shuttingDown = false
    private val main = Handler(Looper.getMainLooper())

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        AudioLaunch.attach(applicationContext)
        try {
            audio.registerAudioDeviceCallback(deviceCallback, main)
            callbackRegistered = true
        } catch (_: Exception) {
        }
    }

    private fun isWiredOutputType(type: Int): Boolean = type == AudioDeviceInfo.TYPE_WIRED_HEADSET ||
        type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES ||
        type == AudioDeviceInfo.TYPE_USB_HEADSET

    private fun computeRoute() {
        val outputs = runCatching { audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS) }.getOrDefault(emptyArray()).toList()
        val inputs = runCatching { audio.getDevices(AudioManager.GET_DEVICES_INPUTS) }.getOrDefault(emptyArray()).toList()
        val wiredType = outputs.firstOrNull { isWiredOutputType(it.type) }?.type
        val wired = wiredType != null
        val builtinMic = inputs.any { it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }
        val key = (outputs.map { "${it.id}:${it.type}" }.sorted() + inputs.map { "i${it.id}:${it.type}" }.sorted()).joinToString(",")
        if (key != AudioRouteState.lastKey) {
            AudioRouteState.lastKey = key
            AudioRouteState.generation.incrementAndGet()
        }
        // A built-in speaker may exist in the output list even when a wired
        // headset is active; the wired headset must exist, the actual routed
        // output is checked in play(), and the combination must be in the
        // local allowlist of physically verified routes.
        val allowlisted = wiredType != null && builtinMic &&
            DuplexAllowlist.isAllowed(wiredType, AudioDeviceInfo.TYPE_BUILTIN_MIC)
        val newEligible = allowlisted
        val oldEligible = AudioRouteState.eligible
        AudioRouteState.eligible = newEligible
        AudioRouteState.reason = when {
            newEligible -> 0
            !wired -> 3
            !builtinMic -> 4
            else -> 5 // wired hardware present but combination not bench-verified
        }
        if (newEligible != oldEligible || key != lastKeyForPublish) {
            lastKeyForPublish = key
            NativeBridge.routeChanged(
                AudioRouteState.generation.get(), AudioRouteState.eligible, AudioRouteState.reason
            )
        }
    }
    @Volatile private var lastKeyForPublish = ""

    private fun refreshRoute(force: Boolean) {
        if (force) {
            AudioRouteState.lastKey = ""
            lastKeyForPublish = ""
            AudioRouteState.generation.incrementAndGet()
        }
        computeRoute()
    }

    private fun tokenFrom(intent: Intent?): ConsentToken? {
        val i = intent ?: return null
        if (!i.hasExtra(ConsentExtras.PROFILE_ID) ||
            !i.hasExtra(ConsentExtras.ATTEMPT_GENERATION) ||
            !i.hasExtra(ConsentExtras.TRANSPORT)
        ) return null
        return ConsentExtras.parseToken(
            attempt = i.getLongExtra(ConsentExtras.ATTEMPT, 0L),
            session = i.getLongExtra(ConsentExtras.SESSION, 0L),
            epoch = i.getLongExtra(ConsentExtras.EPOCH, 0L),
            mode = i.getIntExtra(ConsentExtras.MODE, 0),
            purpose = i.getIntExtra(ConsentExtras.PURPOSE, 0),
            expiresAtMs = i.getLongExtra(ConsentExtras.EXPIRES, 0L),
            profileId = i.getStringExtra(ConsentExtras.PROFILE_ID),
            attemptGeneration = i.getLongExtra(ConsentExtras.ATTEMPT_GENERATION, -1L),
            transport = i.getIntExtra(ConsentExtras.TRANSPORT, 0),
        )
    }

    private fun ensureForeground(types: Int, notification: Notification) {
        if (Build.VERSION.SDK_INT >= 30) {
            startForeground(NOTIFICATION_ID, notification, types)
        } else {
            // API 29 has no microphone FGS type; manifest declaration + RECORD_AUDIO gate access.
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    /**
     * startForegroundService() requires startForeground() on every path, even
     * when the consent token turns out to be stale or malformed. Satisfy the
     * contract immediately with a neutral notification, then either replace it
     * with the real session notification or stop the service before returning.
     */
    private fun prepareStartForeground(): Boolean = try {
        val notification = if (synchronized(lock) { slots.isNotEmpty() }) {
            buildNotification() ?: buildPreparingNotification()
        } else {
            buildPreparingNotification()
        }
        ensureForeground(currentTypes().let { types ->
            if (Build.VERSION.SDK_INT >= 30 && types == 0) {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
            } else {
                types
            }
        }, notification)
        true
    } catch (_: Exception) {
        false
    }

    private fun currentTypes(): Int {
        var types = 0
        synchronized(lock) {
            if (slots[1] != null && Build.VERSION.SDK_INT >= 30) {
                types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            }
            if (slots[2] != null && Build.VERSION.SDK_INT >= 30) {
                types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
            }
        }
        return types
    }

    private fun action(label: String, cmd: String, direction: Int, requestCode: Int): Notification.Action {
        val intent = Intent(this, AudioSessionService::class.java).setAction(cmd)
        if (direction != 0) intent.putExtra("direction", direction)
        val pending = PendingIntent.getService(
            this, requestCode, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        return Notification.Action.Builder(null, label, pending).build()
    }

    private fun sessionChannel(): String {
        val channel = "briskmic.session"
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(
                channel,
                L10n.str(this, R.string.notif_channel),
                NotificationManager.IMPORTANCE_LOW
            )
        )
        return channel
    }

    private fun baseNotification(text: String): Notification.Builder =
        Notification.Builder(this, sessionChannel())
            .setSmallIcon(R.drawable.ic_status)
            .setContentTitle(L10n.str(this, R.string.app_name))
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setContentIntent(
                PendingIntent.getActivity(
                    this, 0,
                    Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                    PendingIntent.FLAG_IMMUTABLE
                )
            )

    private fun buildPreparingNotification(): Notification =
        baseNotification(L10n.str(this, R.string.notif_preparing)).build()

    private fun buildNotification(): Notification? {
        val hasMic: Boolean
        val hasSpk: Boolean
        synchronized(lock) {
            hasMic = slots[1] != null
            hasSpk = slots[2] != null
        }
        if (!hasMic && !hasSpk) return null
        val text = when {
            hasMic && hasSpk -> L10n.str(this, R.string.notif_both)
            hasMic -> L10n.str(this, R.string.notif_mic)
            else -> L10n.str(this, R.string.notif_spk)
        }
        val builder = baseNotification(text)
        // Lock screen permits stop actions only; no start action exists anywhere.
        if (hasMic) {
            builder.addAction(action(L10n.str(this, R.string.notif_mute_mic), ConsentExtras.ACTION_STOP, 1, 101))
        }
        if (hasSpk) {
            builder.addAction(action(L10n.str(this, R.string.notif_pause_spk), ConsentExtras.ACTION_STOP, 2, 102))
        }
        builder.addAction(action(L10n.str(this, R.string.notif_end), ConsentExtras.ACTION_DISCONNECT, 3, 103))
        return builder.build()
    }

    private fun updateForegroundAndStopIfIdle() {
        val active: Boolean
        synchronized(lock) {
            active = slots.isNotEmpty()
        }
        if (shuttingDown) return
        if (!active) {
            releaseSpeakerBindings()
            runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
            stopSelf()
            return
        }
        val notif = buildNotification() ?: return
        val types = currentTypes()
        runCatching { ensureForeground(types, notif) }
    }

    private fun releaseSpeakerBindings() {
        val spkActive = synchronized(lock) { slots[2] != null }
        if (!spkActive) {
            if (focusHeld) {
                runCatching { audio.abandonAudioFocusRequest(focus) }
                focusHeld = false
            }
            if (noisyRegistered) {
                runCatching { unregisterReceiver(noisy) }
                noisyRegistered = false
            }
        }
    }

    private fun stopDirection(direction: Int) {
        val slot = synchronized(lock) { slots[direction] }
        AudioLaunch.controller.cancelDirection(direction)
        if (slot != null) slot.running = false
        NativeBridge.stopDirection(direction)
        if (direction == 2) releaseSpeakerBindings()
    }

    private fun stopAllDirections() {
        AudioLaunch.controller.cancel()
        val current = synchronized(lock) { slots.values.toList() }
        current.forEach { it.running = false }
        NativeBridge.stopAll()
        releaseSpeakerBindings()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent == null) return START_NOT_STICKY
        when (intent.action) {
            ConsentExtras.ACTION_DISCONNECT -> {
                stopAllDirections()
                NativeBridge.command(NativeBridge.DISCONNECT)
                if (synchronized(lock) { slots.isEmpty() }) {
                    runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
                    stopSelf()
                }
                return START_NOT_STICKY
            }
            ConsentExtras.ACTION_STOP -> {
                val direction = intent.getIntExtra("direction", 0)
                if (direction == 1 || direction == 2) stopDirection(direction) else stopAllDirections()
                if (synchronized(lock) { slots.isEmpty() }) {
                    runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
                    stopSelf()
                }
                return START_NOT_STICKY
            }
            ConsentExtras.ACTION_REFRESH -> {
                updateForegroundAndStopIfIdle()
                return START_NOT_STICKY
            }
            ConsentExtras.ACTION_START -> {
                if (!prepareStartForeground()) {
                    stopSelf()
                    return START_NOT_STICKY
                }
            }
            else -> return START_NOT_STICKY
        }
        refreshRoute(force = false)
        val token = tokenFrom(intent)
        val now = SystemClock.elapsedRealtime()
        if (token == null) {
            stopSelfIfIdle()
            return START_NOT_STICKY
        }
        val direction = token.mode
        // A duplicate start intent for the same direction must never claim a
        // second token or stop an existing worker (including the other direction).
        synchronized(lock) {
            if (slots[direction] != null) return START_NOT_STICKY
        }
        val state = NativeBridge.state()
        val view = state.toView()
        if (!state.schemaOk) {
            AudioLaunch.controller.onServiceStartFailed(token)
            stopSelfIfIdle()
            return START_NOT_STICKY
        }
        val mic = direction == 1
        val valid = ConsentRegistry.fieldsMatch(token, view) &&
            !ConsentRegistry.activeFor(view, direction) &&
            state.direction(direction).stream == 0L &&
            ConsentRegistry.phaseFor(view, direction) in setOf("Ready", "Muted", "Paused") &&
            (mic || ConsentRegistry.requestedFor(view, 2) || token.purpose == 3) &&
            (!mic || checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
        if (!valid) {
            AudioLaunch.controller.onServiceStartFailed(token)
            stopSelfIfIdle()
            return START_NOT_STICKY
        }
        val otherActive = synchronized(lock) { slots.values.any { it.direction != direction } }
        if (otherActive && (!view.duplexCapable || !view.routeEligible)) {
            AudioLaunch.controller.onServiceStartFailed(token)
            stopSelfIfIdle()
            return START_NOT_STICKY
        }
        if (!AudioLaunch.registry.claim(token, now)) {
            stopSelfIfIdle()
            return START_NOT_STICKY
        }
        val slot = Slot(direction = direction, token = token)
        synchronized(lock) { slots[direction] = slot }
        val notif = buildNotification()
        if (notif == null) {
            synchronized(lock) { slots.remove(direction) }
            AudioLaunch.controller.onServiceStartFailed(token)
            updateForegroundAndStopIfIdle()
            return START_NOT_STICKY
        }
        try {
            ensureForeground(currentTypes(), notif)
        } catch (_: Exception) {
            synchronized(lock) { slots.remove(direction) }
            AudioLaunch.registry.revoke(token)
            AudioLaunch.controller.onServiceStartFailed(token)
            updateForegroundAndStopIfIdle()
            return START_NOT_STICKY
        }
        if (!mic) {
            try {
                check(audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                focusHeld = true
                if (!noisyRegistered) {
                    ContextCompat.registerReceiver(
                        this, noisy,
                        IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                        ContextCompat.RECEIVER_NOT_EXPORTED
                    )
                    noisyRegistered = true
                }
            } catch (_: Exception) {
                synchronized(lock) { slots.remove(direction) }
                AudioLaunch.registry.revoke(token)
                AudioLaunch.controller.onServiceStartFailed(token)
                releaseSpeakerBindings()
                updateForegroundAndStopIfIdle()
                return START_NOT_STICKY
            }
        }
        val worker = Thread({ runDirection(slot) }, if (mic) "briskmic-mic" else "briskmic-spk")
        slot.thread = worker
        worker.start()
        return START_NOT_STICKY
    }

    private fun stopSelfIfIdle() {
        if (synchronized(lock) { slots.isEmpty() }) {
            runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
            stopSelf()
        } else {
            // Keep the real session notification and its FGS types after a
            // rejected duplicate start.
            updateForegroundAndStopIfIdle()
        }
    }

    private fun runDirection(slot: Slot) {
        val token = slot.token
        val direction = slot.direction
        var id = 0L
        var accepted = false
        try {
            Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
            if (slot.running && AudioLaunch.registry.isClaimed(token)) {
                val viewNow = NativeBridge.state().toView()
                if (!ConsentRegistry.fieldsMatch(token, viewNow)) {
                    AudioLaunch.registry.revoke(token)
                    slot.running = false
                } else if (NativeBridge.startAuthorized(
                        token.attempt, token.session, token.epoch, token.mode, token.purpose
                    ) != 0) {
                    AudioLaunch.registry.revoke(token)
                    slot.running = false
                } else {
                    AudioLaunch.registry.consume(token)
                    accepted = true
                }
            }
            val until = SystemClock.elapsedRealtime() + 3500
            while (accepted && slot.running && id == 0L && SystemClock.elapsedRealtime() < until) {
                id = NativeBridge.gate(direction)
                if (id == 0L) SystemClock.sleep(10)
            }
            if (id != 0L && slot.running) {
                slot.gate = id
                slot.pending = false
            }
            if (id != 0L && slot.running) {
                if (direction == 1) capture(id, slot) else play(id, slot)
            }
        } catch (_: Exception) {
            AudioLaunch.registry.revoke(token)
            if (slot.running) {
                slot.running = false
                NativeBridge.stopDirection(direction)
            }
        } finally {
            slot.running = false
            if (id != 0L) NativeBridge.resourceClosed(id)
            synchronized(lock) {
                if (slots[direction] === slot) slots.remove(direction)
            }
            if (direction == 2) releaseSpeakerBindings()
            updateForegroundAndStopIfIdle()
        }
    }

    private fun live(slot: Slot, id: Long): Boolean =
        slot.running && id == NativeBridge.gate(slot.direction)

    private fun capture(id: Long, slot: Slot) {
        check(checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
        val mask = AudioFormat.CHANNEL_IN_MONO
        val min = AudioRecord.getMinBufferSize(48000, mask, AudioFormat.ENCODING_PCM_16BIT)
        check(min > 0)
        val input = AudioRecord.Builder().setAudioSource(MediaRecorder.AudioSource.MIC)
            .setAudioFormat(
                AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(48000).setChannelMask(mask).build()
            )
            .setBufferSizeInBytes(maxOf(min, 960)).build()
        try {
            audio.getDevices(AudioManager.GET_DEVICES_INPUTS)
                .firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }?.let { input.preferredDevice = it }
            check(input.state == AudioRecord.STATE_INITIALIZED)
            if (!live(slot, id)) return
            input.startRecording()
            check(input.recordingState == AudioRecord.RECORDSTATE_RECORDING)
            val block = ByteBuffer.allocateDirect(480)
            var reads = 0
            while (live(slot, id)) {
                if (++reads % 40 == 0) {
                    if (input.activeRecordingConfiguration?.isClientSilenced == true) {
                        // OS blocked capture; stop only Mic and surface state.
                        NativeBridge.stopDirection(1)
                        break
                    }
                    val routed = input.routedDevice?.type
                    if (routed != null && routed != AudioDeviceInfo.TYPE_BUILTIN_MIC) {
                        // Unknown/changed input combination: close dangerous route.
                        NativeBridge.routeChanged(
                            AudioRouteState.generation.incrementAndGet(), false, 4
                        )
                        if (synchronized(lock) { slots[2] != null }) {
                            NativeBridge.stopAll()
                        } else {
                            NativeBridge.stopDirection(1)
                        }
                        break
                    }
                }
                block.clear()
                val count = input.read(block, 480, AudioRecord.READ_BLOCKING)
                check(count >= 0)
                if (count == 0) {
                    SystemClock.sleep(1)
                    continue
                }
                if (live(slot, id)) {
                    check(NativeBridge.pcm(1, id, block, count, 1) == count)
                }
            }
        } finally {
            runCatching { input.stop() }
            input.release()
        }
    }

    private fun play(id: Long, slot: Slot) {
        val mask = AudioFormat.CHANNEL_OUT_STEREO
        val min = AudioTrack.getMinBufferSize(48000, mask, AudioFormat.ENCODING_PCM_16BIT)
        check(min > 0)
        val track = AudioTrack.Builder().setAudioAttributes(attrs)
            .setAudioFormat(
                AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(48000).setChannelMask(mask).build()
            )
            .setBufferSizeInBytes(maxOf(min, 1920))
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .setTransferMode(AudioTrack.MODE_STREAM).build()
        try {
            check(track.state == AudioTrack.STATE_INITIALIZED)
            val block = ByteBuffer.allocateDirect(960)
            track.play()
            var writes = 0
            while (live(slot, id)) {
                block.clear()
                check(NativeBridge.pcm(2, id, block, 960, 2) == 960)
                while (live(slot, id) && block.hasRemaining()) {
                    val n = track.write(block, block.remaining(), AudioTrack.WRITE_BLOCKING)
                    check(n >= 0)
                    if (n == 0) SystemClock.sleep(1)
                }
                if (++writes % 40 == 0) {
                    val routed = track.routedDevice?.type
                    if (routed != null) {
                        if (isWiredOutputType(routed)) {
                            if (!AudioRouteState.eligible) refreshRoute(force = false)
                        } else if (routed == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER) {
                            // Duplex requires wired output. Single speakers on the
                            // built-in speaker remain allowed for one direction.
                            val duplex = synchronized(lock) { slots[1] != null }
                            if (duplex) {
                                NativeBridge.routeChanged(
                                    AudioRouteState.generation.incrementAndGet(), false, 3
                                )
                                break
                            }
                        }
                    }
                }
            }
        } finally {
            runCatching { track.pause(); track.flush(); track.stop() }
            track.release()
        }
    }

    override fun onDestroy() {
        shuttingDown = true
        AudioLaunch.controller.cancel()
        synchronized(lock) {
            slots.values.forEach { it.running = false }
        }
        NativeBridge.stopAll()
        releaseSpeakerBindings()
        if (callbackRegistered) {
            runCatching { audio.unregisterAudioDeviceCallback(deviceCallback) }
            callbackRegistered = false
        }
        runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
        super.onDestroy()
    }

    companion object {
        private const val NOTIFICATION_ID = 23

        fun refresh(context: Context) {
            runCatching {
                val i = Intent(context, AudioSessionService::class.java)
                    .setAction(ConsentExtras.ACTION_REFRESH)
                context.startService(i)
            }
        }
    }
}
