package org.sheprd.deploy

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.SheprdJson
import java.util.Base64

class ServerDeployTest {
    private val sampleSizes = listOf(
        DropletSize("s-1vcpu-1gb", 1024, 1, 25, 6.0, 0.009, listOf("nyc3"), true, "Basic"),
        DropletSize("c-8", 16384, 8, 100, 168.0, 0.25, listOf("nyc3"), true, "CPU-Optimized"),
        DropletSize("c-60", 122880, 60, 750, 1260.0, 1.875, listOf("nyc3", "fra1"), true, "CPU-Optimized"),
        DropletSize("m3-32vcpu-256gb", 262144, 32, 960, 2100.0, 3.125, listOf("nyc3", "fra1"), true, "Memory-Optimized"),
    )

    @Test
    fun filtersTinyAndIncludesBiggestDroplets() {
        val nyc = DropletSizing.sizesForRegion(sampleSizes, "nyc3")
        assertEquals(listOf("c-8", "m3-32vcpu-256gb", "c-60"), nyc.map { it.slug })
        assertEquals("CPU-Optimized", nyc.last().tier)
        assertEquals("Memory-Optimized", nyc[1].tier)
    }

    @Test
    fun resolvesFallbackWhenRegionLacksSlug() {
        assertEquals("c-8", DropletSizing.resolveForRegion("c-8", "nyc3", sampleSizes))
        assertEquals("c-60", DropletSizing.resolveForRegion("c-8", "fra1", sampleSizes))
        assertNull(DropletSizing.resolveForRegion("c-8", "missing", sampleSizes))
    }

