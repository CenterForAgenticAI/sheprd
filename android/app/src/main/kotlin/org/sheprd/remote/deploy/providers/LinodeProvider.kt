package org.sheprd.remote.deploy.providers

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import org.sheprd.deploy.CpuArch
import org.sheprd.deploy.DigitalOceanCatalog
import org.sheprd.deploy.DigitalOceanConstants
import org.sheprd.deploy.DigitalOceanOAuth
import org.sheprd.deploy.DropletRegion
import org.sheprd.deploy.DropletSize
import org.sheprd.deploy.DropletSummary
import org.sheprd.deploy.ServerCurrency
import org.sheprd.deploy.ServerProvider
import org.sheprd.deploy.ServerProviderOAuth
import org.sheprd.deploy.ServerSshKey
import org.sheprd.model.SheprdJson
import org.sheprd.remote.deploy.CreateServerSpec
import org.sheprd.remote.deploy.ProviderHttp
import org.sheprd.remote.deploy.ServerDeployProvider
import java.util.Base64

class LinodeProvider(
    baseUrl: String = API_BASE,
) : ServerDeployProvider {
    override val kind: ServerProvider = ServerProvider.LINODE
    private val http = ProviderHttp(baseUrl, "Linode")

    override suspend fun fetchCatalog(token: String): DigitalOceanCatalog = withContext(Dispatchers.IO) {
        val tok = http.cleanToken(token)
        val sizes = SheprdJson.decodeFromString<TypesResponse>(http.get("/linode/types?page_size=200", tok))
            .data
            .filter { it.planClass != "gpu" && it.memory >= DropletSize.MIN_MEMORY_MB }
            .map { it.toSize() }
        val regions = SheprdJson.decodeFromString<RegionsResponse>(http.get("/regions?page_size=200", tok))
            .data
            .filter {
                it.status == "ok" &&
                    "Metadata" in it.capabilities &&
                    "Linodes" in it.capabilities
            }
            .map { DropletRegion(it.id, it.label.ifEmpty { it.country.uppercase() }) }
            .sortedBy { it.slug }
            .ifEmpty { DropletRegion.defaultsFor(ServerProvider.LINODE) }
        val keys = runCatching {
            SheprdJson.decodeFromString<KeysResponse>(http.get("/profile/sshkeys?page_size=100", tok))
                .data
                .map { ServerSshKey(it.id.toString(), it.label, "", it.sshKey) }
        }.getOrDefault(emptyList())
        val servers = runCatching {
            SheprdJson.decodeFromString<InstancesResponse>(http.get("/linode/instances?page_size=100", tok))
                .data
                .filter { DigitalOceanConstants.SERVER_TAG in it.tags }
                .map { it.toSummary() }
        }.getOrDefault(emptyList())
        DigitalOceanCatalog(sizes = sizes, regions = regions, sshKeys = keys, droplets = servers)
    }

    override suspend fun createServer(token: String, spec: CreateServerSpec): DropletSummary =
        withContext(Dispatchers.IO) {
            val tok = http.cleanToken(token)
            val gz = ServerProviderOAuth.gzipCloudInit(spec.userData)
            val userDataB64 = Base64.getEncoder().encodeToString(gz)
            val authKeys = spec.sshKeys.mapNotNull { it.publicKey?.trim()?.takeIf(String::isNotEmpty) }
            val rootPass = "Sh9!${DigitalOceanOAuth.randomUrlSafe(24)}aZ"
            val body = SheprdJson.encodeToString(
                CreateBody(
                    label = spec.name,
                    region = spec.region,
                    type = spec.size,
                    image = "linode/ubuntu24.04",
                    rootPass = rootPass,
                    booted = true,
                    tags = listOf(DigitalOceanConstants.SERVER_TAG, DigitalOceanConstants.RELAY_TAG),
                    authorizedKeys = authKeys.takeIf { it.isNotEmpty() },
                    metadata = Metadata(userData = userDataB64),
                ),
            )
            SheprdJson.decodeFromString<RawInstance>(http.post("/linode/instances", body, tok)).toSummary()
        }

    override suspend fun getServer(token: String, id: String): DropletSummary =
        withContext(Dispatchers.IO) {
            val tok = http.cleanToken(token)
            SheprdJson.decodeFromString<RawInstance>(http.get("/linode/instances/$id", tok)).toSummary()
        }

    override suspend fun destroyServer(token: String, id: String) = withContext(Dispatchers.IO) {
        val tok = http.cleanToken(token)
        http.delete("/linode/instances/$id", tok)
    }

    @Serializable private data class TypesResponse(val data: List<RawType> = emptyList())
    @Serializable private data class RegionsResponse(val data: List<RawRegion> = emptyList())
    @Serializable private data class KeysResponse(val data: List<RawKey> = emptyList())
    @Serializable private data class InstancesResponse(val data: List<RawInstance> = emptyList())

    @Serializable private data class RawRegion(
        val id: String,
        val label: String = "",
        val country: String = "",
        val status: String = "",
        val capabilities: List<String> = emptyList(),
    )
    @Serializable private data class RawPrice(val hourly: Double = 0.0, val monthly: Double = 0.0)
    @Serializable private data class RawType(
        val id: String,
        val label: String = "",
        @SerialName("class") val planClass: String = "",
        val memory: Int,
        val vcpus: Int,
        val disk: Int,
        val price: RawPrice = RawPrice(),
    ) {
        fun toSize(): DropletSize {
            val desc = when (planClass) {
                "dedicated" -> "Dedicated CPU"
                "highmem" -> "High Memory"
                "premium" -> "Premium CPU"
                "standard" -> "Shared CPU"
                "nanode" -> "Nanode"
                else -> label
            }
            return DropletSize(
                slug = id,
                memoryMb = memory,
                vcpus = vcpus,
                diskGb = disk / 1024,
                priceMonthly = price.monthly,
                priceHourly = price.hourly,
                regions = emptyList(),
                available = true,
                description = desc,
                currency = ServerCurrency.USD,
                architecture = CpuArch.X86_64,
            )
        }
    }
    @Serializable private data class RawKey(
        val id: Long,
        val label: String,
        @SerialName("ssh_key") val sshKey: String? = null,
    )
    @Serializable private data class RawSpecs(val memory: Int = 0, val vcpus: Int = 0)
    @Serializable private data class RawInstance(
        val id: Long,
        val label: String,
        val status: String,
        val region: String = "",
        val type: String = "",
        val ipv4: List<String> = emptyList(),
        val created: String = "",
        val tags: List<String> = emptyList(),
        val specs: RawSpecs? = null,
    ) {
        fun toSummary(): DropletSummary = DropletSummary(
            provider = ServerProvider.LINODE,
            id = id.toString(),
            name = label,
            status = status,
            region = region,
            sizeSlug = type,
            vcpus = specs?.vcpus ?: 0,
            memoryMb = specs?.memory ?: 0,
            ipv4 = ipv4.firstOrNull { it.isNotEmpty() && it != "0.0.0.0" },
            createdAt = created,
        )
    }
    @Serializable private data class Metadata(@SerialName("user_data") val userData: String)
    @Serializable private data class CreateBody(
        val label: String,
        val region: String,
        val type: String,
        val image: String,
        @SerialName("root_pass") val rootPass: String,
        val booted: Boolean,
        val tags: List<String>,
        @SerialName("authorized_keys") val authorizedKeys: List<String>? = null,
        val metadata: Metadata,
    )

    companion object {
        const val API_BASE = "https://api.linode.com/v4"
    }
}
