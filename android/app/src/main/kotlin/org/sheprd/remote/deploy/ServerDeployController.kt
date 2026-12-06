package org.sheprd.remote.deploy

import android.content.Context
import android.os.Build
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.sheprd.deploy.CodingAgentChoice
import org.sheprd.deploy.DigitalOceanCatalog
import org.sheprd.deploy.DropletSize
import org.sheprd.deploy.DropletSizing
import org.sheprd.deploy.DropletSummary
import org.sheprd.deploy.ServerCloudInit
import org.sheprd.deploy.ServerDeployStep
import org.sheprd.deploy.ServerPreset
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.RelayRecord
import org.sheprd.relay.SavedRelay
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.net.DeviceKey
import java.util.UUID

data class ServerDeployUiState(
    val token: String = "",
    val tokenSaved: Boolean = false,
    val loadingCatalog: Boolean = false,
    val catalog: DigitalOceanCatalog = DigitalOceanCatalog(),
    val preset: ServerPreset = ServerPreset.FAST,
    val selectedSizeSlug: String = ServerPreset.FAST.slug,
    val region: String = "nyc3",
    val serverName: String = ServerCloudInit.defaultServerName("nyc3"),
    val customDomain: String = "",
    val selectedAgents: Set<CodingAgentChoice> = setOf(CodingAgentChoice.CLAUDE),
    val addRelayToPhone: Boolean = true,
    val activeStep: ServerDeployStep? = null,
    val elapsedSeconds: Int = 0,
    val completedServerName: String? = null,
    val completedRelayUrl: String? = null,
    val errorMessage: String? = null,
    val destroyingIds: Set<Long> = emptySet(),
) {
    val isDeploying: Boolean
        get() = activeStep != null

    val availableSizes: List<DropletSize>
        get() {
            val live = DropletSizing.sizesForRegion(catalog.sizes, region)
            return live.ifEmpty { ServerPreset.entries.map { it.fallbackSize() } }
        }

    val selectedSize: DropletSize?
        get() = availableSizes.firstOrNull { it.slug == selectedSizeSlug }
}

/**
 * Coordinates one-tap DigitalOcean full Sheprd server + private relay deployment
 * on Android, keeping all private keys inside Android Keystore / RelayManager
 * and registering the ready server directly into [FleetController].
 */
