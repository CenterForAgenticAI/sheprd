package org.sheprd.remote.deploy

import android.content.Context
import android.net.Uri
import android.os.Build
import androidx.browser.customtabs.CustomTabsIntent
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.deploy.ArchFilter
import org.sheprd.deploy.CodingAgentChoice
import org.sheprd.deploy.DigitalOceanCatalog
import org.sheprd.deploy.DigitalOceanOAuth
import org.sheprd.deploy.DigitalOceanPendingOAuth
import org.sheprd.deploy.DigitalOceanStoredAuth
import org.sheprd.deploy.DropletRegion
import org.sheprd.deploy.DropletSize
import org.sheprd.deploy.DropletSizing
import org.sheprd.deploy.DropletSummary
import org.sheprd.deploy.ProviderOAuthAvailability
import org.sheprd.deploy.ProviderPendingOAuth
import org.sheprd.deploy.ServerCloudInit
import org.sheprd.deploy.ServerDeployStep
import org.sheprd.deploy.ServerPreset
import org.sheprd.deploy.ServerProvider
import org.sheprd.deploy.ServerProviderOAuth
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.RelayRecord
import org.sheprd.relay.SavedRelay
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.net.DeviceKey
import java.util.UUID

data class ServerDeployUiState(
    val provider: ServerProvider = ServerProvider.DIGITALOCEAN,
    val archFilter: ArchFilter = ArchFilter.ALL,
    val token: String = "",
    val tokenSaved: Boolean = false,
    val signedInWithOAuth: Boolean = false,
    val signingIn: Boolean = false,
    val loadingCatalog: Boolean = false,
    val catalog: DigitalOceanCatalog = DigitalOceanCatalog(),
    val preset: ServerPreset = ServerPreset.FAST,
    val selectedSizeSlug: String = ServerPreset.FAST.slugFor(ServerProvider.DIGITALOCEAN, ArchFilter.ALL),
    val region: String = ServerProvider.DIGITALOCEAN.defaultRegion,
    val serverName: String = ServerCloudInit.defaultServerName(ServerProvider.DIGITALOCEAN.defaultRegion),
    val customDomain: String = "",
    val selectedAgents: Set<CodingAgentChoice> = setOf(CodingAgentChoice.CLAUDE, CodingAgentChoice.CODEX),
    val addRelayToPhone: Boolean = true,
    val activeStep: ServerDeployStep? = null,
    val elapsedSeconds: Int = 0,
    val completedServerName: String? = null,
    val completedRelayUrl: String? = null,
    val errorMessage: String? = null,
    val destroyingIds: Set<String> = emptySet(),
) {
    val isDeploying: Boolean
        get() = activeStep != null

    val hasAccount: Boolean
        get() = tokenSaved || token.isNotBlank()

    val oauthAvailability: ProviderOAuthAvailability
        get() = ServerProviderOAuth.availability(provider)

    val availableSizes: List<DropletSize>
        get() {
            val live = DropletSizing.sizesForRegion(catalog.sizes, region, archFilter)
            return live.ifEmpty { ServerPreset.entries.map { it.fallbackSize(provider, archFilter) } }
        }

    val selectedSize: DropletSize?
        get() = availableSizes.firstOrNull { it.slug == selectedSizeSlug }
}

/**
 * Coordinates one-tap full Sheprd server + private relay deployment on Android
 * across DigitalOcean, Hetzner Cloud (ARM64 + x86), Linode (Akamai), and Vultr.
 */
