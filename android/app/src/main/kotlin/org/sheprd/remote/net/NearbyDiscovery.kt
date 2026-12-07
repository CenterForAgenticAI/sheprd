package org.sheprd.remote.net

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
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
import android.net.wifi.WifiManager
import android.os.Build
import android.os.ParcelUuid
import android.os.SystemClock
import android.util.Log
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.sheprd.model.SheprdJson
import org.sheprd.nearby.NearbyComputer
import org.sheprd.nearby.NearbyFraming
import org.sheprd.nearby.NearbySas
import java.net.Inet4Address
import java.net.InetAddress
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

enum class BluetoothScanState {
    IDLE,
    NEEDS_PERMISSION,
    DISABLED,
    UNSUPPORTED,
    SCANNING,
}

/**
 * Discovers computers advertising Sheprd nearby over:
 * 1. LAN mDNS via Android `NsdManager` (`_herdr-remote._tcp.`) with live TXT updates on API 34+
 * 2. Bluetooth LE via `BluetoothLeScanner` + GATT `info` characteristic probing
 *    (`DD750B9A-9568-4FC3-B357-B7515AE46DED` / `820A3154-F1B2-47C2-B8BE-D89E812464A2`),
 *    plus 2-step framed SAS pairing over `pair` (`8D5498FD-CFE2-4D2C-99E9-1FDBC2D83892`).
 */
