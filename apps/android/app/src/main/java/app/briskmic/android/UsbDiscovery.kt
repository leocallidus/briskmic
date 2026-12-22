package app.briskmic.android

import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetSocketAddress
import java.net.SocketTimeoutException

/** UDP discovery contract shared with the desktop USB-network listener. */
const val USB_DISCOVERY_PORT = 47628
const val USB_DISCOVERY_MAGIC = "BRISKMIC_DISCOVERY_V1"
const val USB_DISCOVERY_MAGIC_V2 = "BRISKMIC_DISCOVERY_V2"

data class DiscoveredPc(val ipv4: String, val port: Int, val hostname: String = "") {
    val endpoint: String get() = "$ipv4:$port"
    val displayName: String get() = hostname.ifBlank { "briskmic" }
}

data class UsbDiscoveryAnnouncement(val port: Int, val hostname: String = "")
data class ReceivedDiscovery(val ipv4: String, val port: Int, val hostname: String)

fun cleanDiscoveryHostname(raw: String): String =
    raw.trim().filter { !it.isISOControl() }.take(64).trim()

/**
 * Parses "BRISKMIC_DISCOVERY_V1 <port>\n" and the extended
 * "BRISKMIC_DISCOVERY_V2 <port> <hostname>\n"; returns null for garbage.
 */
fun parseUsbDiscoveryPacket(data: ByteArray, length: Int): UsbDiscoveryAnnouncement? {
    if (length <= 0 || length > 256) return null
    val text = String(data, 0, length, Charsets.UTF_8).trim()
    val prefixV2 = "$USB_DISCOVERY_MAGIC_V2 "
    val prefixV1 = "$USB_DISCOVERY_MAGIC "
    val v2: Boolean
    val rest: String
    when {
        text.startsWith(prefixV2) -> {
            v2 = true
            rest = text.substring(prefixV2.length)
        }
        text.startsWith(prefixV1) -> {
            v2 = false
            rest = text.substring(prefixV1.length)
        }
        else -> return null
    }
    val portText: String
    val hostname: String
    if (v2) {
        val sep = rest.indexOf(' ')
        if (sep < 0) {
            portText = rest.trim()
            hostname = ""
        } else {
            portText = rest.substring(0, sep)
            hostname = cleanDiscoveryHostname(rest.substring(sep + 1))
        }
    } else {
        portText = rest.trim()
        hostname = ""
    }
    if (portText.isEmpty() || portText.any { !it.isDigit() }) return null
    val port = portText.toIntOrNull() ?: return null
    if (port !in 1..65535) return null
    return UsbDiscoveryAnnouncement(port, hostname)
}

private fun parseIpv4(ip: String): Long? {
    val parts = ip.trim().split('.')
    if (parts.size != 4) return null
    var out = 0L
    for (part in parts) {
        if (part.isEmpty() || part.any { !it.isDigit() }) return null
        val v = part.toIntOrNull() ?: return null
        if (v !in 0..255) return null
        out = (out shl 8) or v.toLong()
    }
    return out
}

fun isUsablePcAddress(ip: String): Boolean {
    val v = parseIpv4(ip) ?: return false
    val a = ((v ushr 24) and 0xFF).toInt()
    val b = ((v ushr 16) and 0xFF).toInt()
    return a == 10 ||
        (a == 172 && b in 16..31) ||
        (a == 192 && b == 168) ||
        (a == 169 && b == 254)
}

/**
 * True when [pcIp] is a direct host (not network/broadcast/self) on the same
 * verified USB subnet as the phone's [phoneIp]/[prefix].
 */
fun sameUsbSubnet(pcIp: String, phoneIp: String, prefix: Int): Boolean {
    val pc = parseIpv4(pcIp) ?: return false
    val phone = parseIpv4(phoneIp) ?: return false
    val p = prefix.coerceIn(0, 32)
    val mask = if (p == 0) 0L else (0xFFFFFFFFL shl (32 - p)) and 0xFFFFFFFFL
    if ((pc and mask) != (phone and mask) || pc == phone) return false
    val hostMask = mask.inv() and 0xFFFFFFFFL
    val host = pc and hostMask
    return hostMask != 0L && host != 0L && host != hostMask
}

object UsbPcDiscovery {
    fun openSocket(): DatagramSocket? = runCatching {
        DatagramSocket(null).apply {
            reuseAddress = true
            soTimeout = 250
            broadcast = false
            bind(InetSocketAddress(USB_DISCOVERY_PORT))
        }
    }.getOrNull()

    fun receive(socket: DatagramSocket): ReceivedDiscovery? {
        val buffer = ByteArray(256)
        val packet = DatagramPacket(buffer, buffer.size)
        return try {
            socket.receive(packet)
            val parsed = parseUsbDiscoveryPacket(packet.data, packet.length) ?: return null
            val ip = (packet.address as? Inet4Address)?.hostAddress ?: return null
            ReceivedDiscovery(ip, parsed.port, parsed.hostname)
        } catch (_: SocketTimeoutException) {
            null
        } catch (_: Exception) {
            null
        }
    }
}
