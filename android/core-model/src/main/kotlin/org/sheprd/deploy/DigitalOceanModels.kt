package org.sheprd.deploy

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlin.math.abs

object DigitalOceanConstants {
    const val API_BASE = "https://api.digitalocean.com/v2"
    const val TOKENS_URL = "https://cloud.digitalocean.com/account/api/tokens"
    const val SERVER_TAG = "sheprd-server"
    const val RELAY_TAG = "sheprd-relay"
    const val DROPLET_IMAGE = "ubuntu-24-04-x64"
}

enum class ServerProvider(
    val id: String,
    val displayName: String,
    val instanceNoun: String,
    val defaultRegion: String,
    val tokensUrl: String,
    val oauthAppsUrl: String?,
    val tokenPlaceholder: String,
    val tokenHint: String,
    val supportsArchChoice: Boolean,
    val supportsOAuth: Boolean,
    val currency: ServerCurrency,
) {
    DIGITALOCEAN(
        id = "digitalocean",
        displayName = "DigitalOcean",
        instanceNoun = "droplet",
        defaultRegion = "nyc3",
        tokensUrl = "https://cloud.digitalocean.com/account/api/tokens",
        oauthAppsUrl = null,
        tokenPlaceholder = "dop_v1_…",
        tokenHint = "Paste a DigitalOcean Personal Access Token with Read & Write scopes.",
        supportsArchChoice = false,
        supportsOAuth = true,
        currency = ServerCurrency.USD,
    ),
    HETZNER(
        id = "hetzner",
        displayName = "Hetzner",
        instanceNoun = "server",
        defaultRegion = "nbg1",
        tokensUrl = "https://console.hetzner.cloud",
        oauthAppsUrl = null,
        tokenPlaceholder = "Hetzner project API token…",
        tokenHint = "Hetzner Cloud has no OAuth API. Create a Read & Write token in Hetzner Console (Project → Security → API Tokens).",
        supportsArchChoice = true,
        supportsOAuth = false,
        currency = ServerCurrency.EUR,
    ),
    LINODE(
        id = "linode",
        displayName = "Linode",
        instanceNoun = "Linode",
        defaultRegion = "us-east",
        tokensUrl = "https://cloud.linode.com/profile/tokens",
        oauthAppsUrl = "https://cloud.linode.com/profile/clients",
        tokenPlaceholder = "Linode personal access token…",
        tokenHint = "Paste a Linode Personal Access Token with Linodes (Read/Write) and Account (Read Only) scopes.",
        supportsArchChoice = false,
        supportsOAuth = true,
        currency = ServerCurrency.USD,
    ),
    VULTR(
        id = "vultr",
        displayName = "Vultr",
        instanceNoun = "instance",
        defaultRegion = "ewr",
        tokensUrl = "https://my.vultr.com/settings/#settingsapi",
        oauthAppsUrl = "https://my.vultr.com/settings/#settingsapi",
        tokenPlaceholder = "Vultr API key…",
        tokenHint = "Paste a Vultr API key. Enable Allow All IPv4/IPv6 in Vultr API Access Control for mobile use.",
        supportsArchChoice = false,
        supportsOAuth = true,
        currency = ServerCurrency.USD,
    ),
}

enum class ServerCurrency(val symbol: String) {
    USD("$"),
    EUR("€"),
}

enum class CpuArch(val label: String) {
    X86_64("x86"),
    ARM64("ARM64"),
}

enum class ArchFilter(val label: String) {
    ALL("All"),
    ARM64("ARM64 (Ampere)"),
    X86_64("x86 (Dedicated)"),
    ;

    fun matches(arch: CpuArch): Boolean = when (this) {
        ALL -> true
        ARM64 -> arch == CpuArch.ARM64
        X86_64 -> arch == CpuArch.X86_64
    }
}

/**
 * Instant 1-tap beefy presets (4 vCPU up to 64 vCPU), mapped across
 * DigitalOcean, Hetzner (both ARM64 and x86 Dedicated), Linode, and Vultr.
 */
