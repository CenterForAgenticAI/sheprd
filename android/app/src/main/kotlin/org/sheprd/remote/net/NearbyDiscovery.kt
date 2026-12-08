package org.sheprd.remote.net

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.content.pm.PackageManager
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.ParcelUuid
import android.util.Log
import androidx.core.content.ContextCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import org.sheprd.model.SheprdJson
import org.sheprd.nearby.NearbyComputer
import org.sheprd.nearby.NearbySas
import java.net.Inet4Address
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit

/**
 * Discovers computers advertising Sheprd nearby over:
 * 1. LAN mDNS via Android `NsdManager` (`_herdr-remote._tcp.`)
 * 2. Bluetooth LE via `BluetoothLeScanner` (Service UUID `DD750B9A-9568-4FC3-B357-B7515AE46DED`),
 *    probing the `info` GATT characteristic (`820A3154-F1B2-47C2-B8BE-D89E812464A2`) for the
 *    computer's real name and CA fingerprint prefix.
 */
class NearbyDiscovery(private val context: Context) {
    private val _computers = MutableStateFlow<List<NearbyComputer>>(emptyList())
    val computers: StateFlow<List<NearbyComputer>> = _computers.asStateFlow()

    private val nsdManager: NsdManager? = context.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private val callbackExecutor = Executors.newSingleThreadScheduledExecutor()
    private var nsdListener: NsdManager.DiscoveryListener? = null
    private val serviceInfoCallbacks = LinkedHashMap<String, NsdManager.ServiceInfoCallback>()
    private val legacyResolveQueue = ArrayDeque<NsdServiceInfo>()
    private var legacyResolving = false

    private data class ActiveGatt(
        val gatt: BluetoothGatt,
        val startedMs: Long,
    )

    private var bleCallback: ScanCallback? = null
    private var bleExpiryTask: ScheduledFuture<*>? = null
    private val bleLastSeenMs = LinkedHashMap<String, Long>()
    private val lastBleProbeMs = LinkedHashMap<String, Long>()
    private val bleProbeTimestamps = ArrayDeque<Long>()
    private val activeGatts = LinkedHashMap<String, ActiveGatt>()
    private val discovered = LinkedHashMap<String, NearbyComputer>()

    fun hasBluetoothPermissions(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return true
        return requiredBluetoothPermissions().all { perm ->
            ContextCompat.checkSelfPermission(context, perm) == PackageManager.PERMISSION_GRANTED
        }
    }

