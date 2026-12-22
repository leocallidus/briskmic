package app.briskmic.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private class FakeEngine(var current: SessionView) : EngineView {
    override fun view(): SessionView = current
}

private class FakePermissions : PermissionChecker {
    val granted = mutableSetOf<String>()
    override fun granted(permission: String): Boolean = permission in granted
}

private class FakeService : ServiceLauncher {
    val started = mutableListOf<ConsentToken>()
    var accept = true
    override fun start(token: ConsentToken): Boolean {
        if (!accept) return false
        started += token
        return true
    }
}

class LaunchControlTest {
    private fun view(
        session: Long = 10L,
        epoch: Long = 5L,
        mode: Int = 1,
        purpose: Int = 1,
        active: Boolean = false,
        requested: Boolean = false,
        phase: String = "Ready",
        online: Boolean = true,
        trusted: Boolean = true,
        generation: Long = 1L,
        profileId: String = "",
        attemptGeneration: Long = 0L,
        transport: Int = 2,
    ) = SessionView(
        online = online,
        trusted = trusted,
        session = session,
        consentEpoch = epoch,
        mode = mode,
        purpose = purpose,
        active = active,
        requested = requested,
        phase = phase,
        generation = generation,
        profileId = profileId,
        attemptGeneration = attemptGeneration,
        transport = transport,
    )

    private class Fixture(
        initial: SessionView,
        var now: Long = 1_000L,
    ) {
        val registry = ConsentRegistry()
        val engine = FakeEngine(initial)
        val permissions = FakePermissions()
        val service = FakeService()
        val controller = LaunchController(
            registry,
            engine,
            permissions,
            service,
            clock = { now },
            sdk = 37,
            ttlMs = 10_000L,
        )
    }

    @Test
    fun cancelledProbeRejectsDelayedPermission() {
        val f = Fixture(view(purpose = 2))
        val request = f.controller.requestStart(true) as LaunchResult.RequestPermissions
        assertTrue(AudioPermissions.RECORD_AUDIO in request.permissions)
        assertTrue(f.service.started.isEmpty())

        // The desktop cancelled the probe: Rust bumps consent_epoch and Mutes.
        f.engine.current = view(epoch = 6L, purpose = 1, phase = "Muted")
        f.controller.onSnapshot(f.engine.current)
        f.permissions.granted += AudioPermissions.RECORD_AUDIO

        val result = f.controller.onPermissionResult(true)
        assertTrue(result is LaunchResult.Rejected)
        assertTrue(f.service.started.isEmpty())
        assertFalse(f.controller.hasPendingPermission())
    }

    @Test
    fun positiveAndDuplicatePermissionStartOnlyOnce() {
        val f = Fixture(view(mode = 1, purpose = 1))
        f.controller.requestStart(true) as LaunchResult.RequestPermissions
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS

        val first = f.controller.onPermissionResult(true)
        assertTrue(first is LaunchResult.Started)
        assertEquals(1, f.service.started.size)
        val token = f.service.started.single()
        assertEquals(10L, token.session)
        assertEquals(5L, token.epoch)
        assertEquals(1, token.mode)
        assertEquals(1, token.purpose)

        // A duplicated callback for the same permission result is rejected.
        val second = f.controller.onPermissionResult(true)
        assertTrue(second is LaunchResult.Rejected)
        assertEquals(1, f.service.started.size)
    }