enum class ServerPreset(
    val slug: String,
    val title: String,
    val vcpus: Int,
    val memoryGb: Int,
    val diskGb: Int,
    val estMonthlyUsd: Int,
) {
    STANDARD("s-4vcpu-8gb", "Standard", 4, 8, 160, 48),
    FAST("c-8", "Fast", 8, 16, 100, 168),
    HEAVY("c-16", "Heavy", 16, 32, 200, 336),
    MONSTER("c-32", "Monster", 32, 64, 400, 672),
    ULTRA("c-48", "Ultra", 48, 96, 600, 1008),
    MAX("c-60", "Max", 60, 120, 750, 1260),
    ;

    fun slugFor(provider: ServerProvider, arch: ArchFilter = ArchFilter.ALL): String = when (provider) {
        ServerProvider.DIGITALOCEAN -> slug
        ServerProvider.HETZNER -> when (arch) {
            ArchFilter.ARM64 -> when (this) {
                STANDARD -> "cax21"
                FAST -> "cax31"
                HEAVY, MONSTER, ULTRA, MAX -> "cax41"
            }
            ArchFilter.X86_64 -> when (this) {
                STANDARD -> "cpx31"
                FAST -> "ccx23"
                HEAVY -> "ccx33"
                MONSTER -> "ccx43"
                ULTRA -> "ccx53"
                MAX -> "ccx63"
            }
            ArchFilter.ALL -> when (this) {
                STANDARD -> "cax21"
                FAST -> "cax31"
                HEAVY -> "cax41"
                MONSTER -> "ccx43"
                ULTRA -> "ccx53"
                MAX -> "ccx63"
            }
        }
        ServerProvider.LINODE -> when (this) {
            STANDARD -> "g6-standard-4"
            FAST -> "g6-dedicated-8"
            HEAVY -> "g6-dedicated-16"
            MONSTER -> "g6-dedicated-32"
            ULTRA -> "g6-dedicated-48"
            MAX -> "g6-dedicated-64"
        }
        ServerProvider.VULTR -> when (this) {
            STANDARD -> "vc2-4c-8gb"
            FAST -> "voc-c-8c-16gb-150s-amd"
            HEAVY -> "voc-c-16c-32gb-300s-amd"
            MONSTER -> "voc-c-32c-64gb-600s-amd"
            ULTRA -> "voc-c-48c-96gb-900s-amd"
            MAX -> "voc-c-64c-128gb-1200s-amd"
        }
    }

    fun fallbackSize(
        provider: ServerProvider = ServerProvider.DIGITALOCEAN,
        arch: ArchFilter = ArchFilter.ALL,
    ): DropletSize {
        val s = slugFor(provider, arch)
        return when (provider) {
            ServerProvider.DIGITALOCEAN -> DropletSize(
                slug = s,
                memoryMb = memoryGb * 1024,
                vcpus = vcpus,
                diskGb = diskGb,
                priceMonthly = estMonthlyUsd.toDouble(),
                priceHourly = estMonthlyUsd.toDouble() / 672.0,
                regions = emptyList(),
                available = true,
                description = if (this == STANDARD) "Basic" else "CPU-Optimized",
                currency = ServerCurrency.USD,
                architecture = CpuArch.X86_64,
            )
            ServerProvider.HETZNER -> {
                data class Spec(val v: Int, val m: Int, val d: Int, val p: Double, val desc: String)
                val sp = when (s) {
                    "cax21" -> Spec(4, 8, 80, 6.49, "Ampere ARM64")
                    "cax31" -> Spec(8, 16, 160, 12.49, "Ampere ARM64")
                    "cax41" -> Spec(16, 32, 320, 24.49, "Ampere ARM64")
                    "cpx31" -> Spec(4, 8, 160, 13.49, "Shared x86")
                    "ccx23" -> Spec(4, 16, 160, 24.49, "Dedicated x86")
                    "ccx33" -> Spec(8, 32, 240, 48.49, "Dedicated x86")
                    "ccx43" -> Spec(16, 64, 360, 96.49, "Dedicated x86")
                    "ccx53" -> Spec(32, 128, 600, 192.49, "Dedicated x86")
                    else -> Spec(48, 192, 960, 288.49, "Dedicated x86")
                }
                DropletSize(
                    slug = s,
                    memoryMb = sp.m * 1024,
                    vcpus = sp.v,
                    diskGb = sp.d,
                    priceMonthly = sp.p,
                    priceHourly = sp.p / 672.0,
                    regions = emptyList(),
                    available = true,
                    description = sp.desc,
                    currency = ServerCurrency.EUR,
                    architecture = if (s.startsWith("cax")) CpuArch.ARM64 else CpuArch.X86_64,
                )
            }
            ServerProvider.LINODE -> {
                data class Spec(val v: Int, val m: Int, val d: Int, val p: Double, val desc: String)
                val sp = when (this) {
                    STANDARD -> Spec(4, 8, 160, 48.0, "Shared CPU")
                    FAST -> Spec(8, 16, 320, 144.0, "Dedicated CPU")
                    HEAVY -> Spec(16, 32, 640, 288.0, "Dedicated CPU")
                    MONSTER -> Spec(32, 64, 1280, 576.0, "Dedicated CPU")
                    ULTRA -> Spec(48, 96, 1920, 864.0, "Dedicated CPU")
                    MAX -> Spec(64, 128, 2500, 1152.0, "Dedicated CPU")
                }
                DropletSize(
                    slug = s,
                    memoryMb = sp.m * 1024,
                    vcpus = sp.v,
                    diskGb = sp.d,
                    priceMonthly = sp.p,
                    priceHourly = sp.p / 730.0,
                    regions = emptyList(),
                    available = true,
                    description = sp.desc,
                    currency = ServerCurrency.USD,
                    architecture = CpuArch.X86_64,
                )
            }
            ServerProvider.VULTR -> {
                data class Spec(val v: Int, val m: Int, val d: Int, val p: Double, val desc: String)
                val sp = when (this) {
                    STANDARD -> Spec(4, 8, 160, 48.0, "Regular Cloud")
                    FAST -> Spec(8, 16, 150, 160.0, "CPU Optimized")
                    HEAVY -> Spec(16, 32, 300, 320.0, "CPU Optimized")
                    MONSTER -> Spec(32, 64, 600, 640.0, "CPU Optimized")
                    ULTRA -> Spec(48, 96, 900, 960.0, "CPU Optimized")
                    MAX -> Spec(64, 128, 1200, 1280.0, "CPU Optimized")
                }
                DropletSize(
                    slug = s,
                    memoryMb = sp.m * 1024,
                    vcpus = sp.v,
                    diskGb = sp.d,
                    priceMonthly = sp.p,
                    priceHourly = sp.p / 672.0,
                    regions = emptyList(),
                    available = true,
                    description = sp.desc,
                    currency = ServerCurrency.USD,
                    architecture = CpuArch.X86_64,
                )
            }
        }
    }
}

