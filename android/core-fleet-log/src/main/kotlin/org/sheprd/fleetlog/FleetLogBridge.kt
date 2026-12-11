package org.sheprd.fleetlog

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import org.sheprd.model.SheprdJson

/**
 * Kotlin/JNI bridge to `crates/sheprd-fleet-ffi` (`sheprd_fleet_call` / `sheprd_fleet_free`).
 *
 * When the native shared library (`libsheprd_fleet_ffi.so`, built by `android/tools/build-fleet-ffi.sh`)
 * is packaged in `app/src/main/jniLibs/<abi>/`, calls execute through the exact Rust fleet log reducer
 * so Android replays the signed fleet log with the same rules as macOS, Linux, Windows, and iOS.
 */
object FleetLogNative {
    @Volatile
    private var loaded: Boolean = false

    val isAvailable: Boolean
        get() {
            if (loaded) return true
            return try {
                System.loadLibrary("sheprd_fleet_ffi")
                loaded = true
                true
            } catch (_: UnsatisfiedLinkError) {
                false
            }
        }

    external fun nativeCall(requestJson: ByteArray): ByteArray

    fun call(requestJson: String): String {
        if (!isAvailable) {
            return """{"error":{"kind":"unavailable","message":"libsheprd_fleet_ffi.so not bundled in this build"}}"""
        }
        // A library built without the JNI entry point loads but cannot answer.
        return try {
            nativeCall(requestJson.toByteArray(Charsets.UTF_8)).decodeToString()
        } catch (_: UnsatisfiedLinkError) {
            """{"error":{"kind":"unavailable","message":"libsheprd_fleet_ffi.so has no JNI entry point"}}"""
        }
    }
}

@Serializable
data class FleetMember(
    val id: String,
    val name: String,
    val kind: String = "computer",
    val active: Boolean = true,
    @SerialName("admitted_by") val admittedBy: String? = null,
)

@Serializable
data class FleetView(
    @SerialName("fleet_id") val fleetId: String = "",
    val members: List<FleetMember> = emptyList(),
    val hosts: List<FleetApiHost> = emptyList(),
    val seq: Long = 0L,
)

@Serializable
data class FleetStatus(
    val admitted: Boolean = false,
    val pending: Boolean = false,
    val view: FleetView? = null,
    val error: String? = null,
    val myMemberId: String? = null,
    val throughDevice: String? = null,
    val throughName: String? = null,
    val joinableDevice: String? = null,
    val joinableName: String? = null,
    val joinableFleetId: String? = null,
    val joinableHostCount: Int = 0,
    val linkedHostIds: Set<String> = emptySet(),
    val offers: List<FleetApiHost> = emptyList(),
    val busy: Boolean = false,
    /** What a running add is doing now, shown on the fleet card while [busy]. */
    val step: String? = null,
    val offerDismissed: Boolean = false,
) {
    val summary: String
        get() = when {
            admitted -> {
                val n = view?.members?.size ?: 0
                if (n == 1) "1 member" else "$n members"
            }
            pending -> "Waiting"
            joinableDevice != null -> "Available"
            else -> "Not joined"
        }

    companion object {
        fun parse(json: String): FleetStatus =
            try {
                SheprdJson.decodeFromString(json)
            } catch (_: Exception) {
                FleetStatus(error = "Could not parse fleet status")
            }
    }
}
