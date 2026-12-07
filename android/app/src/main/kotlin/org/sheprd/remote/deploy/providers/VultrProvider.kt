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
import java.util.Base64

class VultrProvider(
    baseUrl: String = API_BASE,
) : ServerDeployProvider {
    override val kind: ServerProvider = ServerProvider.VULTR
    private val http = ProviderHttp(baseUrl, "Vultr")

    override suspend fun fetchCatalog(token: String): DigitalOceanCatalog = withContext(Dispatchers.IO) {
        val tok = http.cleanToken(token)
        val sizes = SheprdJson.decodeFromString<PlansResponse>(http.get("/plans?per_page=500", tok))
            .plans
            .filter { it.ram >= DropletSize.MIN_MEMORY_MB && !it.planType.startsWith("vcg") }
            .map { it.toSize() }
        val regions = SheprdJson.decodeFromString<RegionsResponse>(http.get("/regions?per_page=200", tok))
            .regions
            .map { r ->
                val label = when {
                    r.city.isNotEmpty() && r.country.isNotEmpty() -> "${r.city} (${r.country})"
                    r.city.isNotEmpty() -> r.city
                    else -> r.id
                }
                DropletRegion(r.id, label)
            }
            .sortedBy { it.slug }
            .ifEmpty { DropletRegion.defaultsFor(ServerProvider.VULTR) }
        val keys = runCatching {
            SheprdJson.decodeFromString<KeysResponse>(http.get("/ssh-keys?per_page=200", tok))
                .sshKeys
                .map { ServerSshKey(it.id, it.name, "", it.sshKey) }
        }.getOrDefault(emptyList())
        val servers = runCatching {
            SheprdJson.decodeFromString<InstancesResponse>(
                http.get("/instances?tag=${DigitalOceanConstants.SERVER_TAG}&per_page=100", tok),
            ).instances.map { it.toSummary() }
        }.getOrDefault(emptyList())
        DigitalOceanCatalog(sizes = sizes, regions = regions, sshKeys = keys, droplets = servers)
    }

    override suspend fun createServer(token: String, spec: CreateServerSpec): DropletSummary =
        withContext(Dispatchers.IO) {
            val tok = http.cleanToken(token)
            val osId = resolveUbuntuOsId(tok)
            val keyIds = spec.sshKeys.map { it.id }.takeIf { it.isNotEmpty() }
            val body = SheprdJson.encodeToString(
                CreateBody(
                    region = spec.region,
                    plan = spec.size,
                    osId = osId,
                    label = spec.name,
                    hostname = spec.name,
                    tags = listOf(DigitalOceanConstants.SERVER_TAG, DigitalOceanConstants.RELAY_TAG),
                    sshKeyId = keyIds,
                    userData = Base64.getEncoder().encodeToString(spec.userData.toByteArray(Charsets.UTF_8)),
                ),
            )
            SheprdJson.decodeFromString<InstanceResponse>(http.post("/instances", body, tok)).instance.toSummary()
        }

    override suspend fun getServer(token: String, id: String): DropletSummary =
        withContext(Dispatchers.IO) {
            val tok = http.cleanToken(token)
            SheprdJson.decodeFromString<InstanceResponse>(http.get("/instances/$id", tok)).instance.toSummary()
        }

    override suspend fun destroyServer(token: String, id: String) = withContext(Dispatchers.IO) {
        val tok = http.cleanToken(token)
        http.delete("/instances/$id", tok)
    }

    private fun resolveUbuntuOsId(token: String): Int = runCatching {
        SheprdJson.decodeFromString<OsResponse>(http.get("/os?per_page=200", token))
            .os
            .firstOrNull {
                it.family.equals("ubuntu", ignoreCase = true) &&
                    it.name.contains("24.04") &&
                    it.arch.equals("x64", ignoreCase = true)
            }?.id
    }.getOrNull() ?: FALLBACK_UBUNTU_24_OS_ID

    @Serializable private data class OsResponse(val os: List<RawOs> = emptyList())
    @Serializable private data class RawOs(val id: Int, val name: String = "", val arch: String = "", val family: String = "")
    @Serializable private data class PlansResponse(val plans: List<RawPlan> = emptyList())
    @Serializable private data class RegionsResponse(val regions: List<RawRegion> = emptyList())
    @Serializable private data class KeysResponse(@SerialName("ssh_keys") val sshKeys: List<RawKey> = emptyList())
    @Serializable private data class InstancesResponse(val instances: List<RawInstance> = emptyList())
    @Serializable private data class InstanceResponse(val instance: RawInstance)

    @Serializable private data class RawRegion(val id: String, val city: String = "", val country: String = "")
    @Serializable private data class RawPlan(
        val id: String,
        @SerialName("vcpu_count") val vcpuCount: Int,
        val ram: Int,
        val disk: Int,
        @SerialName("monthly_cost") val monthlyCost: Double,
        @SerialName("hourly_cost") val hourlyCost: Double? = null,
        @SerialName("type") val planType: String = "",
        val locations: List<String> = emptyList(),
    ) {
        fun toSize(): DropletSize {
            val desc = when (planType) {
                "voc-c" -> "CPU Optimized"
                "voc-g" -> "General Purpose"
                "voc-m" -> "Memory Optimized"
                "voc-s" -> "Storage Optimized"
                "vhf" -> "High Frequency"
                "vhp" -> "High Performance"
                "vc2" -> "Regular Cloud"
                else -> planType
            }
            return DropletSize(
                slug = id,
                memoryMb = ram,
                vcpus = vcpuCount,
                diskGb = disk,
                priceMonthly = monthlyCost,
                priceHourly = hourlyCost ?: (monthlyCost / 672.0),
                regions = locations,
                available = true,
                description = desc,
                currency = ServerCurrency.USD,
                architecture = CpuArch.X86_64,
            )
        }
    }
    @Serializable private data class RawKey(
        val id: String,
        val name: String,
        @SerialName("ssh_key") val sshKey: String? = null,
    )
    @Serializable private data class RawInstance(
        val id: String,
        val label: String = "",
        val hostname: String = "",
        val status: String = "",
        val region: String = "",
        val plan: String = "",
        @SerialName("vcpu_count") val vcpuCount: Int = 0,
        val ram: Int = 0,
        @SerialName("main_ip") val mainIp: String = "",
        @SerialName("date_created") val dateCreated: String = "",
    ) {
        fun toSummary(): DropletSummary = DropletSummary(
            provider = ServerProvider.VULTR,
            id = id,
            name = label.ifBlank { hostname.ifBlank { id } },
            status = status,
            region = region,
            sizeSlug = plan,
            vcpus = vcpuCount,
            memoryMb = ram,
            ipv4 = mainIp.takeIf { it.isNotEmpty() && it != "0.0.0.0" },
            createdAt = dateCreated,
        )
    }
    @Serializable private data class CreateBody(
        val region: String,
        val plan: String,
        @SerialName("os_id") val osId: Int,
        val label: String,
        val hostname: String,
        val tags: List<String>,
        @SerialName("sshkey_id") val sshKeyId: List<String>? = null,
        @SerialName("user_data") val userData: String,
    )

    companion object {
        const val API_BASE = "https://api.vultr.com/v2"
        private const val FALLBACK_UBUNTU_24_OS_ID = 2284
    }
}