@Serializable
data class DropletSize(
    val slug: String,
    @SerialName("memory") val memoryMb: Int,
    val vcpus: Int,
    @SerialName("disk") val diskGb: Int,
    @SerialName("price_monthly") val priceMonthly: Double,
    @SerialName("price_hourly") val priceHourly: Double,
    val regions: List<String> = emptyList(),
    val available: Boolean = true,
    val description: String = "",
    val currency: ServerCurrency = ServerCurrency.USD,
    val architecture: CpuArch = CpuArch.X86_64,
) {
    val memoryGb: Int
        get() = (memoryMb + 512) / 1024

    fun availableIn(region: String): Boolean =
        available && (regions.isEmpty() || region in regions)

    val tier: String
        get() = description.takeIf { it.isNotBlank() } ?: when {
            slug.startsWith("c-") || slug.startsWith("c2-") -> "CPU-Optimized"
            slug.startsWith("g-") || slug.startsWith("gd-") -> "General Purpose"
            slug.startsWith("m-") || slug.startsWith("m3-") || slug.startsWith("m6-") -> "Memory-Optimized"
            slug.startsWith("so-") || slug.startsWith("so1_5-") -> "Storage-Optimized"
            slug.startsWith("gpu-") -> "GPU"
            else -> "Basic"
        }

    val displayLabel: String
        get() {
            val sym = currency.symbol
            val archSuffix = if (architecture == CpuArch.ARM64) " · ARM64" else ""
            return String.format(
                java.util.Locale.US,
                "%d vCPU · %d GB · %d GB NVMe%s (%s%.2f/hr · %s%.0f/mo)",
                vcpus,
                memoryGb,
                diskGb,
                archSuffix,
                sym,
                priceHourly,
                sym,
                priceMonthly,
            )
        }

    companion object {
        const val MIN_MEMORY_MB = 2048
    }
}

object DropletSizing {
    fun sizesForRegion(
        sizes: List<DropletSize>,
        region: String,
        arch: ArchFilter = ArchFilter.ALL,
    ): List<DropletSize> =
        sizes
            .filter {
                it.memoryMb >= DropletSize.MIN_MEMORY_MB &&
                    it.availableIn(region) &&
                    arch.matches(it.architecture)
            }
            .sortedWith(
                compareBy<DropletSize>({ it.vcpus }, { it.memoryMb }, { it.priceMonthly }, { it.slug }),
            )