    fun startMdns() {
        if (nsdListener != null || nsdManager == null) return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(regType: String) {
                Log.d(TAG, "mDNS discovery started: $regType")
            }

            override fun onDiscoveryStopped(serviceType: String) {
                Log.d(TAG, "mDNS discovery stopped: $serviceType")
            }

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                Log.w(TAG, "mDNS startDiscovery failed: $errorCode")
                stopMdns()
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {
                Log.w(TAG, "mDNS stopDiscovery failed: $errorCode")
                stopMdns()
            }

            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                Log.d(TAG, "mDNS service found: ${serviceInfo.serviceName}")
                resolveMdnsService(serviceInfo)
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                Log.d(TAG, "mDNS service lost: ${serviceInfo.serviceName}")
                unregisterServiceInfoCallback(serviceInfo.serviceName)
                synchronized(discovered) {
                    discovered.values.removeAll {
                        it.route is NearbyComputer.Route.Network && it.name == serviceInfo.serviceName
                    }
                    publishLocked()
                }
            }
        }
        nsdListener = listener
        try {
            nsdManager.discoverServices(NearbySas.MDNS_SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (e: Exception) {
            Log.w(TAG, "mDNS discoverServices threw", e)
            nsdListener = null
        }
    }

    private fun resolveMdnsService(serviceInfo: NsdServiceInfo) {
        val manager = nsdManager ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val serviceName = serviceInfo.serviceName
            val cb = object : NsdManager.ServiceInfoCallback {
                override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {
                    Log.w(TAG, "mDNS callback registration failed for $serviceName: $errorCode")
                    synchronized(serviceInfoCallbacks) {
                        serviceInfoCallbacks.remove(serviceName)
                    }
                }

                override fun onServiceUpdated(info: NsdServiceInfo) {
                    val host = info.hostAddresses
                        .firstOrNull { it is Inet4Address }?.hostAddress
                        ?: info.hostAddresses.firstOrNull()?.hostAddress
                        ?: return
                    recordMdnsResolved(info, host)
                }

                override fun onServiceLost() {
                    synchronized(discovered) {
                        discovered.values.removeAll {
                            it.route is NearbyComputer.Route.Network && it.name == serviceName
                        }
                        publishLocked()
                    }
                }

                override fun onServiceInfoCallbackUnregistered() {}
            }
            val previous = synchronized(serviceInfoCallbacks) {
                if (serviceName !in serviceInfoCallbacks && serviceInfoCallbacks.size >= MAX_MDNS_SERVICES) {
                    Log.w(TAG, "mDNS service callback limit ($MAX_MDNS_SERVICES) reached; ignoring $serviceName")
                    return
                }
                serviceInfoCallbacks.put(serviceName, cb)
            }
            if (previous != null) {
                runCatching { manager.unregisterServiceInfoCallback(previous) }
            }
            try {
                manager.registerServiceInfoCallback(serviceInfo, callbackExecutor, cb)
            } catch (e: Exception) {
                Log.w(TAG, "mDNS registerServiceInfoCallback threw for $serviceName", e)
                synchronized(serviceInfoCallbacks) { serviceInfoCallbacks.remove(serviceName) }
            }
        } else {
            synchronized(legacyResolveQueue) {
                if (legacyResolveQueue.size >= MAX_MDNS_SERVICES) {
                    Log.w(TAG, "mDNS resolve queue limit ($MAX_MDNS_SERVICES) reached; ignoring ${serviceInfo.serviceName}")
                    return
                }
                legacyResolveQueue.addLast(serviceInfo)
                if (!legacyResolving) {
                    legacyResolving = true
                    drainLegacyResolveQueueLocked()
                }
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun drainLegacyResolveQueueLocked() {
        val next = legacyResolveQueue.removeFirstOrNull()
        if (next == null) {
            legacyResolving = false
            return
        }
        val manager = nsdManager
        if (manager == null) {
            legacyResolveQueue.clear()
            legacyResolving = false
            return
        }
        try {
            manager.resolveService(
                next,
                object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {
                        Log.w(TAG, "mDNS resolve failed for ${info.serviceName}: $errorCode")
                        synchronized(legacyResolveQueue) { drainLegacyResolveQueueLocked() }
                    }

                    override fun onServiceResolved(info: NsdServiceInfo) {
                        val host = info.host?.hostAddress
                        if (host != null) {
                            recordMdnsResolved(info, host)
                        }
                        synchronized(legacyResolveQueue) { drainLegacyResolveQueueLocked() }
                    }
                },
            )
        } catch (e: Exception) {
            Log.w(TAG, "mDNS resolveService threw for ${next.serviceName}", e)
            drainLegacyResolveQueueLocked()
        }
    }

    private fun recordMdnsResolved(info: NsdServiceInfo, host: String) {
        val txt = info.attributes.mapValues { (_, bytes) -> bytes?.decodeToString().orEmpty() }
        val pc = NearbyComputer.fromTxt(
            record = txt,
            name = info.serviceName,
            route = NearbyComputer.Route.Network(host, info.port),
        ) ?: return
        Log.d(TAG, "mDNS resolved: ${pc.name} fp=${pc.fingerprintPrefix} pairing=${pc.pairing} host=$host:${info.port}")
        synchronized(discovered) {
            // Drop any stale network route for this same service name before inserting the latest update.
            discovered.values.removeAll {
                it.route is NearbyComputer.Route.Network && it.name == pc.name
            }
            // If Wi-Fi now reports pairing closed, discard any older Bluetooth pairing sighting for this host.
            if (!pc.pairing) {
                discovered.values.removeAll {
                    it.route is NearbyComputer.Route.Bluetooth && it.fingerprintPrefix == pc.fingerprintPrefix
                }
            }
            if (discovered.size >= MAX_TRACKED_PEERS && pc.id !in discovered) {
                discovered.keys.firstOrNull()?.let { discovered.remove(it) }
            }
            discovered[pc.id] = pc
            publishLocked()
        }
    }

    private fun unregisterServiceInfoCallback(serviceName: String) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return
        val cb = synchronized(serviceInfoCallbacks) { serviceInfoCallbacks.remove(serviceName) } ?: return
        runCatching { nsdManager?.unregisterServiceInfoCallback(cb) }
    }

    fun stopMdns() {
        val listener = nsdListener
        nsdListener = null
        if (listener != null) {
            runCatching { nsdManager?.stopServiceDiscovery(listener) }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val callbacks = synchronized(serviceInfoCallbacks) {
                serviceInfoCallbacks.values.toList().also { serviceInfoCallbacks.clear() }
            }
            callbacks.forEach { cb -> runCatching { nsdManager?.unregisterServiceInfoCallback(cb) } }
        }
        synchronized(legacyResolveQueue) {
            legacyResolveQueue.clear()
            legacyResolving = false
        }
    }

    @SuppressLint("MissingPermission")
    fun startBluetoothScan(): Boolean {
        if (bleCallback != null) return true
        if (!hasBluetoothPermissions()) {
            Log.d(TAG, "BLE scan skipped: missing Bluetooth permissions")
            return false
        }
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager ?: return false
        val adapter: BluetoothAdapter = manager.adapter ?: return false
        if (!adapter.isEnabled) {
            Log.d(TAG, "BLE scan skipped: Bluetooth disabled")
            return false
        }
        val scanner = adapter.bluetoothLeScanner ?: return false

        val filter = ScanFilter.Builder()
            .setServiceUuid(ParcelUuid(UUID.fromString(NearbySas.BLE_SERVICE_UUID)))
            .build()
        val settings = ScanSettings.Builder()
            .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
            .build()

        val callback = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                val device = result.device ?: return
                val addr = device.address ?: return
                val now = System.currentTimeMillis()
                synchronized(bleLastSeenMs) {
                    if (addr !in bleLastSeenMs && bleLastSeenMs.size >= MAX_TRACKED_PEERS) {
                        bleLastSeenMs.keys.firstOrNull()?.let { bleLastSeenMs.remove(it) }
                    }
                    bleLastSeenMs[addr] = now
                }
                val alreadyPairing = synchronized(discovered) {
                    discovered.values.any { it.route == NearbyComputer.Route.Bluetooth(addr) && it.pairing }
                }
                val cooldown = if (alreadyPairing) BLE_RESOLVED_COOLDOWN_MS else BLE_PROBE_COOLDOWN_MS
                val shouldProbe = synchronized(lastBleProbeMs) {
                    val activeCheck = synchronized(activeGatts) {
                        addr in activeGatts || activeGatts.size >= MAX_CONCURRENT_BLE_PROBES
                    }
                    if (activeCheck) {
                        false
                    } else {
                        while (bleProbeTimestamps.isNotEmpty() && now - bleProbeTimestamps.first() >= BLE_PROBE_WINDOW_MS) {
                            bleProbeTimestamps.removeFirst()
                        }
                        val last = lastBleProbeMs[addr] ?: 0L
                        if (now - last < cooldown || bleProbeTimestamps.size >= MAX_BLE_PROBES_PER_WINDOW) {
                            false
                        } else {
                            if (addr !in lastBleProbeMs && lastBleProbeMs.size >= MAX_TRACKED_PEERS) {
                                lastBleProbeMs.keys.firstOrNull()?.let { lastBleProbeMs.remove(it) }
                            }
                            lastBleProbeMs[addr] = now
                            bleProbeTimestamps.addLast(now)
                            true
                        }
                    }
                }
                if (!shouldProbe) return

                Log.d(TAG, "BLE advertisement found ($addr); probing info characteristic")
                probeBleInfo(device, addr)
            }

            override fun onScanFailed(errorCode: Int) {
                Log.w(TAG, "BLE scan failed: $errorCode")
                bleCallback = null
                bleExpiryTask?.cancel(false)
                bleExpiryTask = null
            }
        }
        bleCallback = callback
        return try {
            scanner.startScan(listOf(filter), settings, callback)
            bleExpiryTask?.cancel(false)
            bleExpiryTask = callbackExecutor.scheduleWithFixedDelay(
                { expireSilentBluetooth() },
                BLE_EXPIRY_CHECK_MS,
                BLE_EXPIRY_CHECK_MS,
                TimeUnit.MILLISECONDS,
            )
            Log.d(TAG, "BLE scan started for ${NearbySas.BLE_SERVICE_UUID}")
            true
        } catch (e: SecurityException) {
            Log.w(TAG, "BLE scan SecurityException", e)
            bleCallback = null
            false
        }
    }

    @SuppressLint("MissingPermission")
    private fun expireSilentBluetooth() {
        val now = System.currentTimeMillis()
        val staleAddresses = synchronized(bleLastSeenMs) {
            val expired = bleLastSeenMs.entries
                .filter { (_, seenAt) -> now - seenAt >= BLE_EXPIRY_MS }
                .map { it.key }
            expired.forEach { bleLastSeenMs.remove(it) }
            expired.toSet()
        }
        synchronized(lastBleProbeMs) {
            val cutoff = now - BLE_RESOLVED_COOLDOWN_MS
            val staleProbes = lastBleProbeMs.entries
                .filter { (addr, probedAt) -> probedAt < cutoff || addr in staleAddresses }
                .map { it.key }
            staleProbes.forEach { lastBleProbeMs.remove(it) }
            while (bleProbeTimestamps.isNotEmpty() && now - bleProbeTimestamps.first() >= BLE_PROBE_WINDOW_MS) {
                bleProbeTimestamps.removeFirst()
            }
        }
        val timedOutGatts = synchronized(activeGatts) {
            val timedOut = activeGatts.entries
                .filter { (_, active) -> now - active.startedMs >= BLE_PROBE_TIMEOUT_MS }
                .map { it.key to it.value.gatt }
            timedOut.forEach { (addr, _) -> activeGatts.remove(addr) }
            timedOut
        }
        timedOutGatts.forEach { (_, gatt) ->
            runCatching { gatt.disconnect() }
            runCatching { gatt.close() }
        }
        if (staleAddresses.isEmpty()) return
        synchronized(discovered) {
            val removed = discovered.values.removeAll { pc ->
                val route = pc.route
                route is NearbyComputer.Route.Bluetooth && route.address in staleAddresses
            }
            if (removed) publishLocked()
        }
    }

    @SuppressLint("MissingPermission")
    private fun probeBleInfo(device: BluetoothDevice, address: String) {
        val serviceUuid = UUID.fromString(NearbySas.BLE_SERVICE_UUID)
        val infoUuid = UUID.fromString(NearbySas.BLE_INFO_CHAR_UUID)
        val gattCallback = object : BluetoothGattCallback() {
            override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS || newState == BluetoothProfile.STATE_DISCONNECTED) {
                    closeGatt(address, gatt)
                    return
                }
                if (newState == BluetoothProfile.STATE_CONNECTED) {
                    val started = runCatching { gatt.discoverServices() }.getOrDefault(false)
                    if (!started) closeGatt(address, gatt)
                }
            }

            override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    closeGatt(address, gatt)
                    return
                }
                val infoChar = gatt.getService(serviceUuid)?.getCharacteristic(infoUuid)
                if (infoChar == null) {
                    closeGatt(address, gatt)
                    return
                }
                val started = runCatching { gatt.readCharacteristic(infoChar) }.getOrDefault(false)
                if (!started) closeGatt(address, gatt)
            }

            override fun onCharacteristicRead(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
                status: Int,
            ) {
                handleInfoCharacteristic(address, gatt, characteristic.uuid, value, status)
            }

            @Suppress("DEPRECATION")
            @Deprecated("Deprecated in API 33")
            override fun onCharacteristicRead(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                status: Int,
            ) {
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                    handleInfoCharacteristic(address, gatt, characteristic.uuid, characteristic.value ?: ByteArray(0), status)
                }
            }
        }
        try {
            val gatt = device.connectGatt(context, false, gattCallback, BluetoothDevice.TRANSPORT_LE)
            if (gatt != null) {
                synchronized(activeGatts) { activeGatts[address] = ActiveGatt(gatt, System.currentTimeMillis()) }
            }
        } catch (e: SecurityException) {
            Log.w(TAG, "BLE connectGatt SecurityException for $address", e)
        }
    }

    private fun handleInfoCharacteristic(
        address: String,
        gatt: BluetoothGatt,
        uuid: UUID,
        value: ByteArray,
        status: Int,
    ) {
        if (uuid == UUID.fromString(NearbySas.BLE_INFO_CHAR_UUID) && status == BluetoothGatt.GATT_SUCCESS) {
            val raw = value.decodeToString()
            Log.d(TAG, "BLE info payload ($address): $raw")
            val parsed = runCatching {
                val obj = SheprdJson.decodeFromString<JsonObject>(raw)
                val name = obj["name"]?.jsonPrimitive?.contentOrNull
                val fp = obj["fp"]?.jsonPrimitive?.contentOrNull
                if (name != null && fp != null) {
                    NearbyComputer.fromTxt(
                        record = mapOf("v" to "1", "fp" to fp, "pairing" to "1"),
                        name = name,
                        route = NearbyComputer.Route.Bluetooth(address),
                    )
                } else {
                    null
                }
            }.getOrNull()
            synchronized(discovered) {
                discovered.values.removeAll { it.route == NearbyComputer.Route.Bluetooth(address) }
                if (parsed != null) {
                    Log.d(TAG, "BLE pairing computer resolved: ${parsed.name} fp=${parsed.fingerprintPrefix} ($address)")
                    if (discovered.size >= MAX_TRACKED_PEERS && parsed.id !in discovered) {
                        discovered.keys.firstOrNull()?.let { discovered.remove(it) }
                    }
                    discovered[parsed.id] = parsed
                }
                publishLocked()
            }
        }
        closeGatt(address, gatt)
    }

    @SuppressLint("MissingPermission")
    private fun closeGatt(address: String, gatt: BluetoothGatt) {
        synchronized(activeGatts) {
            if (activeGatts[address]?.gatt === gatt) activeGatts.remove(address)
        }
        runCatching { gatt.disconnect() }
        runCatching { gatt.close() }
    }

    @SuppressLint("MissingPermission")
    fun stopBluetoothScan(): Boolean {
        val cb = bleCallback
        bleCallback = null
        bleExpiryTask?.cancel(false)
        bleExpiryTask = null
        if (cb != null) {
            runCatching {
                val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
                manager?.adapter?.bluetoothLeScanner?.stopScan(cb)
            }
        }
        val gatts = synchronized(activeGatts) {
            activeGatts.values.map { it.gatt }.also { activeGatts.clear() }
        }
        gatts.forEach { gatt ->
            runCatching { gatt.disconnect() }
            runCatching { gatt.close() }
        }
        synchronized(lastBleProbeMs) {
            lastBleProbeMs.clear()
            bleProbeTimestamps.clear()
        }
        synchronized(bleLastSeenMs) { bleLastSeenMs.clear() }
        return gatts.isNotEmpty()
    }

    fun stopAll(): Boolean {
        stopMdns()
        val closedGatts = stopBluetoothScan()
        synchronized(discovered) {
            discovered.clear()
            _computers.value = emptyList()
        }
        return closedGatts
    }

    private fun publishLocked() {
        // Deduplicate by fingerprint prefix when both Wi-Fi and BLE see the same computer,
        // preferring a pairing-ready route and then Network over Bluetooth.
        val byFingerprint = LinkedHashMap<String, NearbyComputer>()
        for (pc in discovered.values) {
            val existing = byFingerprint[pc.fingerprintPrefix]
            if (existing == null ||
                (pc.pairing && !existing.pairing) ||
                (pc.pairing == existing.pairing && pc.route is NearbyComputer.Route.Network && existing.route is NearbyComputer.Route.Bluetooth)
            ) {
                byFingerprint[pc.fingerprintPrefix] = pc
            }
        }
        _computers.value = byFingerprint.values.sortedWith(
            compareByDescending<NearbyComputer> { it.pairing }.thenBy { it.name.lowercase() },
        )
    }

    companion object {
        private const val TAG = "SheprdNearby"
        private const val BLE_PROBE_COOLDOWN_MS = 3_000L
        private const val BLE_RESOLVED_COOLDOWN_MS = 10_000L
        private const val BLE_PROBE_TIMEOUT_MS = 6_000L
        private const val BLE_PROBE_WINDOW_MS = 3_000L
        private const val MAX_CONCURRENT_BLE_PROBES = 3
        private const val MAX_BLE_PROBES_PER_WINDOW = 8
        private const val MAX_TRACKED_PEERS = 64
        private const val MAX_MDNS_SERVICES = 32
        private const val BLE_EXPIRY_MS = 6_000L
        private const val BLE_EXPIRY_CHECK_MS = 2_000L

        fun requiredBluetoothPermissions(): Array<String> =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
            } else {
                emptyArray()
            }
    }
}