class ServerDeployController(
    context: Context,
    private val fleet: FleetController,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val tokenStore = DigitalOceanTokenStore(context.applicationContext)
    private val client = DigitalOceanClient()

    private val _ui = MutableStateFlow(ServerDeployUiState())
    val ui: StateFlow<ServerDeployUiState> = _ui.asStateFlow()

    private var deployJob: Job? = null
    private var timerJob: Job? = null
    private var loadedInitial = false

    fun loadSavedTokenIfNeeded() {
        if (loadedInitial) return
        loadedInitial = true
        val saved = tokenStore.load() ?: return
        _ui.update { it.copy(token = saved, tokenSaved = true) }
        refreshCatalog()
    }

    fun updateToken(value: String) {
        _ui.update { it.copy(token = value, errorMessage = null) }
    }

    fun updateServerName(value: String) {
        _ui.update { it.copy(serverName = value) }
    }

    fun updateCustomDomain(value: String) {
        _ui.update { it.copy(customDomain = value) }
    }

    fun toggleAddRelay(enabled: Boolean) {
        _ui.update { it.copy(addRelayToPhone = enabled) }
    }

    fun toggleAgent(agent: CodingAgentChoice) {
        _ui.update { cur ->
            val next = if (agent in cur.selectedAgents) cur.selectedAgents - agent else cur.selectedAgents + agent
            cur.copy(selectedAgents = next)
        }
    }

    fun selectPreset(preset: ServerPreset) {
        _ui.update { cur ->
            val resolved = DropletSizing.resolveForRegion(preset.slug, cur.region, cur.catalog.sizes) ?: preset.slug
            cur.copy(preset = preset, selectedSizeSlug = resolved)
        }
    }

    fun selectSize(slug: String) {
        _ui.update { it.copy(selectedSizeSlug = slug) }
    }

    fun selectRegion(region: String) {
        _ui.update { cur ->
            val resolved = DropletSizing.resolveForRegion(cur.selectedSizeSlug, region, cur.catalog.sizes)
                ?: cur.selectedSizeSlug
            cur.copy(
                region = region,
                selectedSizeSlug = resolved,
                serverName = ServerCloudInit.defaultServerName(region),
            )
        }
    }

    fun saveTokenAndRefresh() {
        val raw = _ui.value.token.trim()
        if (raw.isEmpty()) {
            _ui.update { it.copy(errorMessage = "Enter a valid DigitalOcean API token.") }
            return
        }
        _ui.update { it.copy(loadingCatalog = true, errorMessage = null) }
        scope.launch {
            runCatching {
                val cleaned = client.cleanToken(raw)
                val catalog = client.fetchCatalog(cleaned)
                tokenStore.save(cleaned)
                cleaned to catalog
            }.onSuccess { (cleaned, catalog) ->
                applyCatalog(cleaned, catalog, saved = true)
            }.onFailure { err ->
                _ui.update { it.copy(loadingCatalog = false, errorMessage = err.message ?: "Failed to load account.") }
            }
        }
    }

    fun refreshCatalog() {
        val raw = _ui.value.token.trim()
        if (raw.isEmpty()) return
        _ui.update { it.copy(loadingCatalog = true, errorMessage = null) }
        scope.launch {
            runCatching { client.fetchCatalog(raw) }
                .onSuccess { catalog -> applyCatalog(raw, catalog, saved = _ui.value.tokenSaved) }
                .onFailure { err ->
                    _ui.update { it.copy(loadingCatalog = false, errorMessage = err.message ?: "Failed to load account.") }
                }
        }
    }

    fun forgetToken() {
        tokenStore.clear()
        _ui.update {
            it.copy(
                token = "",
                tokenSaved = false,
                catalog = DigitalOceanCatalog(),
                errorMessage = null,
            )
        }
    }

    fun deploy() {
        val snap = _ui.value
        if (snap.isDeploying) return

        // Immediate synchronous feedback before any network call.
        _ui.update {
            it.copy(
                activeStep = ServerDeployStep.CreatingDroplet,
                elapsedSeconds = 0,
                completedServerName = null,
                completedRelayUrl = null,
                errorMessage = null,
            )
        }
        startTimer()

        deployJob = scope.launch {
            try {
                val token = client.cleanToken(snap.token)
                tokenStore.save(token)
                _ui.update { it.copy(token = token, tokenSaved = true) }

                // Generate device & relay keys locally; private halves NEVER leave Android.
                val deviceKey = DeviceKey.create()
                val deviceId = UUID.randomUUID().toString().replace("-", "")
                val relayKeys = fleet.relayManager.createEphemeralKeys()
                val relayPub = relayKeys.wirePublic()

                val serverName = ServerCloudInit.normalizeServerName(
                    snap.serverName.ifBlank { ServerCloudInit.defaultServerName(snap.region) },
                )
                val customDomain = ServerCloudInit.normalizeDomain(snap.customDomain.ifBlank { null })
                val sizeSlug = DropletSizing.resolveForRegion(snap.selectedSizeSlug, snap.region, snap.catalog.sizes)
                    ?: throw DigitalOceanApiException("Selected droplet size is unavailable in ${snap.region}.")

                val listenToken = ServerCloudInit.randomSecret()
                val bootstrapSecret = ServerCloudInit.randomSecret()
                val userData = ServerCloudInit.render(
                    ServerCloudInit.Params(
                        serverName = serverName,
                        customDomain = customDomain,
                        listenToken = listenToken,
                        bootstrapSecret = bootstrapSecret,
                        phone = ServerCloudInit.PhoneEnrollment(
                            deviceId = deviceId,
                            name = Build.MODEL.ifBlank { "Android" },
                            publicKey = deviceKey.publicKeyBase64Url,
                            dial = relayPub.dial,
                            tunnel = relayPub.tunnel,
                        ),
                        agents = CodingAgentChoice.entries.filter { it in snap.selectedAgents },
                    ),
                )

                val created = client.createDroplet(
                    token = token,
                    name = serverName,
                    region = snap.region,
                    size = sizeSlug,
                    sshKeys = snap.catalog.sshKeys.map { it.id },
                    userData = userData,
                )

                _ui.update { it.copy(activeStep = ServerDeployStep.WaitingForIp(created.name)) }
                val active = client.waitForPublicIp(token, created.id)
                val ip = active.ipv4 ?: throw DigitalOceanApiException("No public IP assigned.")
                val relayUrl = customDomain?.let { "https://$it" }
                    ?: "https://${ip.replace('.', '-')}.sslip.io"

                _ui.update { it.copy(activeStep = ServerDeployStep.BootingAndInstalling(ip, relayUrl)) }
                val info = client.pollBootstrap(relayUrl, bootstrapSecret) {
                    _ui.update { it.copy(activeStep = ServerDeployStep.WaitingForServer(ip, relayUrl)) }
                }

                _ui.update { it.copy(activeStep = ServerDeployStep.Connecting) }
                val fingerprint = Fingerprint.parse(info.fingerprint)
                    ?: throw DigitalOceanApiException("Invalid server fingerprint.")
                val finalDeviceId = info.device ?: deviceId
                fleet.relayManager.saveKeys(finalDeviceId, relayKeys)
                val computer = Computer(
                    device = finalDeviceId,
                    name = info.computer,
                    origins = emptyList(),
                    fingerprint = fingerprint,
                    keyKind = deviceKey.kind,
                    keyRef = deviceKey.keyRef,
                    relay = RelayRecord(
                        route = info.route,
                        identity = info.identity,
                        relays = info.relays.ifEmpty { listOf(relayUrl) },
                    ),
                )
                fleet.addComputer(computer)

                if (snap.addRelayToPhone) {
                    fleet.repository.updateSettings { settings ->
                        if (settings.relays.any { it.endpoint.equals(relayUrl, ignoreCase = true) }) {
                            settings
                        } else {
                            settings.copy(
                                relays = settings.relays + SavedRelay(
                                    endpoint = relayUrl,
                                    name = info.computer,
                                    region = snap.region,
                                ),
                            )
                        }
                    }
                }

                _ui.update { cur ->
                    cur.copy(
                        catalog = cur.catalog.copy(droplets = listOf(active) + cur.catalog.droplets),
                        completedServerName = info.computer,
                        completedRelayUrl = relayUrl,
                    )
                }
                finishDeploy()
            } catch (_: CancellationException) {
                finishDeploy()
            } catch (err: Exception) {
                _ui.update { it.copy(errorMessage = err.message ?: "Deployment failed.") }
                finishDeploy()
            }
        }
    }

    fun cancelDeploy() {
        deployJob?.cancel()
        deployJob = null
        finishDeploy()
    }

    fun destroyDroplet(droplet: DropletSummary) {
        if (droplet.id in _ui.value.destroyingIds) return
        val token = _ui.value.token.trim()
        if (token.isEmpty()) return
        _ui.update { it.copy(destroyingIds = it.destroyingIds + droplet.id, errorMessage = null) }
        scope.launch {
            runCatching { client.destroyDroplet(token, droplet.id) }
                .onSuccess {
                    _ui.update { cur ->
                        cur.copy(
                            destroyingIds = cur.destroyingIds - droplet.id,
                            catalog = cur.catalog.copy(
                                droplets = cur.catalog.droplets.filterNot { it.id == droplet.id },
                            ),
                        )
                    }
                }
                .onFailure { err ->
                    _ui.update { cur ->
                        cur.copy(
                            destroyingIds = cur.destroyingIds - droplet.id,
                            errorMessage = err.message ?: "Failed to destroy droplet.",
                        )
                    }
                }
        }
    }

    private fun applyCatalog(token: String, catalog: DigitalOceanCatalog, saved: Boolean) {
        _ui.update { cur ->
            val nextRegion = if (catalog.regions.any { it.slug == cur.region }) {
                cur.region
            } else {
                catalog.regions.firstOrNull()?.slug ?: cur.region
            }
            val nextSize = DropletSizing.resolveForRegion(cur.selectedSizeSlug, nextRegion, catalog.sizes)
                ?: cur.selectedSizeSlug
            cur.copy(
                token = token,
                tokenSaved = saved,
                loadingCatalog = false,
                catalog = catalog,
                region = nextRegion,
                selectedSizeSlug = nextSize,
                errorMessage = null,
            )
        }
    }

    private fun startTimer() {
        timerJob?.cancel()
        timerJob = scope.launch {
            while (isActive) {
                delay(1_000)
                _ui.update { it.copy(elapsedSeconds = it.elapsedSeconds + 1) }
            }
        }
    }

    private fun finishDeploy() {
        timerJob?.cancel()
        timerJob = null
        _ui.update { it.copy(activeStep = null) }
    }
}