    fun resolveForRegion(
        desiredSlug: String,
        region: String,
        liveSizes: List<DropletSize>,
        provider: ServerProvider = ServerProvider.DIGITALOCEAN,
        arch: ArchFilter = ArchFilter.ALL,
    ): String? {
        if (liveSizes.isEmpty()) return desiredSlug
        var available = sizesForRegion(liveSizes, region, arch)
        if (available.isEmpty() && arch != ArchFilter.ALL) {
            available = sizesForRegion(liveSizes, region, ArchFilter.ALL)
        }
        if (available.isEmpty()) return null
        if (available.any { it.slug == desiredSlug }) return desiredSlug
        val target = liveSizes.firstOrNull { it.slug == desiredSlug }?.let { it.vcpus to it.memoryMb }
            ?: ServerPreset.entries.firstOrNull {
                it.slugFor(provider, arch) == desiredSlug || it.slugFor(provider, ArchFilter.ALL) == desiredSlug
            }?.let {
                val fb = it.fallbackSize(provider, arch)
                fb.vcpus to fb.memoryMb
            }
            ?: (8 to (16 * 1024))
        return available.minWithOrNull(
            compareBy<DropletSize>(
                { abs(it.vcpus - target.first) * 4 + abs(it.memoryMb - target.second) / 1024 },
                { it.priceMonthly },
            ),
        )?.slug
    }
}

@Serializable
data class DropletRegion(
    val slug: String,
    val name: String,
    val available: Boolean = true,
) {
    companion object {
        val defaults: List<DropletRegion>
            get() = defaultsFor(ServerProvider.DIGITALOCEAN)

        fun defaultsFor(provider: ServerProvider): List<DropletRegion> = when (provider) {
            ServerProvider.DIGITALOCEAN -> listOf(
                DropletRegion("nyc3", "New York 3"),
                DropletRegion("sfo3", "San Francisco 3"),
                DropletRegion("nyc1", "New York 1"),
                DropletRegion("atl1", "Atlanta 1"),
                DropletRegion("tor1", "Toronto 1"),
                DropletRegion("lon1", "London 1"),
                DropletRegion("ams3", "Amsterdam 3"),
                DropletRegion("fra1", "Frankfurt 1"),
                DropletRegion("sgp1", "Singapore 1"),
                DropletRegion("blr1", "Bangalore 1"),
                DropletRegion("syd1", "Sydney 1"),
            )
            ServerProvider.HETZNER -> listOf(
                DropletRegion("nbg1", "Nuremberg (EU)"),
                DropletRegion("fsn1", "Falkenstein (EU)"),
                DropletRegion("hel1", "Helsinki (EU)"),
                DropletRegion("ash", "Ashburn (US East)"),
                DropletRegion("hil", "Hillsboro (US West)"),
                DropletRegion("sin", "Singapore (APAC)"),
            )
            ServerProvider.LINODE -> listOf(
                DropletRegion("us-east", "Newark, NJ"),
                DropletRegion("us-ord", "Chicago, IL"),
                DropletRegion("us-sea", "Seattle, WA"),
                DropletRegion("us-lax", "Los Angeles, CA"),
                DropletRegion("eu-central", "Frankfurt, DE"),
                DropletRegion("eu-west", "London, UK"),
                DropletRegion("ap-south", "Singapore, SG"),
                DropletRegion("ap-northeast", "Tokyo, JP"),
                DropletRegion("ap-southeast", "Sydney, AU"),
            )
            ServerProvider.VULTR -> listOf(
                DropletRegion("ewr", "New Jersey (US East)"),
                DropletRegion("ord", "Chicago (US Central)"),
                DropletRegion("sjc", "Silicon Valley (US West)"),
                DropletRegion("sea", "Seattle (US West)"),
                DropletRegion("lhr", "London (UK)"),
                DropletRegion("ams", "Amsterdam (NL)"),
                DropletRegion("fra", "Frankfurt (DE)"),
                DropletRegion("sgp", "Singapore (SG)"),
                DropletRegion("nrt", "Tokyo (JP)"),
                DropletRegion("syd", "Sydney (AU)"),
            )
        }
    }
}

