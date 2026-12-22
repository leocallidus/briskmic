package app.briskmic.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UsbDiscoveryTest {
    @Test
    fun discoveryPacketMatchesDesktopFormatAndRejectsGarbage() {
        fun parse(text: String): UsbDiscoveryAnnouncement? {
            val bytes = text.toByteArray(Charsets.UTF_8)
            return parseUsbDiscoveryPacket(bytes, bytes.size)
        }
        assertEquals(UsbDiscoveryAnnouncement(47619), parse("BRISKMIC_DISCOVERY_V1 47619\n"))
        assertEquals(UsbDiscoveryAnnouncement(54321), parse("BRISKMIC_DISCOVERY_V1 54321\n"))
        assertEquals(
            UsbDiscoveryAnnouncement(47619, "work-pc"),
            parse("BRISKMIC_DISCOVERY_V2 47619 work-pc\n"),
        )
        assertNull(parse("x"))
        assertNull(parse("BRISKMIC_DISCOVERY_V1 0\n"))
        assertNull(parse("BRISKMIC_DISCOVERY_V1 70000\n"))
        assertNull(parse("BRISKMIC_DISCOVERY_V2 0 work-pc\n"))
        assertNull(parse("BRISKMIC_DISCOVERY_V2 70000 work-pc\n"))
        assertNull(parse("OTHER 47619\n"))
        assertNull(parseUsbDiscoveryPacket(ByteArray(257), 257))
        assertEquals("mypc", cleanDiscoveryHostname(" my\u0000pc\n"))
    }

    @Test
    fun discoveryOnlyAcceptsPrivateHostsOnVerifiedUsbSubnet() {
        assertTrue(sameUsbSubnet("192.168.42.100", "192.168.42.129", 24))
        assertTrue(sameUsbSubnet("10.0.0.5", "10.0.0.1", 8))
        assertFalse(sameUsbSubnet("192.168.42.0", "192.168.42.129", 24))
        assertFalse(sameUsbSubnet("192.168.42.255", "192.168.42.129", 24))
        assertFalse(sameUsbSubnet("192.168.42.129", "192.168.42.129", 24))
        assertFalse(sameUsbSubnet("192.168.43.100", "192.168.42.129", 24))
        assertFalse(sameUsbSubnet("not-an-ip", "192.168.42.129", 24))
        assertTrue(isUsablePcAddress("192.168.42.100"))
        assertTrue(isUsablePcAddress("10.1.2.3"))
        assertTrue(isUsablePcAddress("169.254.10.20"))
        assertFalse(isUsablePcAddress("8.8.8.8"))
        assertFalse(isUsablePcAddress("127.0.0.1"))
    }

    @Test
    fun discoveredEndpointFormatsWithPortAndHostname() {
        val pc = DiscoveredPc("192.168.42.100", 47619, "work-pc")
        assertEquals("192.168.42.100:47619", pc.endpoint)
        assertEquals("work-pc", pc.displayName)
        assertEquals("briskmic", DiscoveredPc("192.168.42.100", 47619).displayName)
    }
}
