package org.sheprd.remote.net

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.Context
import android.os.Build
import android.util.Log
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.model.SheprdJson
import org.sheprd.nearby.NearbyFraming
import org.sheprd.nearby.NearbySas
import java.security.SecureRandom
import java.security.cert.X509Certificate
import java.util.UUID
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

/**
 * Runs the two-step Nearby SAS commitment exchange (`start` -> `reveal`) over either:
 * 1. Bluetooth LE (`pair` GATT characteristic `8D5498FD-CFE2-4D2C-99E9-1FDBC2D83892`)
 * 2. Local HTTPS (`/api/nearby/start` and `/api/nearby/reveal`), matching iOS `NearbyClient`.
 */
object NearbyPairingClient {
    private const val TAG = "SheprdNearbyPair"
    private const val MAX_HTTP_RESPONSE_BYTES = NearbyFraming.MAX_MESSAGE.toLong()
    private val SERVICE_UUID = UUID.fromString(NearbySas.BLE_SERVICE_UUID)
    private val PAIR_CHAR_UUID = UUID.fromString(NearbySas.BLE_PAIR_CHAR_UUID)
    private val CCCD_UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
    private val JSON_MEDIA = "application/json; charset=utf-8".toMediaType()

    private class MissingPairingServiceException : IllegalStateException("Computer is not offering Bluetooth pairing.")

    @SuppressLint("MissingPermission")
    suspend fun exchangeOverBluetooth(
        context: Context,
        address: String,
        sas: NearbySas,
    ): NearbySas.Result = withTimeoutOrNull(25_000L) {
        var lastError: Throwable? = null
        for (attempt in 1..2) {
            try {
                return@withTimeoutOrNull exchangeOverBluetoothOnce(context, address, sas)
            } catch (e: MissingPairingServiceException) {
                lastError = e
                if (attempt == 1) {
                    Log.w(TAG, "BLE pairing service missing on attempt 1 (possible stale GATT cache); retrying")
                    delay(450)
                }
            }
        }
        throw lastError ?: MissingPairingServiceException()
    } ?: error("Timed out connecting to the computer over Bluetooth.")

    @SuppressLint("MissingPermission")
    private suspend fun exchangeOverBluetoothOnce(
        context: Context,
        address: String,
        sas: NearbySas,
    ): NearbySas.Result {
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
            ?: error("Bluetooth is not available on this device.")
        val adapter = manager.adapter ?: error("Bluetooth is not available on this device.")
        if (!adapter.isEnabled) error("Turn on Bluetooth to pair nearby.")
        val device = adapter.getRemoteDevice(address)

        val ready = CompletableDeferred<BluetoothGattCharacteristic>()
        val writeLock = Any()
        var mtuChunkSize = 20
        var pendingWrite: CompletableDeferred<Unit>? = null
        var pendingReply: CompletableDeferred<ByteArray>? = null
        var reassembly = NearbyFraming.Reassembly()

        fun failAll(cause: Throwable) {
            ready.completeExceptionally(cause)
            synchronized(writeLock) {
                pendingWrite?.completeExceptionally(cause)
                pendingWrite = null
                pendingReply?.completeExceptionally(cause)
                pendingReply = null
            }
        }

        fun onNotifyBytes(uuid: UUID, bytes: ByteArray) {
            if (uuid != PAIR_CHAR_UUID) return
            val completed: ByteArray?
            val invalid: Boolean
            synchronized(writeLock) {
                when (val outcome = reassembly.add(bytes)) {
                    NearbyFraming.Outcome.Partial -> {
                        completed = null
                        invalid = false
                    }
                    is NearbyFraming.Outcome.Complete -> {
                        completed = outcome.message
                        invalid = false
                    }
                    NearbyFraming.Outcome.Invalid -> {
                        completed = null
                        invalid = true
                    }
                }
            }
            if (invalid) {
                failAll(IllegalStateException("Malformed Bluetooth pairing frame"))
            } else if (completed != null) {
                val reply = synchronized(writeLock) {
                    pendingReply.also { pendingReply = null }
                }
                reply?.complete(completed)
            }
        }

        val callback = object : BluetoothGattCallback() {
            override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    failAll(IllegalStateException("Bluetooth connection failed (status $status)."))
                    return
                }
                when (newState) {
                    BluetoothProfile.STATE_CONNECTED -> {
                        Log.d(TAG, "BLE connected to $address; requesting MTU")
                        val requested = runCatching { gatt.requestMtu(512) }.getOrDefault(false)
                        if (!requested) {
                            val started = runCatching { gatt.discoverServices() }.getOrDefault(false)
                            if (!started) failAll(IllegalStateException("Could not start Bluetooth service discovery."))
                        }
                    }
                    BluetoothProfile.STATE_DISCONNECTED -> {
                        failAll(IllegalStateException("The computer disconnected during Bluetooth pairing."))
                    }
                }
            }