@Serializable
data class ServerSshKey(
    val id: String,
    val name: String,
    val fingerprint: String = "",
    val publicKey: String? = null,
)

data class DropletSummary(
    val provider: ServerProvider = ServerProvider.DIGITALOCEAN,
    val id: String,
    val name: String,
    val status: String,
    val region: String,
    val sizeSlug: String,
    val vcpus: Int,
    val memoryMb: Int,
    val ipv4: String?,
    val createdAt: String,
) {
    val memoryGb: Int
        get() = (memoryMb + 512) / 1024

    val relayUrl: String?
        get() = ipv4?.let { "https://${it.replace('.', '-')}.sslip.io" }

    val isReady: Boolean
        get() {
            val s = status.lowercase()
            val ok = s == "active" || s == "running"
            val ip = ipv4
            return ok && !ip.isNullOrEmpty() && ip != "0.0.0.0"
        }
}

data class DigitalOceanCatalog(
    val sizes: List<DropletSize> = emptyList(),
    val regions: List<DropletRegion> = DropletRegion.defaults,
    val sshKeys: List<ServerSshKey> = emptyList(),
    val droplets: List<DropletSummary> = emptyList(),
)

enum class CodingAgentChoice(val key: String, val label: String) {
    CLAUDE("claude", "Claude Code"),
    CODEX("codex", "Codex"),
    OPENCODE("opencode", "OpenCode"),
    GEMINI("gemini", "Gemini CLI"),
    COPILOT("copilot", "Copilot"),
    PI("pi", "Pi"),
    KIMI("kimi", "Kimi Code"),
}

@Serializable
data class ServerBootstrapInfo(
    val computer: String,
    val relay: String,
    val fingerprint: String,
    val route: String,
    val identity: String,
    val relays: List<String> = emptyList(),
    val device: String? = null,
)

enum class BootstrapStepState {
    PENDING,
    RUNNING,
    DONE,
    FAILED,
    UNKNOWN;

    companion object {
        fun parse(raw: String): BootstrapStepState = when (raw) {
            "pending" -> PENDING
            "running" -> RUNNING
            "done" -> DONE
            "failed" -> FAILED
            else -> UNKNOWN
        }
    }
}

@Serializable
data class BootstrapStep(
    val id: String,
    val label: String,
    val state: String = "pending",
) {
    val parsedState: BootstrapStepState
        get() = BootstrapStepState.parse(state)
}

@Serializable
data class ServerBootstrapStatus(
    val phase: String,
    val message: String = "",
    val progress: Int = 0,
    val steps: List<BootstrapStep> = emptyList(),
    val error: String? = null,
)

sealed interface ServerDeployStep {
    val title: String
    val progress: Float
    val bootstrapStatus: ServerBootstrapStatus?
        get() = null

    data class CreatingServer(val provider: ServerProvider) : ServerDeployStep {
        override val title: String = "Creating ${provider.displayName} ${provider.instanceNoun}…"
        override val progress: Float = 0.14f
    }

    data class WaitingForIp(val name: String) : ServerDeployStep {
        override val title: String = "Waiting for $name public IP…"
        override val progress: Float = 0.28f
    }

    data class BootingAndInstalling(
        val ip: String,
        val relayUrl: String,
        override val bootstrapStatus: ServerBootstrapStatus? = null,
    ) : ServerDeployStep {
        override val title: String
            get() = bootstrapStatus?.message?.trim()?.takeIf { it.isNotEmpty() }
                ?: "Installing Sheprd & relay on $ip…"
        override val progress: Float
            get() = bootstrapStatus?.let {
                0.30f + 0.62f * (it.progress.coerceIn(0, 100) / 100f)
            } ?: 0.42f
    }

    data class WaitingForServer(
        val ip: String,
        val relayUrl: String,
        override val bootstrapStatus: ServerBootstrapStatus? = null,
    ) : ServerDeployStep {
        override val title: String
            get() = bootstrapStatus?.message?.trim()?.takeIf { it.isNotEmpty() }
                ?: "Relay is online — finishing Sheprd startup…"
        override val progress: Float
            get() = bootstrapStatus?.let {
                maxOf(0.75f, 0.30f + 0.62f * (it.progress.coerceIn(0, 100) / 100f))
            } ?: 0.82f
    }

    data object Connecting : ServerDeployStep {
        override val title: String = "Saving encrypted tunnel & connecting…"
        override val progress: Float = 0.94f
    }
}