    @Test
    fun validatesNameAndDomain() {
        assertEquals("my-server-1", ServerCloudInit.normalizeServerName("My-Server-1"))
        assertEquals("box.example.org", ServerCloudInit.normalizeDomain(" box.example.org. "))
        assertNull(ServerCloudInit.normalizeDomain("   "))
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsUnsafeServerName() {
        ServerCloudInit.normalizeServerName("bad;rm -rf /")
    }

    @Test
    fun rendersParallelCloudInitWithPreEnrolledPhone() {
        val rendered = ServerCloudInit.render(
            ServerCloudInit.Params(
                serverName = "sheprd-nyc3-1234",
                listenToken = "tok_abc",
                bootstrapSecret = "sec_xyz",
                phone = ServerCloudInit.PhoneEnrollment(
                    deviceId = "dev-android-1",
                    name = "Pixel",
                    publicKey = "PublicKeyB64",
                    dial = "DialPub",
                    tunnel = "TunnelPub",
                ),
                agents = listOf(CodingAgentChoice.CLAUDE, CodingAgentChoice.CODEX),
            ),
        )
        assertTrue(rendered.startsWith("#cloud-config\n"))
        assertTrue(rendered.contains("/opt/sheprd-relay/compose.yml"))
        assertTrue(rendered.contains("/opt/sheprd-server/setup.sh"))

        val setupB64 = rendered
            .substringAfter("path: /opt/sheprd-server/setup.sh\n")
            .lines()
            .first { it.trim().startsWith("content: ") }
            .trim()
            .removePrefix("content: ")
        val decoded = String(Base64.getDecoder().decode(setupB64), Charsets.UTF_8)
        assertTrue(decoded.contains("install_sheprd &"))
        assertTrue(decoded.contains("install_relay &"))
        assertTrue(decoded.contains("sheprd-bootstrap-shred"))
        assertTrue(decoded.contains("tok_abc"))
        assertTrue(decoded.contains("sec_xyz"))
        assertTrue(decoded.contains("ensure_cosign"))
        assertTrue(decoded.contains("\"\$COSIGN\" verify-blob"))

        val caddyB64 = rendered
            .substringAfter("path: /opt/sheprd-relay/Caddyfile\n")
            .lines()
            .first { it.trim().startsWith("content: ") }
            .trim()
            .removePrefix("content: ")
        val caddy = String(Base64.getDecoder().decode(caddyB64), Charsets.UTF_8)
        assertTrue(caddy.contains("route /bootstrap* {"))
        assertTrue(caddy.contains("/bootstrap/info"))
        assertTrue(caddy.contains("/bootstrap/status"))
        assertTrue(!caddy.contains("handle /bootstrap*"))
    }

    @Test
    fun decodesBootstrapInfo() {
        val json = """{"computer":"sheprd-nyc3-1234","relay":"https://203-0-113-10.sslip.io","fingerprint":"AA:BB","route":"r1","identity":"i1","relays":["https://203-0-113-10.sslip.io"],"device":"dev-android-1"}"""
        val info = SheprdJson.decodeFromString<ServerBootstrapInfo>(json)
        assertEquals("sheprd-nyc3-1234", info.computer)
        assertEquals("dev-android-1", info.device)
        assertEquals(listOf("https://203-0-113-10.sslip.io"), info.relays)
    }

    @Test
    fun oauthPkceAndCallbackValidation() {
        val challenge = DigitalOceanOAuth.pkceChallenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")
        assertEquals("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM", challenge)

        val code = DigitalOceanOAuth.parseCallback(
            "herdr-remote://oauth/digitalocean?code=abc123&state=st42",
            expectedState = "st42",
        ).getOrThrow()
        assertEquals("abc123", code)

        val stored = DigitalOceanStoredAuth.OAuth(
            DigitalOceanOAuthTokens(
                clientId = "cid-1",
                accessToken = "doo_v1_tok",
                refreshToken = "dor_v1_ref",
                expiresAtUnix = 9_999_999_999L,
            ),
        )
        assertEquals(stored, DigitalOceanStoredAuth.decodeStored(stored.encodeStored()))
        assertEquals(
            DigitalOceanStoredAuth.PersonalToken("dop_v1_legacy"),
            DigitalOceanStoredAuth.decodeStored("dop_v1_legacy"),
        )
    }

    @Test
    fun bootstrapStatusDecodesAndAdvancesProgress() {
        val raw = """
            {"phase":"installing","message":"Verifying private relay...","progress":60,"steps":[{"id":"firewall","label":"Configure firewall & network","state":"done"},{"id":"relay","label":"Verify & start private relay","state":"running"},{"id":"future","label":"Future step","state":"custom_state"}]}
        """.trimIndent()
        val status = SheprdJson.decodeFromString<ServerBootstrapStatus>(raw)
        assertEquals("installing", status.phase)
        assertEquals(60, status.progress)
        assertEquals(3, status.steps.size)
        assertEquals(BootstrapStepState.DONE, status.steps[0].parsedState)
        assertEquals(BootstrapStepState.RUNNING, status.steps[1].parsedState)
        assertEquals(BootstrapStepState.UNKNOWN, status.steps[2].parsedState)

        val step = ServerDeployStep.BootingAndInstalling("1.2.3.4", "https://1-2-3-4.sslip.io", status)
        assertEquals("Verifying private relay...", step.title)
        assertTrue(step.progress > 0.65f && step.progress < 0.70f)
    }

    @Test
    fun multiProviderPresetsArchFilterGzipAndOAuth() {
        val hzSizes = listOf(
            DropletSize("cax31", 16384, 8, 160, 12.49, 0.02, listOf("nbg1"), true, "Ampere ARM64", ServerCurrency.EUR, CpuArch.ARM64),
            DropletSize("ccx33", 32768, 8, 240, 48.49, 0.077, listOf("nbg1"), true, "Dedicated x86", ServerCurrency.EUR, CpuArch.X86_64),
        )
        assertEquals(listOf("cax31"), DropletSizing.sizesForRegion(hzSizes, "nbg1", ArchFilter.ARM64).map { it.slug })
        assertEquals(listOf("ccx33"), DropletSizing.sizesForRegion(hzSizes, "nbg1", ArchFilter.X86_64).map { it.slug })
        assertEquals("cax31", ServerPreset.FAST.slugFor(ServerProvider.HETZNER, ArchFilter.ARM64))
        assertEquals("ccx23", ServerPreset.FAST.slugFor(ServerProvider.HETZNER, ArchFilter.X86_64))
        assertTrue(hzSizes[0].displayLabel.contains("€"))
        assertTrue(hzSizes[0].displayLabel.contains("ARM64"))

        val yaml = ServerCloudInit.render(
            ServerCloudInit.Params(
                serverName = "sheprd-us-east-1",
                listenToken = "tok_abc",
                bootstrapSecret = "sec_xyz",
                phone = ServerCloudInit.PhoneEnrollment("d1", "Pixel", "pk", "d", "t"),
                agents = listOf(CodingAgentChoice.CLAUDE, CodingAgentChoice.CODEX),
            ),
        )
        val gz = ServerProviderOAuth.gzipCloudInit(yaml)
        assertEquals(0x1f.toByte(), gz[0])
        assertEquals(0x8b.toByte(), gz[1])
        assertTrue(Base64.getEncoder().encodeToString(gz).length < 16384)

        val pendingVultr = DropletSummary(ServerProvider.VULTR, "uuid-1", "box", "active", "ewr", "voc-c-8c-16gb-150s-amd", 8, 16384, "0.0.0.0", "")
        assertTrue(!pendingVultr.isReady)
        val readyVultr = pendingVultr.copy(ipv4 = "203.0.113.5")
        assertTrue(readyVultr.isReady)

        val linodeUrl = ServerProviderOAuth.buildLinodeAuthorizeUrl(clientId = "lin-cid", state = "st1")
        assertTrue(linodeUrl.contains("response_type=token"))
        val linodeTokens = ServerProviderOAuth.parseLinodeCallback(
            "herdr-remote://oauth/linode#access_token=lin_tok&expires_in=7200&state=st1",
            clientId = "lin-cid",
            expectedState = "st1",
        )
        assertEquals("lin_tok", linodeTokens.accessToken)

        val vultrUrl = ServerProviderOAuth.buildVultrAuthorizeUrl(clientId = "vultr-cid", state = "vs1", codeChallenge = "chal1")
        assertTrue(vultrUrl.contains("response_type=code"))
        assertTrue(vultrUrl.contains("code_challenge=chal1"))
    }
}