            override fun onMtuChanged(gatt: BluetoothGatt, mtu: Int, status: Int) {
                if (status == BluetoothGatt.GATT_SUCCESS && mtu > 23) {
                    mtuChunkSize = (mtu - 3).coerceIn(20, 509)
                }
                Log.d(TAG, "BLE MTU=$mtu (chunk=$mtuChunkSize); discovering services")
                val started = runCatching { gatt.discoverServices() }.getOrDefault(false)
                if (!started) failAll(IllegalStateException("Could not start Bluetooth service discovery."))
            }

            override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    failAll(IllegalStateException("Could not discover Bluetooth pairing service ($status)."))
                    return
                }
                val pairChar = gatt.getService(SERVICE_UUID)?.getCharacteristic(PAIR_CHAR_UUID)
                if (pairChar == null) {
                    Log.w(TAG, "BLE services discovered (${gatt.services.size}) without Sheprd pair characteristic")
                    failAll(MissingPairingServiceException())
                    return
                }
                if (!gatt.setCharacteristicNotification(pairChar, true)) {
                    failAll(IllegalStateException("Could not subscribe to Bluetooth pairing updates."))
                    return
                }
                val cccd = pairChar.getDescriptor(CCCD_UUID)
                if (cccd == null) {
                    ready.complete(pairChar)
                    return
                }
                val ok = writeDescriptorCompat(gatt, cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
                if (!ok) {
                    failAll(IllegalStateException("Could not enable Bluetooth pairing notifications."))
                }
            }

            override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    failAll(IllegalStateException("Bluetooth pairing notification setup failed ($status)."))
                    return
                }
                val pairChar = gatt.getService(SERVICE_UUID)?.getCharacteristic(PAIR_CHAR_UUID)
                if (pairChar != null) {
                    ready.complete(pairChar)
                } else {
                    failAll(IllegalStateException("Bluetooth pairing characteristic disappeared."))
                }
            }

            override fun onCharacteristicWrite(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                status: Int,
            ) {
                val waiter = synchronized(writeLock) { pendingWrite.also { pendingWrite = null } }
                if (status == BluetoothGatt.GATT_SUCCESS) {
                    waiter?.complete(Unit)
                } else {
                    waiter?.completeExceptionally(IllegalStateException("Bluetooth write failed ($status)."))
                }
            }

            override fun onCharacteristicChanged(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
            ) {
                onNotifyBytes(characteristic.uuid, value)
            }

            @Suppress("DEPRECATION")
            @Deprecated("Deprecated in API 33")
            override fun onCharacteristicChanged(
                gatt: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
            ) {
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                    onNotifyBytes(characteristic.uuid, characteristic.value ?: ByteArray(0))
                }
            }
        }

        val gatt = device.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE)
            ?: error("Could not connect to computer over Bluetooth.")

        try {
            val pairChar = ready.await()

            suspend fun roundTrip(payloadJson: String): ByteArray {
                val reply = CompletableDeferred<ByteArray>()
                synchronized(writeLock) {
                    reassembly = NearbyFraming.Reassembly()
                    pendingReply = reply
                }
                val chunks = NearbyFraming.chunks(payloadJson.toByteArray(Charsets.UTF_8), mtuChunkSize)
                for (chunk in chunks) {
                    val wrote = CompletableDeferred<Unit>()
                    synchronized(writeLock) { pendingWrite = wrote }
                    val started = writeCharacteristicCompat(gatt, pairChar, chunk)
                    if (!started) {
                        synchronized(writeLock) { pendingWrite = null }
                        error("Failed to send Bluetooth pairing packet.")
                    }
                    wrote.await()
                }
                val raw = reply.await()
                val text = raw.decodeToString()
                val maybeErr = runCatching {
                    SheprdJson.decodeFromString<JsonObject>(text)["error"]?.jsonPrimitive?.contentOrNull
                }.getOrNull()
                if (maybeErr != null) error(maybeErr)
                return raw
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
            runCatching { gatt.disconnect() }
            runCatching { gatt.close() }
        }
    }

    /**
     * Runs `/api/nearby/start` and `/api/nearby/reveal` over LAN HTTPS.
     * Nothing here is trusted until the 6-digit SAS code matches; the subsequent claim
     * pins `result.fingerprint`.
     */
    suspend fun exchangeOverNetwork(
        host: String,
        port: Int,
        sas: NearbySas,
    ): NearbySas.Result = withContext(Dispatchers.IO) {
        val origin = formatOrigin(host, port)
        val client = codeAuthHttpClient

        fun post(path: String, body: String): String {
            val req = Request.Builder()
                .url("$origin$path")
                .post(body.toRequestBody(JSON_MEDIA))
                .build()
            client.newCall(req).execute().use { resp ->
                val text = readBoundedBody(resp.body, MAX_HTTP_RESPONSE_BYTES)
                if (!resp.isSuccessful) {
                    if (resp.code == 409) {
                        error("Open Remote Control → Pair Device on the computer first.")
                    }
                    val detail = runCatching {
                        SheprdJson.decodeFromString<JsonObject>(text)["error"]?.jsonPrimitive?.contentOrNull
                    }.getOrNull()
                    error(detail ?: "Nearby pairing failed (HTTP ${resp.code}).")
                }
                return text
            }
        }

        val startBody = buildJsonObject { put("public_key", sas.publicKey) }.toString()
        val hello = SheprdJson.decodeFromString<NearbySas.Hello>(post("/api/nearby/start", startBody))

        val revealBody = buildJsonObject {
            put("session", hello.session)
            put("nonce", sas.nonceText)
        }.toString()
        val reveal = SheprdJson.decodeFromString<NearbySas.Reveal>(post("/api/nearby/reveal", revealBody))

        sas.finish(hello, reveal)
    }

    private fun readBoundedBody(body: okhttp3.ResponseBody?, maxBytes: Long): String {
        if (body == null) return ""
        val source = body.source()
        if (source.request(maxBytes + 1) || source.buffer.size > maxBytes) {
            error("Nearby pairing response exceeded $maxBytes bytes.")
        }
        return source.buffer.readUtf8()
    }

    fun formatOrigin(host: String, port: Int): String {
        val clean = host.substringBefore('%')
        val formattedHost = if (':' in clean && !clean.startsWith('[')) "[$clean]" else clean
        return "https://$formattedHost:$port"
    }

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun writeCharacteristicCompat(
        gatt: BluetoothGatt,
        characteristic: BluetoothGattCharacteristic,
        value: ByteArray,
    ): Boolean = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        gatt.writeCharacteristic(characteristic, value, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT) ==
            android.bluetooth.BluetoothStatusCodes.SUCCESS
    } else {
        characteristic.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
        characteristic.value = value
        gatt.writeCharacteristic(characteristic)
    }

    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION")
    private fun writeDescriptorCompat(
        gatt: BluetoothGatt,
        descriptor: BluetoothGattDescriptor,
        value: ByteArray,
    ): Boolean = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        gatt.writeDescriptor(descriptor, value) == android.bluetooth.BluetoothStatusCodes.SUCCESS
    } else {
        descriptor.value = value
        gatt.writeDescriptor(descriptor)
    }

    /** Shared client accepting any cert solely for the SAS-code-authenticated `/api/nearby/{start,reveal}` calls. */
    private val codeAuthHttpClient: OkHttpClient by lazy {
        val trustAll = object : X509TrustManager {
            override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {}
            override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {}
            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
        }
        val ssl = SSLContext.getInstance("TLS").apply {
            init(null, arrayOf(trustAll), SecureRandom())
        }
        OkHttpClient.Builder()
            .sslSocketFactory(ssl.socketFactory, trustAll)
            .hostnameVerifier { _, _ -> true }
            .connectTimeout(8, TimeUnit.SECONDS)
            .readTimeout(12, TimeUnit.SECONDS)
            .writeTimeout(10, TimeUnit.SECONDS)
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
    }
}
