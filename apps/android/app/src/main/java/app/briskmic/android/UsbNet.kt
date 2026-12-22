package app.briskmic.android

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.TetheringInterface
import android.net.TetheringManager
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.net.Inet4Address
import java.net.NetworkInterface
import android.annotation.TargetApi

data class UsbCandidate(
    val name: String,
    val ipv4: String,
    val prefix: Int,
)

data class UsbSnapshotResult(
    val json: String,
    val bindIpv4: String?,
    val candidates: List<UsbCandidate>,
    val vpnActive: Boolean,
)

/** Public API observer for tethering interface changes on Android 16+/API 36+. */
@TargetApi(36)
private object TetherWatch36 {
    @Volatile var tetheredNames: Set<String> = emptySet()
    private var manager: TetheringManager? = null
    private var callback: TetheringManager.TetheringEventCallback? = null

    fun start(context: Context) {
        if (manager != null) return
        val tm = context.getSystemService(TetheringManager::class.java) ?: return
        val cb = object : TetheringManager.TetheringEventCallback {
            override fun onTetheredInterfacesChanged(interfaces: MutableSet<TetheringInterface>) {
                val out = mutableSetOf<String>()
                for (ti in interfaces) {
                    // Do not use private numeric constants; compare only to the
                    // public Wi-Fi constant and keep the raw interface name.
                    if (ti.getType() != TetheringManager.TETHERING_WIFI) {
                        val name = ti.getInterface()
                        if (!name.isNullOrBlank()) out.add(name)
                    }
                }
                tetheredNames = out
            }
        }
        runCatching {
            tm.registerTetheringEventCallback(context.mainExecutor, cb)
            manager = tm
            callback = cb
        }
    }

    fun stop() {
        val tm = manager ?: return
        val cb = callback ?: return
        runCatching { tm.unregisterTetheringEventCallback(cb) }
        manager = null
        callback = null
        tetheredNames = emptySet()
    }
}

/** Path evidence helper for direct USB network on Android. */
object UsbNetPath {
    fun startWatch(context: Context) {
        if (Build.VERSION.SDK_INT >= 36) TetherWatch36.start(context)
    }

    fun stopWatch() {
        if (Build.VERSION.SDK_INT >= 36) TetherWatch36.stop()
    }

    fun snapshot(context: Context): UsbSnapshotResult {
        val cm = context.getSystemService(ConnectivityManager::class.java)
        var vpnActive = false
        val excludedByOs = mutableSetOf<String>()
        var defaultIface: String? = null
        runCatching {
            val active = cm.activeNetwork
            if (active != null) {
                cm.getLinkProperties(active)?.interfaceName?.let { defaultIface = it; excludedByOs.add(it) }
                val caps = cm.getNetworkCapabilities(active)
                if (caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true) {
                    cm.getLinkProperties(active)?.interfaceName?.let { excludedByOs.add(it) }
                }
            }
            for (net in cm.allNetworks) {
                val caps = cm.getNetworkCapabilities(net) ?: continue
                val name = cm.getLinkProperties(net)?.interfaceName
                if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
                    vpnActive = true
                    if (name != null) excludedByOs.add(name)
                }
                if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                    caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)
                ) {
                    if (name != null) excludedByOs.add(name)
                }
            }
        }
        data class Raw(val name: String, val ip: String, val prefix: Int, val classKind: String)
        val raw = mutableListOf<Raw>()
        runCatching {
            val ifaces = NetworkInterface.getNetworkInterfaces() ?: return@runCatching
            for (ni in java.util.Collections.list(ifaces)) {
                if (!ni.isUp || ni.isLoopback) continue
                val name = ni.name
                val cls = when {
                    name.startsWith("tun") || name.startsWith("tap") || name.startsWith("wg") ||
                        name.startsWith("tailscale") || name.contains("vpn") -> "vpn"
                    name.startsWith("rndis") || name.startsWith("usb") || name.startsWith("ncm") -> "usb"
                    name.startsWith("wl") || name.startsWith("wlan") || name.startsWith("wifi") -> "wifi"
                    name.startsWith("eth") || name.startsWith("en") -> "ethernet"
                    else -> "unknown"
                }
                for (ia in ni.interfaceAddresses) {
                    val addr = ia.address
                    if (addr !is Inet4Address) continue
                    val ip = addr.hostAddress ?: continue
                    val prefix = ia.networkPrefixLength.toInt().coerceIn(0, 32)
                    raw.add(Raw(name, ip, prefix, cls))
                }
            }
        }
        val tetheredNames36 = if (Build.VERSION.SDK_INT >= 36) TetherWatch36.tetheredNames else emptySet()
        // Candidate direct paths exclude the default/Wi-Fi/cellular/VPN
        // interfaces reported by ConnectivityManager. If several remain the
        // path is ambiguous and none is confirmed.
        val possible = raw.filter { r ->
            r.classKind != "vpn" && !excludedByOs.contains(r.name) &&
                (isPrivateOrLinkLocal(r.ip)) &&
                (tetheredNames36.isEmpty() || tetheredNames36.contains(r.name))
        }
        val confirmedNames = if (tetheredNames36.isNotEmpty()) {
            possible.map { it.name }.toSet()
        } else if (possible.map { it.name }.toSet().size == 1) {
            possible.map { it.name }.toSet()
        } else {
            emptySet()
        }
        val arr = JSONArray()
        raw.forEachIndexed { idx, r ->
            val obj = JSONObject()
            obj.put("id", "and-$idx-${r.name}")
            obj.put("name", r.name)
            obj.put("ipv4", r.ip)
            obj.put("prefix_len", r.prefix)
            obj.put("up", true)
            obj.put("class", r.classKind)
            val origin = when {
                confirmedNames.contains(r.name) -> "confirmed"
                r.classKind == "usb" -> "unconfirmed"
                else -> "not_usb"
            }
            obj.put("usb_origin", origin)
            obj.put("generation", 1)
            arr.put(obj)
        }
        val root = JSONObject()
        root.put("generation", 1)
        root.put("interfaces", arr)
        root.put("routes", JSONArray())
        root.put("vpn_active", vpnActive)
        val candidates = possible.filter { confirmedNames.contains(it.name) }
            .map { UsbCandidate(it.name, it.ip, it.prefix) }
        return UsbSnapshotResult(
            json = root.toString(),
            bindIpv4 = candidates.firstOrNull()?.ipv4,
            candidates = candidates,
            vpnActive = vpnActive,
        )
    }

    fun isPrivateOrLinkLocal(ip: String): Boolean {
        val parts = ip.split('.').mapNotNull { it.toIntOrNull() }
        if (parts.size != 4 || parts.any { it !in 0..255 }) return false
        val a = parts[0]
        val b = parts[1]
        return a == 10 ||
            (a == 172 && b in 16..31) ||
            (a == 192 && b == 168) ||
            (a == 169 && b == 254)
    }
}