class NearbyDiscovery(private val context: Context) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val nsdExecutor = Executors.newSingleThreadExecutor()

    private val _computers = MutableStateFlow<List<NearbyComputer>>(emptyList())
    val computers: StateFlow<List<NearbyComputer>> = _computers.asStateFlow()

    private val _bluetoothState = MutableStateFlow(BluetoothScanState.IDLE)
    val bluetoothState: StateFlow<BluetoothScanState> = _bluetoothState.asStateFlow()

    private val nsdManager: NsdManager? = context.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private var multicastLock: WifiManager.MulticastLock? = null
    private var nsdListener: NsdManager.DiscoveryListener? = null
    private val serviceInfoCallbacks = ConcurrentHashMap<String, Any>()
    private val pendingResolves = ArrayDeque<NsdServiceInfo>()
    private var resolvingLegacy = false

    private var bleCallback: ScanCallback? = null
    private var bleExpiryJob: Job? = null
    private val bleDevices = ConcurrentHashMap<String, BluetoothDevice>()
    private val bleLastSeenMs = ConcurrentHashMap<String, Long>()
    private val bleNextProbeMs = ConcurrentHashMap<String, Long>()
    private val bleProbing = ConcurrentHashMap.newKeySet<String>()
    private val bleProbeGatts = ConcurrentHashMap<String, BluetoothGatt>()
    private val bleExchanging = ConcurrentHashMap.newKeySet<String>()

    private val discovered = LinkedHashMap<String, NearbyComputer>()

    fun hasBluetoothPermissions(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return true
        val scan = ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_SCAN) == PackageManager.PERMISSION_GRANTED
        val connect = ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED
        return scan && connect
    }

    fun startMdns() {
        if (nsdListener != null || nsdManager == null) return
        acquireMulticastLock()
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
                Log.d(TAG, "mDNS service found: ${serviceInfo.serviceName} (${serviceInfo.serviceType})")
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    registerInfoCallbackApi34(serviceInfo)
                } else {
                    enqueueLegacyResolve(serviceInfo)
                }
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                Log.d(TAG, "mDNS service lost: ${serviceInfo.serviceName}")
                removeNetworkByName(serviceInfo.serviceName)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    unregisterInfoCallbackApi34(serviceInfo.serviceName)
                }
            }
        }
        nsdListener = listener
        try {
            nsdManager.discoverServices(NearbySas.MDNS_SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (e: Exception) {
            Log.w(TAG, "mDNS discoverServices error: ${e.message}")
            nsdListener = null
            releaseMulticastLock()
        }
    }

    @SuppressLint("NewApi")
    private fun registerInfoCallbackApi34(serviceInfo: NsdServiceInfo) {
        val manager = nsdManager ?: return
        val name = serviceInfo.serviceName
        if (serviceInfoCallbacks.containsKey(name)) return
        val cb = object : NsdManager.ServiceInfoCallback {
            override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {
                Log.w(TAG, "mDNS ServiceInfoCallback registration failed for $name: $errorCode")
                serviceInfoCallbacks.remove(name)
            }

            override fun onServiceUpdated(info: NsdServiceInfo) {
                val host = pickAddress(info.hostAddresses) ?: return
                val txt = info.attributes.mapValues { (_, bytes) -> bytes?.decodeToString().orEmpty() }
                updateNetworkComputer(info.serviceName, host, info.port, txt)
            }

            override fun onServiceLost() {
                removeNetworkByName(name)
            }

            override fun onServiceInfoCallbackUnregistered() {
                serviceInfoCallbacks.remove(name)
            }
        }
        serviceInfoCallbacks[name] = cb
        try {
            manager.registerServiceInfoCallback(serviceInfo, nsdExecutor, cb)
        } catch (e: Exception) {
            Log.w(TAG, "mDNS registerServiceInfoCallback error for $name: ${e.message}")
            serviceInfoCallbacks.remove(name)
        }
    }

    @SuppressLint("NewApi")
    private fun unregisterInfoCallbackApi34(serviceName: String) {
        val cb = serviceInfoCallbacks.remove(serviceName) as? NsdManager.ServiceInfoCallback ?: return
        runCatching { nsdManager?.unregisterServiceInfoCallback(cb) }
    }

    @Suppress("DEPRECATION")
    private fun enqueueLegacyResolve(serviceInfo: NsdServiceInfo) {
        synchronized(pendingResolves) {
            pendingResolves.addLast(serviceInfo)
            if (resolvingLegacy) return
            resolvingLegacy = true
        }
        resolveNextLegacy()
    }

    @Suppress("DEPRECATION")
    private fun resolveNextLegacy() {
        val next = synchronized(pendingResolves) {
            if (pendingResolves.isEmpty()) {
                resolvingLegacy = false
                return
            }
            pendingResolves.removeFirst()
        }
        try {
            nsdManager?.resolveService(
                next,
                object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {
                        Log.w(TAG, "mDNS resolve failed for ${info.serviceName}: $errorCode")
                        resolveNextLegacy()
                    }

                    override fun onServiceResolved(info: NsdServiceInfo) {
                        val host = info.host?.hostAddress
                        if (host != null) {
                            val txt = info.attributes.mapValues { (_, bytes) -> bytes?.decodeToString().orEmpty() }
                            updateNetworkComputer(info.serviceName, host, info.port, txt)
                        }
                        resolveNextLegacy()
                    }
                },
            )
        } catch (e: Exception) {
            Log.w(TAG, "mDNS resolveService error: ${e.message}")
            resolveNextLegacy()
        }
    }

    private fun updateNetworkComputer(name: String, host: String, port: Int, txt: Map<String, String>) {
        val pc = NearbyComputer.fromTxt(
            record = txt,
            name = name,
            route = NearbyComputer.Route.Network(host, port),
        )
        synchronized(discovered) {
            discovered.values.removeAll { it.route is NearbyComputer.Route.Network && it.name == name }
            if (pc != null) {
                discovered[pc.id] = pc
            }
            _computers.value = discovered.values.toList()
        }
        Log.d(TAG, "mDNS updated: $name host=$host port=$port pairing=${pc?.pairing}")
    }

    private fun removeNetworkByName(name: String) {
        synchronized(discovered) {
            val changed = discovered.values.removeAll {
                it.route is NearbyComputer.Route.Network && it.name == name
            }
            if (changed) _computers.value = discovered.values.toList()
        }
    }

    private fun pickAddress(addresses: List<InetAddress>): String? {
        val ipv4 = addresses.firstOrNull { it is Inet4Address && !it.isLoopbackAddress }
        val chosen = ipv4 ?: addresses.firstOrNull { !it.isLoopbackAddress } ?: addresses.firstOrNull()
        return chosen?.hostAddress?.substringBefore('%')
    }

    private fun acquireMulticastLock() {
        try {
            val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
            val lock = multicastLock ?: wifi.createMulticastLock("sheprd-nearby-mdns").apply {
                setReferenceCounted(false)
            }
            multicastLock = lock
            if (!lock.isHeld) lock.acquire()
        } catch (e: Exception) {
            Log.w(TAG, "MulticastLock unavailable: ${e.message}")
        }
    }

    private fun releaseMulticastLock() {
        try {
            multicastLock?.let { if (it.isHeld) it.release() }
        } catch (_: Exception) {
        }
    }

    fun stopMdns() {
        val listener = nsdListener
        nsdListener = null
        if (listener != null) {
            runCatching { nsdManager?.stopServiceDiscovery(listener) }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            serviceInfoCallbacks.keys.toList().forEach { unregisterInfoCallbackApi34(it) }
        }
        synchronized(pendingResolves) {
            pendingResolves.clear()
            resolvingLegacy = false
        }
        synchronized(discovered) {
            discovered.values.removeAll { it.route is NearbyComputer.Route.Network }
            _computers.value = discovered.values.toList()
        }
        releaseMulticastLock()
    }

    @SuppressLint("MissingPermission")
    fun startBluetoothScan() {
        if (bleCallback != null) return
        if (!hasBluetoothPermissions()) {
            _bluetoothState.value = BluetoothScanState.NEEDS_PERMISSION
            return
        }
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
        val adapter: BluetoothAdapter? = manager?.adapter
        if (adapter == null) {
            _bluetoothState.value = BluetoothScanState.UNSUPPORTED
            return
        }
        if (!adapter.isEnabled) {
            _bluetoothState.value = BluetoothScanState.DISABLED
            return
        }
        val scanner = adapter.bluetoothLeScanner
        if (scanner == null) {
            _bluetoothState.value = BluetoothScanState.UNSUPPORTED
            return
        }

        val filter = ScanFilter.Builder()
            .setServiceUuid(ParcelUuid(SERVICE_UUID))
            .build()
        val settings = ScanSettings.Builder()
            .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
            .build()

        val callback = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                handleBleSighting(result)
            }

            override fun onBatchScanResults(results: MutableList<ScanResult>) {
                results.forEach { handleBleSighting(it) }
            }

            override fun onScanFailed(errorCode: Int) {
                Log.w(TAG, "BLE scan failed: $errorCode")
                bleCallback = null
                _bluetoothState.value = BluetoothScanState.IDLE
            }
        }
        bleCallback = callback
        try {
            scanner.startScan(listOf(filter), settings, callback)
            _bluetoothState.value = BluetoothScanState.SCANNING
            Log.d(TAG, "BLE scan started for $SERVICE_UUID")
            startBleExpiryLoop()
        } catch (e: SecurityException) {
            Log.w(TAG, "BLE scan SecurityException: ${e.message}")
            bleCallback = null
            _bluetoothState.value = BluetoothScanState.NEEDS_PERMISSION
        } catch (e: Exception) {
            Log.w(TAG, "BLE scan error: ${e.message}")
            bleCallback = null
            _bluetoothState.value = BluetoothScanState.IDLE
        }
    }

    private fun startBleExpiryLoop() {
        if (bleExpiryJob?.isActive == true) return
        bleExpiryJob = scope.launch {
            while (isActive) {
                delay(2_000)
                val now = SystemClock.elapsedRealtime()
                val expired = bleLastSeenMs.entries
                    .filter { (addr, seen) -> addr !in bleExchanging && now - seen > BLE_EXPIRY_MS }
                    .map { it.key }
                if (expired.isNotEmpty()) {
                    expired.forEach { addr ->
                        bleLastSeenMs.remove(addr)
                        bleNextProbeMs.remove(addr)
                        bleDevices.remove(addr)
                        bleProbeGatts.remove(addr)?.let { closeGattQuietly(it) }
                        bleProbing.remove(addr)
                    }
                    synchronized(discovered) {
                        val changed = discovered.values.removeAll {
                            it.route is NearbyComputer.Route.Bluetooth && (it.route as NearbyComputer.Route.Bluetooth).address in expired
                        }
                        if (changed) _computers.value = discovered.values.toList()
                    }
                }
            }
        }
    }

    @SuppressLint("MissingPermission")
    private fun handleBleSighting(result: ScanResult) {
        val device = result.device ?: return
        val addr = device.address ?: return
        val now = SystemClock.elapsedRealtime()
        bleDevices[addr] = device
        bleLastSeenMs[addr] = now

        val alreadyListed = synchronized(discovered) {
            discovered.values.any {
                it.route is NearbyComputer.Route.Bluetooth &&
                    (it.route as NearbyComputer.Route.Bluetooth).address == addr
            }
        }
        if (alreadyListed) return
        if (addr in bleProbing || addr in bleExchanging) return
        val nextAllowed = bleNextProbeMs[addr] ?: 0L
        if (now < nextAllowed) return

        probeBleInfo(device, addr)
    }

    @SuppressLint("MissingPermission")
    private fun probeBleInfo(device: BluetoothDevice, addr: String) {
        if (!bleProbing.add(addr)) return
        bleNextProbeMs[addr] = SystemClock.elapsedRealtime() + BLE_REPROBE_MS
        Log.d(TAG, "BLE probing info characteristic on $addr")

        val gattCallback = object : BluetoothGattCallback() {
            private fun finish(gatt: BluetoothGatt) {
                bleProbeGatts.remove(addr)
                bleProbing.remove(addr)
                closeGattQuietly(gatt)
            }

            override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS || newState != BluetoothProfile.STATE_CONNECTED) {
                    finish(gatt)
                    return
                }
                if (!gatt.discoverServices()) {
                    finish(gatt)
                }
            }

            override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    finish(gatt)
                    return
                }
                val service = gatt.getService(SERVICE_UUID)
                val infoChar = service?.getCharacteristic(INFO_CHAR_UUID)
                if (infoChar == null || !gatt.readCharacteristic(infoChar)) {
                    finish(gatt)
                }
            }

            override fun onCharacteristicRead(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
                status: Int,
            ) {
                if (status == BluetoothGatt.GATT_SUCCESS && characteristic.uuid == INFO_CHAR_UUID) {
                    parseBleInfo(addr, value)
                }
                finish(gatt)
            }

            @Deprecated("Deprecated in API 33")
            @Suppress("DEPRECATION")
            override fun onCharacteristicRead(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                status: Int,
            ) {
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                    if (status == BluetoothGatt.GATT_SUCCESS && characteristic.uuid == INFO_CHAR_UUID) {
                        parseBleInfo(addr, characteristic.value ?: ByteArray(0))
                    }
                    finish(gatt)
                }
            }
        }

        try {
            val gatt = device.connectGatt(context, false, gattCallback, BluetoothDevice.TRANSPORT_LE)
            if (gatt != null) {
                bleProbeGatts[addr] = gatt
            } else {
                bleProbing.remove(addr)
            }
        } catch (e: Exception) {
            Log.w(TAG, "BLE connectGatt probe failed for $addr: ${e.message}")
            bleProbing.remove(addr)
        }
    }

    private fun parseBleInfo(addr: String, bytes: ByteArray) {
        val text = bytes.decodeToString()
        val info = runCatching { SheprdJson.decodeFromString<BleInfoPayload>(text) }.getOrNull() ?: return
        if (info.v != 1 || info.name.isNullOrBlank() || info.fp.isNullOrBlank()) {
            // Presence-only advertisement (`{"v":1}`) — computer's pairing dialog is not open.
            return
        }
        val pc = NearbyComputer.fromTxt(
            record = mapOf("v" to "1", "fp" to info.fp, "pairing" to "1"),
            name = info.name,
            route = NearbyComputer.Route.Bluetooth(addr),
        ) ?: return
        synchronized(discovered) {
            discovered.values.removeAll {
                it.route is NearbyComputer.Route.Bluetooth && (it.route as NearbyComputer.Route.Bluetooth).address == addr
            }
            discovered[pc.id] = pc
            _computers.value = discovered.values.toList()
        }
        Log.d(TAG, "BLE discovered pairing computer: ${pc.name} (fp=${pc.fingerprintPrefix})")
    }

    /**
     * Runs the 2-step SAS pairing exchange (`start` -> `Hello`, `reveal` -> `Reveal`) over
     * the computer's Bluetooth LE `pair` characteristic (`8D5498FD-CFE2-4D2C-99E9-1FDBC2D83892`).
     */
    @SuppressLint("MissingPermission")
    suspend fun exchangeBluetooth(address: String, sas: NearbySas): NearbySas.Result {
        if (!hasBluetoothPermissions()) {
            throw IllegalStateException("Bluetooth permission is required to pair over Bluetooth.")
        }
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
            ?: throw IllegalStateException("Bluetooth is unavailable.")
        val adapter = manager.adapter ?: throw IllegalStateException("Bluetooth is unavailable.")
        val device = bleDevices[address] ?: adapter.getRemoteDevice(address)

        bleExchanging.add(address)
        bleProbeGatts.remove(address)?.let { closeGattQuietly(it) }
        bleProbing.remove(address)

        val ready = CompletableDeferred<Pair<BluetoothGatt, BluetoothGattCharacteristic>>()
        val negotiatedMtu = AtomicInteger(23)
        val pendingWrite = AtomicReference<CompletableDeferred<Unit>?>(null)
        val pendingAnswer = AtomicReference<CompletableDeferred<ByteArray>?>(null)
        var reassembly = NearbyFraming.Reassembly()
        val rxLock = Any()

        val callback = object : BluetoothGattCallback() {
            private fun failAll(err: Throwable) {
                if (!ready.isCompleted) ready.completeExceptionally(err)
                pendingWrite.getAndSet(null)?.completeExceptionally(err)
                pendingAnswer.getAndSet(null)?.completeExceptionally(err)
            }

            override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS || newState == BluetoothProfile.STATE_DISCONNECTED) {
                    failAll(IllegalStateException("The computer went out of Bluetooth range."))
                    return
                }
                if (newState == BluetoothProfile.STATE_CONNECTED) {
                    if (!gatt.requestMtu(512)) {
                        gatt.discoverServices()
                    }
                }
            }

            override fun onMtuChanged(gatt: BluetoothGatt, mtu: Int, status: Int) {
                if (status == BluetoothGatt.GATT_SUCCESS && mtu >= 23) {
                    negotiatedMtu.set(mtu)
                }
                if (!gatt.discoverServices()) {
                    failAll(IllegalStateException("Could not discover Bluetooth pairing service."))
                }
            }

            override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    failAll(IllegalStateException("Could not discover Bluetooth pairing service."))
                    return
                }
                val service = gatt.getService(SERVICE_UUID)
                val pairChar = service?.getCharacteristic(PAIR_CHAR_UUID)
                if (pairChar == null) {
                    failAll(IllegalStateException("Computer is not advertising Sheprd pairing."))
                    return
                }
                gatt.setCharacteristicNotification(pairChar, true)
                val cccd = pairChar.getDescriptor(CCCD_UUID)
                if (cccd == null) {
                    ready.complete(gatt to pairChar)
                    return
                }
                val wrote = writeCccd(gatt, cccd)
                if (!wrote) {
                    failAll(IllegalStateException("Could not enable Bluetooth pairing notifications."))
                }
            }

            override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) {
                if (descriptor.uuid != CCCD_UUID) return
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    failAll(IllegalStateException("Could not subscribe to Bluetooth pairing notifications."))
                    return
                }
                val pairChar = gatt.getService(SERVICE_UUID)?.getCharacteristic(PAIR_CHAR_UUID)
                if (pairChar != null) {
                    ready.complete(gatt to pairChar)
                } else {
                    failAll(IllegalStateException("Bluetooth pairing characteristic missing."))
                }
            }

            override fun onCharacteristicWrite(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                status: Int,
            ) {
                val w = pendingWrite.getAndSet(null)
                if (status == BluetoothGatt.GATT_SUCCESS) {
                    w?.complete(Unit)
                } else {
                    w?.completeExceptionally(IllegalStateException("Bluetooth write failed (status $status)."))
                }
            }

            override fun onCharacteristicChanged(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
            ) {
                if (characteristic.uuid == PAIR_CHAR_UUID) onNotifyBytes(value)
            }

            @Deprecated("Deprecated in API 33")
            @Suppress("DEPRECATION")
            override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic) {
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && characteristic.uuid == PAIR_CHAR_UUID) {
                    onNotifyBytes(characteristic.value ?: ByteArray(0))
                }
            }

            private fun onNotifyBytes(chunk: ByteArray) {
                synchronized(rxLock) {
                    val ans = pendingAnswer.get() ?: return
                    when (val outcome = reassembly.add(chunk)) {
                        NearbyFraming.Outcome.Partial -> Unit
                        is NearbyFraming.Outcome.Complete -> {
                            pendingAnswer.set(null)
                            ans.complete(outcome.message)
                        }
                        NearbyFraming.Outcome.Invalid -> {
                            pendingAnswer.set(null)
                            ans.completeExceptionally(IllegalStateException("Invalid Bluetooth pairing frame."))
                        }
                    }
                }
            }
        }

        val gatt = device.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE)
            ?: run {
                bleExchanging.remove(address)
                throw IllegalStateException("Could not connect to computer over Bluetooth.")
            }

        try {
            val (connectedGatt, pairChar) = withTimeout(15_000L) { ready.await() }

            suspend fun roundTrip(payloadJson: String): ByteArray {
                val ans = CompletableDeferred<ByteArray>()
                synchronized(rxLock) {
                    reassembly = NearbyFraming.Reassembly()
                    pendingAnswer.set(ans)
                }
                val chunkSize = (negotiatedMtu.get() - 3).coerceAtLeast(20)
                val chunks = NearbyFraming.chunks(payloadJson.encodeToByteArray(), chunkSize)
                for (chunk in chunks) {
                    val wrote = CompletableDeferred<Unit>()
                    pendingWrite.set(wrote)
                    val ok = writeCharChunk(connectedGatt, pairChar, chunk)
                    if (!ok) {
                        pendingWrite.set(null)
                        throw IllegalStateException("Could not write to Bluetooth pairing characteristic.")
                    }
                    withTimeout(10_000L) { wrote.await() }
                }
                val response = withTimeout(15_000L) { ans.await() }
                checkBleRefusal(response)
                return response
            }

            val startJson = buildJsonObject {
                put("type", "start")
                put("public_key", sas.publicKey)
            }.toString()
            val hello = SheprdJson.decodeFromString<NearbySas.Hello>(roundTrip(startJson).decodeToString())

            val revealJson = buildJsonObject {
                put("type", "reveal")
                put("session", hello.session)
                put("nonce", sas.nonceText)
            }.toString()
            val reveal = SheprdJson.decodeFromString<NearbySas.Reveal>(roundTrip(revealJson).decodeToString())

            return sas.finish(hello, reveal)
        } finally {
            closeGattQuietly(gatt)
            bleExchanging.remove(address)
        }
    }

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun writeCccd(gatt: BluetoothGatt, cccd: BluetoothGattDescriptor): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            gatt.writeDescriptor(cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE) == BluetoothGatt.GATT_SUCCESS
        } else {
            cccd.value = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
            gatt.writeDescriptor(cccd)
        }
    }

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun writeCharChunk(
        gatt: BluetoothGatt,
        characteristic: BluetoothGattCharacteristic,
        chunk: ByteArray,
    ): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            gatt.writeCharacteristic(
                characteristic,
                chunk,
                BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT,
            ) == BluetoothGatt.GATT_SUCCESS
        } else {
            characteristic.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
            characteristic.value = chunk
            gatt.writeCharacteristic(characteristic)
        }
    }

    private fun checkBleRefusal(data: ByteArray) {
        val obj = runCatching { SheprdJson.parseToJsonElement(data.decodeToString()) as? JsonObject }.getOrNull()
        val err = (obj?.get("error") as? JsonPrimitive)?.content
        if (!err.isNullOrBlank()) throw IllegalStateException(err)
    }

    @SuppressLint("MissingPermission")
    private fun closeGattQuietly(gatt: BluetoothGatt) {
        runCatching { gatt.disconnect() }
        runCatching { gatt.close() }
    }

    @SuppressLint("MissingPermission")
    fun stopBluetoothScan() {
        bleExpiryJob?.cancel()
        bleExpiryJob = null
        val cb = bleCallback
        bleCallback = null
        if (cb != null) {
            runCatching {
                val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
                manager?.adapter?.bluetoothLeScanner?.stopScan(cb)
            }
        }
        bleProbeGatts.values.toList().forEach { closeGattQuietly(it) }
        bleProbeGatts.clear()
        bleProbing.clear()
        bleLastSeenMs.clear()
        bleNextProbeMs.clear()
        bleDevices.clear()
        synchronized(discovered) {
            discovered.values.removeAll { it.route is NearbyComputer.Route.Bluetooth }
            _computers.value = discovered.values.toList()
        }
        _bluetoothState.value = BluetoothScanState.IDLE
    }

    fun stopAll() {
        stopMdns()
        stopBluetoothScan()
    }

    @Serializable
    private data class BleInfoPayload(
        val v: Int = 0,
        val name: String? = null,
        val fp: String? = null,
    )

    companion object {
        private const val TAG = "SheprdNearby"
        private const val BLE_EXPIRY_MS = 10_000L
        private const val BLE_REPROBE_MS = 4_000L
        private val SERVICE_UUID = UUID.fromString(NearbySas.BLE_SERVICE_UUID)
        private val INFO_CHAR_UUID = UUID.fromString(NearbySas.BLE_INFO_CHAR_UUID)
        private val PAIR_CHAR_UUID = UUID.fromString(NearbySas.BLE_PAIR_CHAR_UUID)
        private val CCCD_UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
    }
}