    @Test
    fun activityRotationDeliversOneResult() {
        val f = Fixture(view())
        f.controller.requestStart(true) as LaunchResult.RequestPermissions
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        // Simulate the old Activity polling while beeing recreated, then the
        // new Activity receiving the already launched permission result once.
        f.controller.onSnapshot(f.engine.current)
        assertTrue(f.controller.hasPendingPermission())
        val result = f.controller.onPermissionResult(true)
        assertTrue(result is LaunchResult.Started)
        assertTrue(f.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertEquals(1, f.service.started.size)
    }

    @Test
    fun statsUpdatesDoNotRevokeValidConsent() {
        val f = Fixture(view(generation = 1L))
        f.controller.requestStart(true) as LaunchResult.RequestPermissions
        // Ordinary statistics only advance generation; consent fields stay.
        f.engine.current = view(generation = 99L)
        f.controller.onSnapshot(f.engine.current)
        assertTrue(f.controller.hasPendingPermission())
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(f.controller.onPermissionResult(true) is LaunchResult.Started)
        assertEquals(1, f.service.started.size)
    }

    @Test
    fun sessionChangeModeChangeAndPurposeBindingRevoke() {
        val f = Fixture(view(session = 10L, epoch = 5L, purpose = 2))
        f.controller.requestStart(true) as LaunchResult.RequestPermissions
        f.engine.current = view(session = 11L, epoch = 5L, purpose = 2)
        f.controller.onSnapshot(f.engine.current)
        assertNull(f.registry.pending())
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        assertTrue(f.controller.onPermissionResult(true) is LaunchResult.Rejected)

        // Same session/epoch but a probe token cannot be used for Live speech.
        val f2 = Fixture(view(mode = 1, purpose = 2))
        f2.controller.requestStart(true) as LaunchResult.RequestPermissions
        f2.engine.current = view(mode = 1, purpose = 1)
        f2.permissions.granted += AudioPermissions.RECORD_AUDIO
        assertTrue(f2.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertTrue(f2.service.started.isEmpty())

        // A token issued for Mic cannot start after switching to Speakers.
        val f3 = Fixture(view(mode = 1, epoch = 5L, purpose = 1))
        f3.controller.requestStart(true) as LaunchResult.RequestPermissions
        f3.engine.current = view(mode = 2, epoch = 5L, purpose = 1, requested = true)
        f3.controller.onSnapshot(f3.engine.current)
        f3.permissions.granted += AudioPermissions.RECORD_AUDIO
        assertTrue(f3.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertTrue(f3.service.started.isEmpty())
    }

    @Test
    fun stopDuringPermissionRevokesAndRegistryIsOneShot() {
        val f = Fixture(view(purpose = 2))
        f.controller.requestStart(true) as LaunchResult.RequestPermissions
        val token = f.registry.pending()!!
        f.controller.cancel()
        assertNull(f.registry.pending())
        assertFalse(f.registry.claim(token, f.now))
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        assertTrue(f.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertTrue(f.service.started.isEmpty())

        val registry = ConsentRegistry()
        val fresh = ConsentToken(1L, 10L, 5L, 1, 1, f.now + 1_000L)
        registry.issue(fresh)
        assertTrue(registry.isValid(fresh, f.now))
        assertTrue(registry.claim(fresh, f.now))
        assertFalse(registry.claim(fresh, f.now))
        assertTrue(registry.isClaimed(fresh))
        registry.consume(fresh)
        assertNull(registry.pending())
        assertFalse(registry.claim(fresh, f.now))
    }

    @Test
    fun expiredOrHiddenOrRevokedPermissionIsRejected() {
        val expired = Fixture(view())
        expired.controller.requestStart(true) as LaunchResult.RequestPermissions
        expired.permissions.granted += AudioPermissions.RECORD_AUDIO
        expired.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        expired.now += 11_000L
        assertTrue(expired.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertTrue(expired.service.started.isEmpty())

        val hidden = Fixture(view())
        hidden.controller.requestStart(true) as LaunchResult.RequestPermissions
        hidden.permissions.granted += AudioPermissions.RECORD_AUDIO
        hidden.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(hidden.controller.onPermissionResult(false) is LaunchResult.Rejected)
        assertTrue(hidden.service.started.isEmpty())

        val revoked = Fixture(view())
        revoked.controller.requestStart(true) as LaunchResult.RequestPermissions
        // The user revoked RECORD_AUDIO while the dialog/result was in flight.
        revoked.permissions.granted.clear()
        assertTrue(revoked.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertTrue(revoked.service.started.isEmpty())

        val unavailable = Fixture(view())
        unavailable.service.accept = false
        unavailable.permissions.granted += AudioPermissions.RECORD_AUDIO
        unavailable.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        val failed = unavailable.controller.requestStart(true)
        assertTrue(failed is LaunchResult.Rejected)
        assertNull(unavailable.registry.pending())
    }

    @Test
    fun speakerNeedsDesktopRequestButSpeakerTestPurposeIsBound() {
        val f = Fixture(view(mode = 2, purpose = 1, requested = false))
        assertTrue(f.controller.requestStart(true) is LaunchResult.Rejected)

        f.engine.current = view(mode = 2, purpose = 1, requested = true)
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        val started = f.controller.requestStart(true)
        assertTrue(started is LaunchResult.Started)
        assertEquals(2, f.service.started.single().mode)
        assertEquals(1, f.service.started.single().purpose)
    }

    private fun dir(
        mode: Int,
        phase: String = "Ready",
        active: Boolean = false,
        requested: Boolean = false,
        outgoing: Boolean = false,
        test: Boolean = false,
        stream: Long = 0L,
    ) = DirectionView(
        mode = mode,
        online = phase in setOf("Ready", "Muted", "Paused", "Waiting", "Preparing", "Live", "Testing", "Stopping", "Review"),
        active = active,
        busy = active || phase == "Review",
        phase = phase,
        requested = requested,
        outgoing = outgoing,
        testRequested = test,
        purpose = if (test) (if (mode == 1) 2 else 3) else 1,
        stream = stream,
    )

    private fun duplexView(
        mic: DirectionView = dir(1, "Ready"),
        speakers: DirectionView = dir(2, "Ready"),
        duplexCapable: Boolean = true,
        routeEligible: Boolean = true,
        pendingIntent: Int = 0,
    ) = SessionView(
        online = true,
        trusted = true,
        session = 10L,
        consentEpoch = 5L,
        mode = 1,
        purpose = 1,
        active = mic.active || speakers.active,
        requested = mic.requested || speakers.requested,
        phase = "Live",
        generation = 3L,
        mic = mic,
        speakers = speakers,
        duplexCapable = duplexCapable,
        routeEligible = routeEligible,
        pendingIntent = pendingIntent,
        schema = BRIDGE_SCHEMA,
    )

    @Test
    fun duplexSecondDirectionWorksInBothOrdersWithoutGlobalActiveBlock() {
        // Speakers active -> explicit Mic add.
        val f = Fixture(
            duplexView(
                mic = dir(1, "Muted"),
                speakers = dir(2, "Live", active = true, stream = 41L),
            )
        )
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        val mic = f.controller.requestStartDirection(1, true)
        assertTrue(mic is LaunchResult.Started)
        assertEquals(1, f.service.started.single().mode)
        assertEquals(1, f.service.started.single().purpose)

        // Mic active -> PC requested Speakers (explicit add on PC).
        val f2 = Fixture(
            duplexView(
                mic = dir(1, "Live", active = true, stream = 42L),
                speakers = dir(2, "Ready", requested = true),
            )
        )
        f2.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        val spk = f2.controller.requestStartDirection(2, true)
        assertTrue(spk is LaunchResult.Started)
        assertEquals(2, f2.service.started.single().mode)
        assertEquals(1, f2.service.started.single().purpose)
        // Speaker permission flow never requests RECORD_AUDIO.
        f2.permissions.granted.clear()
        val f3 = Fixture(
            duplexView(
                mic = dir(1, "Muted"),
                speakers = dir(2, "Ready", requested = true),
            )
        )
        val res = f3.controller.requestStartDirection(2, true)
        assertTrue(res is LaunchResult.RequestPermissions)
        assertFalse(AudioPermissions.RECORD_AUDIO in (res as LaunchResult.RequestPermissions).permissions)
    }

    @Test
    fun duplexRequiresVerifiedRouteCapabilityAndSerializesPermissionDialog() {
        val micLive = dir(1, "Live", active = true, stream = 9L)
        val f = Fixture(duplexView(mic = micLive, speakers = dir(2, "Ready", requested = true), routeEligible = false))
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(f.controller.requestStartDirection(2, true) is LaunchResult.Rejected)

        val fCap = Fixture(duplexView(mic = micLive, speakers = dir(2, "Ready", requested = true), duplexCapable = false))
        fCap.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(fCap.controller.requestStartDirection(2, true) is LaunchResult.Rejected)

        // Permission dialog is serialized: while Mic permission is pending a
        // second direction cannot issue a concurrent consent token.
        val fPend = Fixture(duplexView(mic = dir(1, "Muted"), speakers = dir(2, "Live", active = true, stream = 2L)))
        val pending = fPend.controller.requestStartDirection(1, true)
        assertTrue(pending is LaunchResult.RequestPermissions)
        assertTrue(fPend.controller.requestStartDirection(2, true) is LaunchResult.Rejected)
    }

    @Test
    fun perDirectionRegistryIsOneShotAndIsolated() {
        val reg = ConsentRegistry()
        val mic = ConsentToken(1L, 10L, 5L, 1, 1, 5_000L)
        val spk = ConsentToken(2L, 10L, 5L, 2, 1, 5_000L)
        reg.issue(mic)
        reg.issue(spk)
        assertTrue(reg.claim(mic, 1_000L))
        assertTrue(reg.claim(spk, 1_000L))
        reg.consume(mic)
        assertNull(reg.pending(1))
        assertEquals(spk, reg.pending(2))
        assertFalse(reg.claim(mic, 1_000L))
        reg.revokeDirection(2)
        assertNull(reg.pending(2))
        // Issuing a new token for one direction does not drop the other.
        val mic2 = ConsentToken(3L, 10L, 5L, 1, 1, 5_000L)
        val spk2 = ConsentToken(4L, 10L, 5L, 2, 1, 5_000L)
        reg.issue(mic2)
        reg.issue(spk2)
        reg.issue(ConsentToken(5L, 10L, 5L, 1, 1, 5_000L))
        assertEquals(5L, reg.pending(1)?.attempt)
        assertEquals(spk2, reg.pending(2))
    }

    @Test
    fun snapshotRejectedWhenSchemaMismatchOrStaleDirection() {
        val f = Fixture(duplexView(mic = dir(1, "Muted"), speakers = dir(2, "Live", active = true)).copy(schema = 1))
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(f.controller.requestStartDirection(1, true) is LaunchResult.Rejected)
        assertTrue(f.service.started.isEmpty())

        val f2 = Fixture(duplexView())
        f2.controller.requestStartDirection(1, true) as LaunchResult.RequestPermissions
        // Mode switches to Speakers and mic leaves online; delayed grant is stale.
        f2.engine.current = duplexView(
            mic = dir(1, "Idle"),
            speakers = dir(2, "Ready"),
        )
        f2.permissions.granted += AudioPermissions.RECORD_AUDIO
        assertTrue(f2.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertTrue(f2.service.started.isEmpty())
    }
    @Test
    fun serviceTokenExtrasRoundTripAllConsentFields() {
        val f = Fixture(
            view(
                session = 10L,
                epoch = 5L,
                mode = 1,
                purpose = 1,
                profileId = "profile-a",
                attemptGeneration = 7L,
                transport = 3,
            )
        )
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(f.controller.requestStartDirection(1, true) is LaunchResult.Started)
        val token = f.service.started.single()
        // Mirrors AudioLaunch's Intent extras and AudioSessionService.tokenFrom.
        val parsed = ConsentExtras.parseToken(
            attempt = token.attempt,
            session = token.session,
            epoch = token.epoch,
            mode = token.mode,
            purpose = token.purpose,
            expiresAtMs = token.expiresAtMs,
            profileId = token.profileId,
            attemptGeneration = token.attemptGeneration,
            transport = token.transport,
        )
        assertEquals(token, parsed)
        assertTrue(ConsentRegistry.fieldsMatch(parsed!!, f.engine.current))
    }

    @Test
    fun serviceTokenRejectsMissingOrMalformedBindingFields() {
        fun parse(
            profileId: String? = "profile-a",
            attemptGeneration: Long = 7L,
            transport: Int = 3,
            attempt: Long = 1L,
            session: Long = 10L,
            epoch: Long = 5L,
            mode: Int = 1,
            purpose: Int = 1,
            expiresAtMs: Long = 5_000L,
        ) = ConsentExtras.parseToken(
            attempt, session, epoch, mode, purpose, expiresAtMs,
            profileId, attemptGeneration, transport,
        )
        // Missing profile extra must not silently become an empty string.
        assertNull(parse(profileId = null))
        // Empty profile is a valid temporary pair.
        assertEquals("", parse(profileId = "")?.profileId)
        assertNull(parse(attemptGeneration = -1L))
        assertNull(parse(transport = 0))
        assertNull(parse(transport = 4))
        assertNull(parse(mode = 0))
        assertNull(parse(purpose = 4))
        assertNull(parse(attempt = 0L))
        assertNull(parse(session = 0L))
        assertNull(parse(epoch = -1L))
        assertNull(parse(expiresAtMs = 0L))
    }

    @Test
    fun fieldsMatchRequiresProfileAttemptAndTransportEquality() {
        val token = ConsentToken(
            attempt = 1L, session = 10L, epoch = 5L, mode = 1, purpose = 1,
            expiresAtMs = 5_000L, profileId = "a", attemptGeneration = 7L, transport = 3,
        )
        val base = view(profileId = "a", attemptGeneration = 7L, transport = 3)
        assertTrue(ConsentRegistry.fieldsMatch(token, base))
        assertFalse(ConsentRegistry.fieldsMatch(token, base.copy(profileId = "b")))
        assertFalse(ConsentRegistry.fieldsMatch(token, base.copy(attemptGeneration = 8L)))
        assertFalse(ConsentRegistry.fieldsMatch(token, base.copy(transport = 2)))
    }

    @Test
    fun consentTokenBindsSelectedProfileAttemptAndTransport() {
        val f = Fixture(
            view(
                profileId = "profile-a",
                attemptGeneration = 7L,
                transport = 3,
            )
        )
        f.permissions.granted += AudioPermissions.RECORD_AUDIO
        f.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        val started = f.controller.requestStartDirection(1, true)
        assertTrue(started is LaunchResult.Started)
        val token = f.service.started.single()
        assertEquals("profile-a", token.profileId)
        assertEquals(7L, token.attemptGeneration)
        assertEquals(3, token.transport)

        // Changing the selected profile or attempt generation invalidates a
        // pending permission token. Changing only statistics does not.
        val p = Fixture(
            view(
                profileId = "profile-a",
                attemptGeneration = 7L,
                transport = 3,
                generation = 1L,
            )
        )
        assertTrue(p.controller.requestStartDirection(1, true) is LaunchResult.RequestPermissions)
        p.engine.current = view(
            profileId = "profile-b",
            attemptGeneration = 7L,
            transport = 3,
            generation = 2L,
        )
        p.controller.onSnapshot(p.engine.current)
        p.permissions.granted += AudioPermissions.RECORD_AUDIO
        p.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(p.controller.onPermissionResult(true) is LaunchResult.Rejected)
        assertTrue(p.service.started.isEmpty())

        val t = Fixture(
            view(
                profileId = "profile-a",
                attemptGeneration = 7L,
                transport = 3,
                generation = 1L,
            )
        )
        assertTrue(t.controller.requestStartDirection(1, true) is LaunchResult.RequestPermissions)
        // Transport switch requires a new explicit consent; stats generation
        // changes alone keep it valid.
        t.engine.current = view(
            profileId = "profile-a",
            attemptGeneration = 7L,
            transport = 2,
            generation = 99L,
        )
        t.controller.onSnapshot(t.engine.current)
        t.permissions.granted += AudioPermissions.RECORD_AUDIO
        t.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(t.controller.onPermissionResult(true) is LaunchResult.Rejected)

        val ok = Fixture(
            view(
                profileId = "profile-a",
                attemptGeneration = 7L,
                transport = 3,
                generation = 3L,
            )
        )
        assertTrue(ok.controller.requestStartDirection(1, true) is LaunchResult.RequestPermissions)
        ok.engine.current = view(
            profileId = "profile-a",
            attemptGeneration = 7L,
            transport = 3,
            generation = 77L,
        )
        ok.controller.onSnapshot(ok.engine.current)
        ok.permissions.granted += AudioPermissions.RECORD_AUDIO
        ok.permissions.granted += AudioPermissions.POST_NOTIFICATIONS
        assertTrue(ok.controller.onPermissionResult(true) is LaunchResult.Started)
    }

}
