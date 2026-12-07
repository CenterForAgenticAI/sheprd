package org.sheprd.remote.deploy.providers

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import org.sheprd.deploy.CpuArch
import org.sheprd.deploy.DigitalOceanCatalog
import org.sheprd.deploy.DigitalOceanConstants
import org.sheprd.deploy.DropletRegion
import org.sheprd.deploy.DropletSize
import org.sheprd.deploy.DropletSummary
import org.sheprd.deploy.ServerCurrency
import org.sheprd.deploy.ServerProvider
import org.sheprd.deploy.ServerSshKey
import org.sheprd.model.SheprdJson
import org.sheprd.remote.deploy.CreateServerSpec
import org.sheprd.remote.deploy.ProviderHttp
import org.sheprd.remote.deploy.ServerDeployProvider
import kotlin.math.roundToInt

class HetznerProvider(
    baseUrl: String = API_BASE,
) : ServerDeployProvider {
    override val kind: ServerProvider = ServerProvider.HETZNER
    private val http = ProviderHttp(baseUrl, "Hetzner")

    override suspend fun fetchCatalog(token: String): DigitalOceanCatalog = withContext(Dispatchers.IO) {
        val tok = http.cleanToken(token)
        val types = SheprdJson.decodeFromString<TypesResponse>(http.get("/server_types?per_page=100", tok))
            .serverTypes
            .filter { !it.deprecated }
            .map { it.toSize() }
        val regions = SheprdJson.decodeFromString<LocationsResponse>(http.get("/locations?per_page=100", tok))
            .locations
            .map { DropletRegion(it.name, it.description.ifEmpty { it.city.ifEmpty { it.name } }) }
            .sortedBy { it.slug }
            .ifEmpty { DropletRegion.defaultsFor(ServerProvider.HETZNER) }
        val keys = runCatching {
            SheprdJson.decodeFromString<KeysResponse>(http.get("/ssh_keys?per_page=100", tok))
                .sshKeys
                .map { ServerSshKey(it.id.toString(), it.name, it.fingerprint, it.publicKey) }
        }.getOrDefault(emptyList())
        val servers = runCatching {
            SheprdJson.decodeFromString<ServersResponse>(
                http.get("/servers?label_selector=${DigitalOceanConstants.SERVER_TAG}%3Dtrue&per_page=100", tok),
            ).servers.map { it.toSummary() }
        }.getOrDefault(emptyList())
        DigitalOceanCatalog(sizes = types, regions = regions, sshKeys = keys, droplets = servers)
    }

    override suspend fun createServer(token: String, spec: CreateServerSpec): DropletSummary =
        withContext(Dispatchers.IO) {
            val tok = http.cleanToken(token)
            val body = SheprdJson.encodeToString(
                CreateBody(
                    name = spec.name,
                    serverType = spec.size,
                    location = spec.region,
                    image = "ubuntu-24.04",
                    startAfterCreate = true,
                    publicNet = PublicNet(enableIpv4 = true, enableIpv6 = true),
                    labels = mapOf(
                        DigitalOceanConstants.SERVER_TAG to "true",
                        DigitalOceanConstants.RELAY_TAG to "true",
                    ),
                    sshKeys = spec.sshKeys.mapNotNull { it.id.toLongOrNull() },
                    userData = spec.userData,
                ),
            )
            SheprdJson.decodeFromString<ServerResponse>(http.post("/servers", body, tok)).server.toSummary()
        }

    override suspend fun getServer(token: String, id: String): DropletSummary =
        withContext(Dispatchers.IO) {
            val tok = http.cleanToken(token)
            SheprdJson.decodeFromString<ServerResponse>(http.get("/servers/$id", tok)).server.toSummary()
        }

    override suspend fun destroyServer(token: String, id: String) = withContext(Dispatchers.IO) {
        val tok = http.cleanToken(token)
        http.delete("/servers/$id", tok)
    }

    @Serializable private data class TypesResponse(@SerialName("server_types") val serverTypes: List<RawType> = emptyList())
    @Serializable private data class LocationsResponse(val locations: List<RawLocation> = emptyList())
    @Serializable private data class KeysResponse(@SerialName("ssh_keys") val sshKeys: List<RawKey> = emptyList())
    @Serializable private data class ServersResponse(val servers: List<RawServer> = emptyList())
    @Serializable private data class ServerResponse(val server: RawServer)

    @Serializable private data class RawLocation(val name: String, val description: String = "", val city: String = "")
    @Serializable private data class RawPriceAmt(val net: String = "", val gross: String = "") {
        fun value(): Double = net.toDoubleOrNull() ?: gross.toDoubleOrNull() ?: 0.0
    }
    @Serializable private data class RawPrice(
        val location: String,
        @SerialName("price_hourly") val priceHourly: RawPriceAmt = RawPriceAmt(),
        @SerialName("price_monthly") val priceMonthly: RawPriceAmt = RawPriceAmt(),
    )
    @Serializable private data class RawType(
        val name: String,
        val description: String = "",
        val cores: Int,
        val memory: Double,
        val disk: Int,
        val deprecated: Boolean = false,
        val architecture: String = "x86",
        @SerialName("cpu_type") val cpuType: String = "",
        val prices: List<RawPrice> = emptyList(),
    ) {
        fun toSize(): DropletSize {
            val arch = if (architecture.equals("arm", ignoreCase = true)) CpuArch.ARM64 else CpuArch.X86_64
            val first = prices.firstOrNull()
            val desc = when {
                arch == CpuArch.ARM64 -> "Ampere ARM64"
                cpuType == "dedicated" -> "Dedicated x86"
                cpuType == "shared" -> "Shared x86"
                else -> description
            }
            return DropletSize(
                slug = name,
                memoryMb = (memory * 1024.0).roundToInt(),
                vcpus = cores,
                diskGb = disk,
                priceMonthly = first?.priceMonthly?.value() ?: 0.0,
                priceHourly = first?.priceHourly?.value() ?: 0.0,
                regions = prices.map { it.location },
                available = prices.isNotEmpty(),
                description = desc,
                currency = ServerCurrency.EUR,
                architecture = arch,
            )
        }
    }
    @Serializable private data class RawKey(
        val id: Long,
        val name: String,
        val fingerprint: String = "",
        @SerialName("public_key") val publicKey: String? = null,
    )
    @Serializable private data class RawServer(
        val id: Long,
        val name: String,
        val status: String,
        val created: String = "",
        val datacenter: RawDc? = null,
        @SerialName("server_type") val serverType: RawSummaryType? = null,
        @SerialName("public_net") val publicNet: RawPublicNet? = null,
    ) {
        @Serializable data class RawDc(val location: RawLocName? = null)
        @Serializable data class RawLocName(val name: String)
        @Serializable data class RawSummaryType(val name: String, val cores: Int = 0, val memory: Double = 0.0)
        @Serializable data class RawPublicNet(val ipv4: RawIp? = null)
        @Serializable data class RawIp(val ip: String = "")
        fun toSummary(): DropletSummary = DropletSummary(
            provider = ServerProvider.HETZNER,
            id = id.toString(),
            name = name,
            status = status,
            region = datacenter?.location?.name.orEmpty(),
            sizeSlug = serverType?.name.orEmpty(),
            vcpus = serverType?.cores ?: 0,
            memoryMb = ((serverType?.memory ?: 0.0) * 1024.0).roundToInt(),
            ipv4 = publicNet?.ipv4?.ip?.takeIf { it.isNotEmpty() },
            createdAt = created,
        )
    }
    @Serializable private data class PublicNet(
        @SerialName("enable_ipv4") val enableIpv4: Boolean,
        @SerialName("enable_ipv6") val enableIpv6: Boolean,
    )
    @Serializable private data class CreateBody(
        val name: String,
        @SerialName("server_type") val serverType: String,
        val location: String,
        val image: String,
        @SerialName("start_after_create") val startAfterCreate: Boolean,
        @SerialName("public_net") val publicNet: PublicNet,
        val labels: Map<String, String>,
        @SerialName("ssh_keys") val sshKeys: List<Long>,
        @SerialName("user_data") val userData: String,
    )

    companion object {
        const val API_BASE = "https://api.hetzner.cloud/v1"
    }
}