class ServerDeployController(
    context: Context,
    private val fleet: FleetController,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val tokenStore = ProviderTokenStore(context.applicationContext)
    private val digitalOceanClient = DigitalOceanClient()
    private val vultrOAuth = VultrOAuthHttp()

    private val _ui = MutableStateFlow(ServerDeployUiState())
    val ui: StateFlow<ServerDeployUiState> = _ui.asStateFlow()

    private var storedAuth: DigitalOceanStoredAuth? = null
    private var pendingOAuth: ProviderPendingOAuth? = null
    private var signInJob: Job? = null
    private var signInGeneration = 0L
    private var customTabLaunched = false
    private var deployJob: Job? = null
    private var deployGeneration = 0L
    private var timerJob: Job? = null
    private var loadedInitial = false

    private fun providerClient(provider: ServerProvider): ServerDeployProvider =
        ServerDeployProviders.clientFor(provider, digitalOceanClient)

    fun loadSavedTokenIfNeeded() {
        if (loadedInitial) return
        loadedInitial = true
        loadSavedTokenFor(_ui.value.provider)
    }

    private fun loadSavedTokenFor(provider: ServerProvider) {
        val auth = DigitalOceanStoredAuth.decodeStored(tokenStore.load(provider))
        storedAuth = auth
        if (auth == null) return
        _ui.update {
            it.copy(
                token = if (auth.isOAuth) "" else auth.bearer,
                tokenSaved = true,
                signedInWithOAuth = auth.isOAuth,
            )
        }
        refreshCatalog()
    }

    fun selectProvider(next: ServerProvider) {
        if (_ui.value.provider == next || _ui.value.isDeploying) return
        cancelSignIn()
        storedAuth = null
        val defaultRegion = next.defaultRegion
        _ui.update {
            it.copy(
                provider = next,
                archFilter = ArchFilter.ALL,
                token = "",
                tokenSaved = false,
                signedInWithOAuth = false,
                loadingCatalog = false,
                catalog = DigitalOceanCatalog(regions = DropletRegion.defaultsFor(next)),
                preset = ServerPreset.FAST,
                selectedSizeSlug = ServerPreset.FAST.slugFor(next, ArchFilter.ALL),
                region = defaultRegion,
                serverName = ServerCloudInit.defaultServerName(defaultRegion),
                errorMessage = null,
                destroyingIds = emptySet(),
            )
        }
        loadSavedTokenFor(next)
    }

    fun selectArchFilter(next: ArchFilter) {
        if (_ui.value.archFilter == next || _ui.value.isDeploying) return
        _ui.update { cur ->
            val desired = cur.preset.slugFor(cur.provider, next)
            val resolved = DropletSizing.resolveForRegion(
                desired,
                cur.region,
                cur.catalog.sizes,
                cur.provider,
                next,
            ) ?: desired
            cur.copy(archFilter = next, selectedSizeSlug = resolved)
        }
    }

    /** Starts in-app OAuth 2.0 sign-in via Chrome Custom Tabs (DigitalOcean, Linode, Vultr). */
    fun signInWithOAuth(context: Context) {
        val provider = _ui.value.provider
        if (_ui.value.signingIn || _ui.value.isDeploying) return
        signInJob?.cancel()
        val gen = ++signInGeneration
        customTabLaunched = false
        _ui.update { it.copy(signingIn = true, errorMessage = null) }
        signInJob = scope.launch {
            runCatching {
                when (provider) {
                    ServerProvider.DIGITALOCEAN -> {
                        val clientId = digitalOceanClient.registerPublicOAuthClient()
                        val state = DigitalOceanOAuth.randomUrlSafe(16)
                        val verifier = DigitalOceanOAuth.randomUrlSafe(32)
                        val challenge = DigitalOceanOAuth.pkceChallenge(verifier)
                        val authorizeUrl = DigitalOceanOAuth.buildAuthorizeUrl(
                            clientId = clientId,
                            state = state,
                            challenge = challenge,
                        )
                        ProviderPendingOAuth.DigitalOcean(
                            DigitalOceanPendingOAuth(
                                clientId = clientId,
                                redirectUri = DigitalOceanOAuth.MOBILE_REDIRECT_URI,
                                state = state,
                                codeVerifier = verifier,
                                authorizeUrl = authorizeUrl,
                            ),
                        )
                    }
                    ServerProvider.LINODE -> {
                        val clientId = ServerProviderOAuth.clientId(ServerProvider.LINODE)
                            ?: throw DigitalOceanApiException("Linode OAuth client ID is not configured.")
                        val state = DigitalOceanOAuth.randomUrlSafe(16)
                        val url = ServerProviderOAuth.buildLinodeAuthorizeUrl(clientId = clientId, state = state)
                        ProviderPendingOAuth.Linode(clientId = clientId, state = state, authorizeUrl = url)
                    }
                    ServerProvider.VULTR -> {
                        val clientId = ServerProviderOAuth.clientId(ServerProvider.VULTR)
                            ?: throw DigitalOceanApiException("Vultr OAuth client ID is not configured.")
                        val state = DigitalOceanOAuth.randomUrlSafe(16)
                        val verifier = DigitalOceanOAuth.randomUrlSafe(32)
                        val challenge = DigitalOceanOAuth.pkceChallenge(verifier)
                        val url = ServerProviderOAuth.buildVultrAuthorizeUrl(
                            clientId = clientId,
                            state = state,
                            codeChallenge = challenge,
                        )
                        ProviderPendingOAuth.Vultr(
                            clientId = clientId,
                            redirectUri = ServerProviderOAuth.VULTR_MOBILE_REDIRECT_URI,
                            state = state,
                            codeVerifier = verifier,
                            authorizeUrl = url,
                        )
                    }
                    ServerProvider.HETZNER -> throw DigitalOceanApiException(
                        "Hetzner Cloud does not support OAuth; use an API token.",
                    )
                }
            }.onSuccess { pending ->
                if (signInGeneration != gen) return@launch
                pendingOAuth = pending
                customTabLaunched = true
                runCatching {
                    CustomTabsIntent.Builder().build().launchUrl(context, Uri.parse(pending.authorizeUrl))
                }.onFailure { err ->
                    if (signInGeneration != gen) return@launch
                    pendingOAuth = null
                    customTabLaunched = false
                    _ui.update {
                        it.copy(
                            signingIn = false,
                            errorMessage = err.message ?: "Could not open ${provider.displayName} sign-in.",
                        )
                    }
                    return@launch
                }
                delay(5 * 60_000L)
                if (signInGeneration == gen && pendingOAuth == pending && _ui.value.signingIn) {
                    cancelSignIn()
                }
            }.onFailure { err ->
                if (err is CancellationException) throw err
                if (signInGeneration != gen) return@launch
                pendingOAuth = null
                customTabLaunched = false
                _ui.update {
                    it.copy(
                        signingIn = false,
                        errorMessage = err.message ?: "${provider.displayName} sign-in failed.",
                    )
                }
            }
        }
    }

    /** Backwards-compatible alias. */
    fun signInWithDigitalOcean(context: Context) = signInWithOAuth(context)

    fun cancelSignIn() {
        signInGeneration += 1
        signInJob?.cancel()
        signInJob = null
        pendingOAuth = null
        customTabLaunched = false
        _ui.update { it.copy(signingIn = false, loadingCatalog = false) }
    }

    fun onActivityResumed() {
        if (customTabLaunched && pendingOAuth != null && _ui.value.signingIn) {
            cancelSignIn()
        }
    }

    /** Completes OAuth when `herdr-remote://oauth/{digitalocean,linode,vultr}` returns. */
    fun handleOAuthCallback(callbackUrl: String) {
        val pending = pendingOAuth ?: return
        pendingOAuth = null
        customTabLaunched = false
        signInJob?.cancel()
        val gen = ++signInGeneration
        val provider = pending.provider
        _ui.update { it.copy(signingIn = true, loadingCatalog = true, errorMessage = null) }
        signInJob = scope.launch {
            val auth = runCatching {
                val tokens = when (pending) {
                    is ProviderPendingOAuth.DigitalOcean -> {
                        val code = DigitalOceanOAuth.parseCallback(callbackUrl, pending.pending.state).getOrThrow()
                        digitalOceanClient.exchangeOAuthCode(
                            clientId = pending.pending.clientId,
                            code = code,
                            redirectUri = pending.pending.redirectUri,
                            codeVerifier = pending.pending.codeVerifier,
                        )
                    }
                    is ProviderPendingOAuth.Linode -> {
                        ServerProviderOAuth.parseLinodeCallback(callbackUrl, pending.clientId, pending.state)
                    }
                    is ProviderPendingOAuth.Vultr -> {
                        val code = DigitalOceanOAuth.parseCallback(callbackUrl, pending.state).getOrThrow()
                        vultrOAuth.exchangeCode(
                            clientId = pending.clientId,
                            code = code,
                            redirectUri = pending.redirectUri,
                            codeVerifier = pending.codeVerifier,
                        )
                    }
                }
                ensureActive()
                if (signInGeneration != gen || _ui.value.provider != provider) return@runCatching null
                val saved = DigitalOceanStoredAuth.OAuth(tokens)
                tokenStore.save(provider, saved.encodeStored())
                saved
            }.getOrElse { err ->
                if (err is CancellationException) throw err
                if (signInGeneration == gen) {
                    signInJob = null
                    _ui.update {
                        it.copy(
                            signingIn = false,
                            loadingCatalog = false,
                            errorMessage = err.message ?: "${provider.displayName} sign-in failed.",
                        )
                    }
                }
                return@launch
            } ?: return@launch

            if (signInGeneration != gen || _ui.value.provider != provider) return@launch
            storedAuth = auth
            _ui.update {
                it.copy(
                    token = "",
                    tokenSaved = true,
                    signingIn = false,
                    signedInWithOAuth = true,
                    errorMessage = null,
                )
            }

            runCatching {
                providerClient(provider).fetchCatalog(auth.tokens.accessToken)
            }.onSuccess { catalog ->
                if (signInGeneration != gen || _ui.value.provider != provider) return@launch
                signInJob = null
                applyCatalog(token = "", catalog = catalog, saved = true)
            }.onFailure { err ->
                if (err is CancellationException) throw err
                if (signInGeneration != gen || _ui.value.provider != provider) return@launch
                signInJob = null
                _ui.update {
                    it.copy(
                        loadingCatalog = false,
                        errorMessage = err.message ?: "Failed to load account.",
                    )
                }
            }
        }
    }

    private suspend fun resolveBearerToken(provider: ServerProvider): String {
        val current = storedAuth
        if (current != null) {
            return when (current) {
                is DigitalOceanStoredAuth.PersonalToken -> digitalOceanClient.cleanToken(current.token)
                is DigitalOceanStoredAuth.OAuth -> {
                    val refreshToken = current.tokens.refreshToken
                    if (current.tokens.isExpiring() && refreshToken != null) {
                        val refreshed = when (provider) {
                            ServerProvider.DIGITALOCEAN -> digitalOceanClient.refreshOAuthToken(
                                current.tokens.clientId,
                                refreshToken,
                            )
                            ServerProvider.VULTR -> vultrOAuth.refresh(
                                current.tokens.clientId,
                                refreshToken,
                            )
                            ServerProvider.LINODE, ServerProvider.HETZNER -> current.tokens
                        }
                        val updated = DigitalOceanStoredAuth.OAuth(refreshed)
                        tokenStore.save(provider, updated.encodeStored())
                        if (_ui.value.provider == provider) storedAuth = updated
                        refreshed.accessToken
                    } else {
                        current.tokens.accessToken
                    }
                }
            }
        }
        val cleaned = digitalOceanClient.cleanToken(_ui.value.token)
        val auth = DigitalOceanStoredAuth.PersonalToken(cleaned)
        tokenStore.save(provider, auth.encodeStored())
        if (_ui.value.provider == provider) storedAuth = auth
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
            val desired = preset.slugFor(cur.provider, cur.archFilter)
            val resolved = DropletSizing.resolveForRegion(
                desired,
                cur.region,
                cur.catalog.sizes,
                cur.provider,
                cur.archFilter,
            ) ?: desired
            cur.copy(preset = preset, selectedSizeSlug = resolved)
        }
    }

    fun selectSize(slug: String) {
        _ui.update { it.copy(selectedSizeSlug = slug) }
    }

    fun selectRegion(region: String) {
        _ui.update { cur ->
            val resolved = DropletSizing.resolveForRegion(
                cur.selectedSizeSlug,
                region,
                cur.catalog.sizes,
                cur.provider,
                cur.archFilter,
            ) ?: cur.selectedSizeSlug
            cur.copy(
                region = region,
                selectedSizeSlug = resolved,
                serverName = ServerCloudInit.defaultServerName(region),
            )
        }
    }

    fun saveTokenAndRefresh() {
        val provider = _ui.value.provider
        val raw = _ui.value.token.trim()
        if (raw.isEmpty()) {
            _ui.update { it.copy(errorMessage = "Enter a valid ${provider.displayName} API token.") }
            return
        }
        cancelSignIn()
        val gen = signInGeneration
        _ui.update { it.copy(loadingCatalog = true, errorMessage = null) }
        scope.launch {
            runCatching {
                val cleaned = digitalOceanClient.cleanToken(raw)
                val catalog = providerClient(provider).fetchCatalog(cleaned)
                ensureActive()
                if (signInGeneration != gen || _ui.value.provider != provider) return@runCatching null
                val auth = DigitalOceanStoredAuth.PersonalToken(cleaned)
                tokenStore.save(provider, auth.encodeStored())
                Triple(auth, cleaned, catalog)
            }.onSuccess { result ->
                val (auth, cleaned, catalog) = result ?: return@launch
                if (signInGeneration != gen || _ui.value.provider != provider) return@launch
                storedAuth = auth
                _ui.update { it.copy(signedInWithOAuth = false) }
                applyCatalog(cleaned, catalog, saved = true)
            }.onFailure { err ->
                if (err is CancellationException) throw err
                if (signInGeneration != gen || _ui.value.provider != provider) return@launch
                _ui.update { it.copy(loadingCatalog = false, errorMessage = err.message ?: "Failed to load account.") }
            }
        }
    }

    fun refreshCatalog() {
        val provider = _ui.value.provider
        if (!_ui.value.hasAccount) return
        _ui.update { it.copy(loadingCatalog = true, errorMessage = null) }
        scope.launch {
            runCatching {
                val bearer = resolveBearerToken(provider)
                providerClient(provider).fetchCatalog(bearer)
            }
                .onSuccess { catalog ->
                    if (_ui.value.provider == provider) {
                        applyCatalog(_ui.value.token, catalog, saved = _ui.value.tokenSaved)
                    }
                }
                .onFailure { err ->
                    if (_ui.value.provider == provider) {
                        _ui.update { it.copy(loadingCatalog = false, errorMessage = err.message ?: "Failed to load account.") }
                    }
                }
        }
    }

    fun forgetToken() {
        val provider = _ui.value.provider
        val old = storedAuth
        cancelSignIn()
        storedAuth = null
        tokenStore.clear(provider)
        _ui.update {
            it.copy(
                token = "",
                tokenSaved = false,
                signedInWithOAuth = false,
                signingIn = false,
                catalog = DigitalOceanCatalog(regions = DropletRegion.defaultsFor(provider)),
                errorMessage = null,
            )
        }
        if (old is DigitalOceanStoredAuth.OAuth && provider == ServerProvider.DIGITALOCEAN) {
            scope.launch { digitalOceanClient.revokeOAuthToken(old.tokens.accessToken) }
        }
    }

    fun deploy() {
        val snap = _ui.value
        if (snap.isDeploying) return

        val gen = ++deployGeneration
        val provider = snap.provider
        val client = providerClient(provider)

        _ui.update {
            it.copy(
                activeStep = ServerDeployStep.CreatingServer(provider),
                elapsedSeconds = 0,
                completedServerName = null,
                completedRelayUrl = null,
                errorMessage = null,
            )
        }
        startTimer(gen)

        deployJob = scope.launch {
            var createdServer: DropletSummary? = null
            var bearerForCleanup: String? = null
            try {
                val token = resolveBearerToken(provider)
                bearerForCleanup = token
                _ui.update { it.copy(tokenSaved = true) }

                val deviceKey = DeviceKey.create()
                val deviceId = UUID.randomUUID().toString().replace("-", "")
                val relayKeys = fleet.relayManager.createEphemeralKeys()
                val relayPub = relayKeys.wirePublic()

                val serverName = ServerCloudInit.normalizeServerName(
                    snap.serverName.ifBlank { ServerCloudInit.defaultServerName(snap.region) },
                )
                val customDomain = ServerCloudInit.normalizeDomain(snap.customDomain.ifBlank { null })
                val sizeSlug = DropletSizing.resolveForRegion(
                    snap.selectedSizeSlug,
                    snap.region,
                    snap.catalog.sizes,
                    provider,
                    snap.archFilter,
                ) ?: throw DigitalOceanApiException("Selected size is unavailable in ${snap.region}.")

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

                ensureActive()
                val created = client.createServer(
                    token = token,
                    spec = CreateServerSpec(
                        name = serverName,
                        region = snap.region,
                        size = sizeSlug,
                        sshKeys = snap.catalog.sshKeys,
                        userData = userData,
                    ),
                )
                createdServer = created
                upsertDroplet(created)
                ensureActive()

                if (deployGeneration == gen) {
                    _ui.update { it.copy(activeStep = ServerDeployStep.WaitingForIp(created.name)) }
                }
                val active = client.waitForPublicIp(token, created.id)
                createdServer = active
                upsertDroplet(active)
                val ip = active.ipv4 ?: throw DigitalOceanApiException("No public IP assigned.")
                val relayUrl = customDomain?.let { "https://$it" }
                    ?: "https://${ip.replace('.', '-')}.sslip.io"

                if (deployGeneration == gen) {
                    _ui.update { it.copy(activeStep = ServerDeployStep.BootingAndInstalling(ip, relayUrl)) }
                }
                val info = digitalOceanClient.pollBootstrap(
                    relayUrl = relayUrl,
                    bootstrapSecret = bootstrapSecret,
                    onRelayUp = {
                        if (deployGeneration == gen) {
                            _ui.update { cur ->
                                cur.copy(
                                    activeStep = ServerDeployStep.WaitingForServer(
                                        ip = ip,
                                        relayUrl = relayUrl,
                                        bootstrapStatus = cur.activeStep?.bootstrapStatus,
                                    ),
                                )
                            }
                        }
                    },
                    onStatus = { status ->
                        if (deployGeneration == gen) {
                            _ui.update { cur ->
                                val next = if (cur.activeStep is ServerDeployStep.WaitingForServer) {
                                    ServerDeployStep.WaitingForServer(ip, relayUrl, status)
                                } else {
                                    ServerDeployStep.BootingAndInstalling(ip, relayUrl, status)
                                }
                                cur.copy(activeStep = next)
                            }
                        }
                    },
                )

                ensureActive()
                if (deployGeneration == gen) {
                    _ui.update { it.copy(activeStep = ServerDeployStep.Connecting) }
                }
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

                upsertDroplet(active)
                if (deployGeneration == gen) {
                    _ui.update { cur ->
                        cur.copy(
                            completedServerName = info.computer,
                            completedRelayUrl = relayUrl,
                        )
                    }
                    finishDeploy(gen)
                }
            } catch (_: CancellationException) {
                val created = createdServer
                val bearer = bearerForCleanup
                if (created != null && bearer != null) {
                    withContext(NonCancellable) {
                        runCatching { client.destroyServer(bearer, created.id) }
                            .onSuccess {
                                _ui.update { cur ->
                                    cur.copy(
                                        catalog = cur.catalog.copy(
                                            droplets = cur.catalog.droplets.filterNot { it.id == created.id },
                                        ),
                                    )
                                }
                            }
                    }
                }
                finishDeploy(gen)
            } catch (err: Exception) {
                if (deployGeneration == gen) {
                    _ui.update { it.copy(errorMessage = err.message ?: "Deployment failed.") }
                    finishDeploy(gen)
                }
            }
        }
    }

    fun cancelDeploy() {
        deployGeneration += 1
        deployJob?.cancel()
        deployJob = null
        clearDeployUi()
    }

    fun destroyDroplet(droplet: DropletSummary) {
        if (droplet.id in _ui.value.destroyingIds) return
        if (!_ui.value.hasAccount) return
        _ui.update { it.copy(destroyingIds = it.destroyingIds + droplet.id, errorMessage = null) }
        scope.launch {
            runCatching {
                val bearer = resolveBearerToken(droplet.provider)
                providerClient(droplet.provider).destroyServer(bearer, droplet.id)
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
                            errorMessage = err.message ?: "Failed to destroy server.",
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
            val nextSize = DropletSizing.resolveForRegion(
                cur.selectedSizeSlug,
                nextRegion,
                catalog.sizes,
                cur.provider,
                cur.archFilter,
            ) ?: cur.selectedSizeSlug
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

    private fun upsertDroplet(droplet: DropletSummary) {
        _ui.update { cur ->
            val updated = if (cur.catalog.droplets.any { it.id == droplet.id }) {
                cur.catalog.droplets.map { if (it.id == droplet.id) droplet else it }
            } else {
                listOf(droplet) + cur.catalog.droplets
            }
            cur.copy(catalog = cur.catalog.copy(droplets = updated))
        }
    }

    private fun startTimer(generation: Long) {
        timerJob?.cancel()
        timerJob = scope.launch {
            while (isActive && deployGeneration == generation) {
                delay(1_000)
                if (deployGeneration == generation) {
                    _ui.update { it.copy(elapsedSeconds = it.elapsedSeconds + 1) }
                }
            }
        }
    }

    private fun finishDeploy(generation: Long) {
        if (deployGeneration != generation) return
        deployJob = null
        clearDeployUi()
    }

    private fun clearDeployUi() {
        timerJob?.cancel()
        timerJob = null
        _ui.update { it.copy(activeStep = null) }
    }
}
