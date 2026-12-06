package org.sheprd.remote.deploy

import android.content.Context
import android.net.Uri
import android.os.Build
import androidx.browser.customtabs.CustomTabsIntent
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
import org.sheprd.deploy.DigitalOceanOAuth
import org.sheprd.deploy.DigitalOceanPendingOAuth
import org.sheprd.deploy.DigitalOceanStoredAuth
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
    val signedInWithOAuth: Boolean = false,
    val signingIn: Boolean = false,
    val loadingCatalog: Boolean = false,
    val catalog: DigitalOceanCatalog = DigitalOceanCatalog(),
    val preset: ServerPreset = ServerPreset.FAST,
    val selectedSizeSlug: String = ServerPreset.FAST.slug,
    val region: String = "nyc3",
    val serverName: String = ServerCloudInit.defaultServerName("nyc3"),
    val customDomain: String = "",
    val selectedAgents: Set<CodingAgentChoice> = setOf(CodingAgentChoice.CLAUDE, CodingAgentChoice.CODEX),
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

    val hasAccount: Boolean
        get() = tokenSaved || token.isNotBlank()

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
 * on Android, using in-app Chrome Custom Tabs OAuth 2.0 PKCE + DCR (with PAT
 * fallback), keeping all private keys inside Android Keystore / RelayManager,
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

    private var storedAuth: DigitalOceanStoredAuth? = null
    private var pendingOAuth: DigitalOceanPendingOAuth? = null
    private var deployJob: Job? = null
    private var timerJob: Job? = null
    private var loadedInitial = false

    fun loadSavedTokenIfNeeded() {
        if (loadedInitial) return
        loadedInitial = true
        val auth = DigitalOceanStoredAuth.decodeStored(tokenStore.load()) ?: return
        storedAuth = auth
        _ui.update {
            it.copy(
                token = if (auth.isOAuth) "" else auth.bearer,
                tokenSaved = true,
                signedInWithOAuth = auth.isOAuth,
            )
        }
        refreshCatalog()
    }

    /** Starts in-app DigitalOcean OAuth 2.0 PKCE sign-in via Chrome Custom Tabs. */
    fun signInWithDigitalOcean(context: Context) {
        if (_ui.value.signingIn || _ui.value.isDeploying) return
        _ui.update { it.copy(signingIn = true, errorMessage = null) }
        scope.launch {
            runCatching {
                val clientId = client.registerPublicOAuthClient()
                val state = DigitalOceanOAuth.randomUrlSafe(16)
                val verifier = DigitalOceanOAuth.randomUrlSafe(32)
                val challenge = DigitalOceanOAuth.pkceChallenge(verifier)
                val authorizeUrl = DigitalOceanOAuth.buildAuthorizeUrl(
                    clientId = clientId,
                    state = state,
                    challenge = challenge,
                )
                DigitalOceanPendingOAuth(
                    clientId = clientId,
                    redirectUri = DigitalOceanOAuth.MOBILE_REDIRECT_URI,
                    state = state,
                    codeVerifier = verifier,
                    authorizeUrl = authorizeUrl,
                )
            }.onSuccess { pending ->
                pendingOAuth = pending
                runCatching {
                    CustomTabsIntent.Builder().build().launchUrl(context, Uri.parse(pending.authorizeUrl))
                }.onFailure { err ->
                    pendingOAuth = null
                    _ui.update {
                        it.copy(
                            signingIn = false,
                            errorMessage = err.message ?: "Could not open DigitalOcean sign-in.",
                        )
                    }
                }
            }.onFailure { err ->
                _ui.update {
                    it.copy(
                        signingIn = false,
                        errorMessage = err.message ?: "DigitalOcean sign-in failed.",
                    )
                }
            }
        }
    }

    /** Completes the PKCE code exchange when `herdr-remote://oauth/digitalocean` returns. */
    fun handleOAuthCallback(callbackUrl: String) {
        val pending = pendingOAuth ?: return
        pendingOAuth = null
        val codeResult = DigitalOceanOAuth.parseCallback(callbackUrl, pending.state)
        val code = codeResult.getOrElse { err ->
            _ui.update { it.copy(signingIn = false, errorMessage = err.message ?: "Sign-in failed.") }
            return
        }
        _ui.update { it.copy(loadingCatalog = true, errorMessage = null) }
        scope.launch {
            runCatching {
                val tokens = client.exchangeOAuthCode(
                    clientId = pending.clientId,
                    code = code,
                    redirectUri = pending.redirectUri,
                    codeVerifier = pending.codeVerifier,
                )
                val auth = DigitalOceanStoredAuth.OAuth(tokens)
                tokenStore.save(auth.encodeStored())
                storedAuth = auth
                val catalog = client.fetchCatalog(tokens.accessToken)
                auth to catalog
            }.onSuccess { (_, catalog) ->
                _ui.update { it.copy(signingIn = false, signedInWithOAuth = true) }
                applyCatalog(token = "", catalog = catalog, saved = true)
            }.onFailure { err ->
                _ui.update {
                    it.copy(
                        signingIn = false,
                        loadingCatalog = false,
                        errorMessage = err.message ?: "DigitalOcean sign-in failed.",
                    )
                }
            }
        }
    }

    private suspend fun resolveBearerToken(): String {
        val current = storedAuth
        if (current != null) {
            return when (current) {
                is DigitalOceanStoredAuth.PersonalToken -> client.cleanToken(current.token)
                is DigitalOceanStoredAuth.OAuth -> {
                    val refreshToken = current.tokens.refreshToken
                    if (current.tokens.isExpiring() && refreshToken != null) {
                        val refreshed = client.refreshOAuthToken(
                            current.tokens.clientId,
                            refreshToken,
                        )
                        val updated = DigitalOceanStoredAuth.OAuth(refreshed)
                        tokenStore.save(updated.encodeStored())
                        storedAuth = updated
                        refreshed.accessToken
                    } else {
                        current.tokens.accessToken
                    }
                }
            }
        }
        val cleaned = client.cleanToken(_ui.value.token)
        val auth = DigitalOceanStoredAuth.PersonalToken(cleaned)
        tokenStore.save(auth.encodeStored())
        storedAuth = auth
        return cleaned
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
                val auth = DigitalOceanStoredAuth.PersonalToken(cleaned)
                tokenStore.save(auth.encodeStored())
                storedAuth = auth
                cleaned to catalog
            }.onSuccess { (cleaned, catalog) ->
                _ui.update { it.copy(signedInWithOAuth = false) }
                applyCatalog(cleaned, catalog, saved = true)
            }.onFailure { err ->
                _ui.update { it.copy(loadingCatalog = false, errorMessage = err.message ?: "Failed to load account.") }
            }
        }
    }

    fun refreshCatalog() {
        if (!_ui.value.hasAccount) return
        _ui.update { it.copy(loadingCatalog = true, errorMessage = null) }
        scope.launch {
            runCatching {
                val bearer = resolveBearerToken()
                client.fetchCatalog(bearer)
            }
                .onSuccess { catalog -> applyCatalog(_ui.value.token, catalog, saved = _ui.value.tokenSaved) }
                .onFailure { err ->
                    _ui.update { it.copy(loadingCatalog = false, errorMessage = err.message ?: "Failed to load account.") }
                }
        }
    }

    fun forgetToken() {
        val old = storedAuth
        storedAuth = null
        pendingOAuth = null
        tokenStore.clear()
        _ui.update {
            it.copy(
                token = "",
                tokenSaved = false,
                signedInWithOAuth = false,
                signingIn = false,
                catalog = DigitalOceanCatalog(),
                errorMessage = null,
            )
        }
        if (old is DigitalOceanStoredAuth.OAuth) {
            scope.launch { client.revokeOAuthToken(old.tokens.accessToken) }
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
                val token = resolveBearerToken()
                _ui.update { it.copy(tokenSaved = true) }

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
                val info = client.pollBootstrap(
                    relayUrl = relayUrl,
                    bootstrapSecret = bootstrapSecret,
                    onRelayUp = {
                        _ui.update { cur ->
                            cur.copy(
                                activeStep = ServerDeployStep.WaitingForServer(
                                    ip = ip,
                                    relayUrl = relayUrl,
                                    bootstrapStatus = cur.activeStep?.bootstrapStatus,
                                ),
                            )
                        }
                    },
                    onStatus = { status ->
                        _ui.update { cur ->
                            val next = if (cur.activeStep is ServerDeployStep.WaitingForServer) {
                                ServerDeployStep.WaitingForServer(ip, relayUrl, status)
                            } else {
                                ServerDeployStep.BootingAndInstalling(ip, relayUrl, status)
                            }
                            cur.copy(activeStep = next)
                        }
                    },
                )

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
        if (!_ui.value.hasAccount) return
        _ui.update { it.copy(destroyingIds = it.destroyingIds + droplet.id, errorMessage = null) }
        scope.launch {
            runCatching {
                val bearer = resolveBearerToken()
                client.destroyDroplet(bearer, droplet.id)
            }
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
