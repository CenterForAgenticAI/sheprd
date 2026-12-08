package org.sheprd.deploy

import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import org.sheprd.model.Base64Url
import org.sheprd.model.SheprdJson
import java.security.SecureRandom
import java.util.Base64

/**
 * Generates fast parallel Ubuntu 24.04 cloud-init user data that installs full
 * Sheprd (`herdr-core` + `sheprd-acp` + `sheprd-remote-control`) plus its own
 * cosign-verified `sheprd-relay` + Caddy HTTPS/QUIC proxy on a DigitalOcean
 * droplet. Only the phone's PUBLIC keys enter cloud-init.
 */
object ServerCloudInit {
    const val CADDY_IMAGE =
        "caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0"
    const val COSIGN_VERSION = "v2.6.5"
    const val COSIGN_SHA256_AMD64 =
        "c3b4f5410e608af03a5eb0aaac84a4313d8da131248e08ff1759ac70c79d1644"
    const val COSIGN_SHA256_ARM64 =
        "426193b4c5da4d4d643e822f48fe0cc8a476ca1782a272704831f5a0cef716d7"

    // Pinned herdr-core release matching `scripts/release/herdr-core.json`.
    const val HERDR_CORE_AMD64_URL =
        "https://releases.herdr.dev/core/0.1.22/herdr-core-linux-x86_64.tar.gz"
    const val HERDR_CORE_AMD64_SHA256 =
        "3054ec3992ce80c5715d721caa9dcefa6056721d15dc113f4750afce763ba5df"
    const val HERDR_CORE_ARM64_URL =
        "https://releases.herdr.dev/core/0.1.22/herdr-core-linux-aarch64.tar.gz"
    const val HERDR_CORE_ARM64_SHA256 =
        "98757985245d45f8d73dd85e68b139b7f167c28488bb89edd9834c3f5a5cf4cf"

    private val labelRegex = Regex("^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$")

    data class PhoneEnrollment(
        val deviceId: String,
        val name: String,
        val publicKey: String,
        val dial: String,
        val tunnel: String,
    )

    data class Params(
        val serverName: String,
        val customDomain: String? = null,
        val bootstrapSecret: String,
        val phone: PhoneEnrollment,
        val agents: List<CodingAgentChoice> = listOf(CodingAgentChoice.CLAUDE),
    )

    @Serializable
    private data class EnrollmentFile(
        val kind: String = "phone",
        val device_id: String,
        val name: String,
        val public_key: String,
        val dial: String,
        val tunnel: String,
    )

    fun normalizeServerName(raw: String): String {
        val name = raw.trim().lowercase()
        require(labelRegex.matches(name)) {
            "Invalid server name '$raw'. Use lowercase letters, numbers, and hyphens."
        }
        return name
    }

    fun normalizeDomain(raw: String?): String? {
        val trimmed = raw?.trim()?.trim('.')?.lowercase().orEmpty()
        if (trimmed.isEmpty()) return null
        val labels = trimmed.split('.')
        val ok = trimmed.length <= 253 && labels.size >= 2 && labels.all { labelRegex.matches(it) }
        require(ok) { "Invalid custom domain '$raw'." }
        return trimmed
    }

    fun randomSecret(rng: SecureRandom = SecureRandom()): String {
        val bytes = ByteArray(32).also { rng.nextBytes(it) }
        return Base64Url.encode(bytes)
    }

    fun defaultServerName(region: String, rng: SecureRandom = SecureRandom()): String {
        val bytes = ByteArray(2).also { rng.nextBytes(it) }
        val suffix = "%02x%02x".format(bytes[0], bytes[1])
        val clean = region.lowercase().filter { it in 'a'..'z' || it in '0'..'9' }
        return "sheprd-${clean.ifEmpty { "cloud" }}-$suffix"
    }

    fun render(params: Params): String {
        val serverName = normalizeServerName(params.serverName)
        val domain = normalizeDomain(params.customDomain).orEmpty()
        val enc = Base64.getEncoder()

        val composeB64 = enc.encodeToString(composeYaml().toByteArray(Charsets.UTF_8))
        val caddyB64 = enc.encodeToString(caddyfile().toByteArray(Charsets.UTF_8))
        val enrollJson = SheprdJson.encodeToString(
            EnrollmentFile(
                device_id = params.phone.deviceId,
                name = params.phone.name,
                public_key = params.phone.publicKey,
                dial = params.phone.dial,
                tunnel = params.phone.tunnel,
            ),
        )
        val enrollB64 = enc.encodeToString(enrollJson.toByteArray(Charsets.UTF_8))
        val agentsB64 = enc.encodeToString(agentsScript(params.agents).toByteArray(Charsets.UTF_8))
        val setupB64 = enc.encodeToString(
            setupScript(serverName, domain, params.bootstrapSecret)
                .toByteArray(Charsets.UTF_8),
        )

        return buildString {
            appendLine("#cloud-config")
            appendLine("ssh_pwauth: false")
            appendLine("write_files:")
            appendLine("  - path: /etc/sysctl.d/90-sheprd-relay.conf")
            appendLine("    permissions: \"0644\"")
            appendLine("    content: |")
            appendLine("      net.core.rmem_max = 7500000")
            appendLine("      net.core.wmem_max = 7500000")
            appendLine("  - path: /opt/sheprd-relay/compose.yml")
            appendLine("    permissions: \"0644\"")
            appendLine("    encoding: b64")
            appendLine("    content: $composeB64")
            appendLine("  - path: /opt/sheprd-relay/Caddyfile")
            appendLine("    permissions: \"0644\"")
            appendLine("    encoding: b64")
            appendLine("    content: $caddyB64")
            appendLine("  - path: /opt/sheprd-server/enrollment.json")
            appendLine("    permissions: \"0600\"")
            appendLine("    encoding: b64")
            appendLine("    content: $enrollB64")
            appendLine("  - path: /opt/sheprd-server/install-agents.sh")
            appendLine("    permissions: \"0755\"")
            appendLine("    encoding: b64")
            appendLine("    content: $agentsB64")
            appendLine("  - path: /opt/sheprd-server/setup.sh")
            appendLine("    permissions: \"0700\"")
            appendLine("    encoding: b64")
            appendLine("    content: $setupB64")
            appendLine()
            appendLine("runcmd:")
            appendLine("  - /opt/sheprd-server/setup.sh")
        }
    }

    private fun composeYaml(): String = """
        name: sheprd-relay

        services:
          relay:
            image: ${'$'}{RELAY_IMAGE:-ghcr.io/sheprd-labs/sheprd-relay:latest}
            restart: unless-stopped
            env_file: .env
            environment:
              RELAY_BEHIND_PROXY: "1"
              RELAY_PUBLIC_HOST: ${'$'}{RELAY_DOMAIN:?set RELAY_DOMAIN}
              RELAY_QUIC_PORT: "443"
              RELAY_BAN_FILE: /bans/list
              RELAY_QUIC_IDENTITY_DIR: /quic
            ports:
              - "443:8443/udp"
              - "127.0.0.1:9090:9090"
            volumes:
              - ./bans:/bans:ro
              - ./quic:/quic
            read_only: true
            cap_drop: [ALL]
            security_opt: ["no-new-privileges:true"]
            ulimits:
              nofile: { soft: 65536, hard: 65536 }
            logging:
              driver: local
              options: { max-size: "10m", max-file: "3" }

          caddy:
            image: $CADDY_IMAGE
            restart: unless-stopped
            ports:
              - "80:80"
              - "443:443"
            environment:
              RELAY_DOMAIN: ${'$'}{RELAY_DOMAIN:?set RELAY_DOMAIN}
              BOOTSTRAP_SECRET: ${'$'}{BOOTSTRAP_SECRET:?set BOOTSTRAP_SECRET}
            volumes:
              - ./Caddyfile:/etc/caddy/Caddyfile:ro
              - ./bootstrap:/bootstrap:ro
              - caddy-data:/data
              - caddy-config:/config
            cap_drop: [ALL]
            cap_add: [NET_BIND_SERVICE]
            security_opt: ["no-new-privileges:true"]

        volumes:
          caddy-data:
          caddy-config:
    """.trimIndent() + "\n"

    private fun caddyfile(): String = """
        {
          servers {
            protocols h1 h2
          }
        }

        {${'$'}RELAY_DOMAIN} {
          @dashboard path /dashboard*
          encode @dashboard zstd gzip
          header {
            Strict-Transport-Security "max-age=31536000"
            -Server
          }
          header /healthz Access-Control-Allow-Origin "*"
          route /bootstrap* {
            @bootstrap_info {
              path /bootstrap/info
              header Authorization "Bearer {${'$'}BOOTSTRAP_SECRET}"
            }
            handle @bootstrap_info {
              header Cache-Control "no-store"
              header Content-Type "application/json"
              rewrite * /info.json
              root * /bootstrap
              file_server
            }
            @bootstrap_status {
              path /bootstrap/status
              header Authorization "Bearer {${'$'}BOOTSTRAP_SECRET}"
            }
            handle @bootstrap_status {
              header Cache-Control "no-store"
              header Content-Type "application/json"
              rewrite * /status.json
              root * /bootstrap
              file_server
            }
            handle {
              respond 404
            }
          }
          reverse_proxy relay:8080
        }
    """.trimIndent() + "\n"

    private fun agentsScript(agents: List<CodingAgentChoice>): String = buildString {
        appendLine("#!/bin/bash")
        appendLine("set -uo pipefail")
        appendLine("export HOME=/home/sheprd")
        appendLine("export PATH=\"\$HOME/.local/bin:\$HOME/.opencode/bin:/usr/local/bin:/usr/bin:/bin\"")
        appendLine("mkdir -p \"\$HOME/.local/bin\"")
        appendLine("case \"\$(uname -m)\" in")
        appendLine("  x86_64|amd64) ARCH=\"x64\"; UV_TRIPLE=\"x86_64-unknown-linux-gnu\" ;;")
        appendLine("  aarch64|arm64) ARCH=\"arm64\"; UV_TRIPLE=\"aarch64-unknown-linux-gnu\" ;;")
        appendLine("  *) ARCH=\"\"; UV_TRIPLE=\"\" ;;")
        appendLine("esac")
        appendLine("fetch_verified() {")
        appendLine("  local url=\"\$1\" sha=\"\$2\" dst=\"\$3\"")
        appendLine("  [ -n \"\$sha\" ] && curl -fsSL \"\$url\" -o \"\$dst\" && printf '%s  %s\\n' \"\$sha\" \"\$dst\" | sha256sum -c - >/dev/null 2>&1")
        appendLine("}")
        val npmPackages = mutableListOf<String>()
        for (agent in agents) {
            when (agent) {
                CodingAgentChoice.CLAUDE -> npmPackages.add("@agentclientprotocol/claude-agent-acp@0.115.0")
                CodingAgentChoice.CODEX -> {
                    npmPackages.add("@openai/codex@0.174.0")
                    npmPackages.add("@agentclientprotocol/codex-acp@2.13.0")
                }
                CodingAgentChoice.COPILOT -> npmPackages.add("@github/copilot@1.0.121")
                CodingAgentChoice.GEMINI -> npmPackages.add("@google/gemini-cli@0.72.0")
                CodingAgentChoice.PI -> {
                    npmPackages.add("@mariozechner/pi-coding-agent@0.73.1")
                    npmPackages.add("pi-acp@0.0.35")
                }
                CodingAgentChoice.OPENCODE, CodingAgentChoice.KIMI -> Unit
            }
        }
        if (npmPackages.isNotEmpty()) {
            appendLine("if ! command -v npm >/dev/null 2>&1 && [ -n \"\$ARCH\" ]; then")
            appendLine("  NODE_SHA=\"\$([ \"\$ARCH\" = x64 ] && echo c54118104acc524633b5abe106bbf44a53126ec8b4e5fa105cb92b5d7de8a1a1 || echo 8bd3dc69eee8f3f226315a80d7d1d4faccf217a4c8fae500168ac2e38f3bdba3)\"")
            appendLine("  NODE_TGZ=\"\$(mktemp)\"")
            appendLine("  if fetch_verified \"https://nodejs.org/dist/v22.23.5/node-v22.23.5-linux-\${ARCH}.tar.gz\" \"\$NODE_SHA\" \"\$NODE_TGZ\"; then")
            appendLine("    tar -xzf \"\$NODE_TGZ\" -C \"\$HOME/.local\" --strip-components=1")
            appendLine("  fi")
            appendLine("  rm -f \"\$NODE_TGZ\"")
            appendLine("fi")
        }
        appendLine("PIDS=()")
        if (npmPackages.isNotEmpty()) {
            appendLine("( if command -v npm >/dev/null 2>&1; then npm install --ignore-scripts -g --prefix \"\$HOME/.local\" ${npmPackages.joinToString(" ")} || true; fi ) &")
            appendLine("PIDS+=(\$!)")
        }
        for (agent in agents) {
            when (agent) {
                CodingAgentChoice.CLAUDE -> {
                    appendLine("( if ! command -v claude >/dev/null 2>&1 && [ -n \"\$ARCH\" ]; then")
                    appendLine("  CLAUDE_SHA=\"\$([ \"\$ARCH\" = x64 ] && echo a2df1f41bb00250992926420d0063f89b127cb81abdd284dbefb80c50ff1d026 || echo 50c305fcb8912851ce774429131d94ed6f84edbe3d8d0ed7a59dade5d893acc0)\"")
                    appendLine("  TMP=\"\$(mktemp)\"")
                    appendLine("  fetch_verified \"https://downloads.claude.ai/claude-code-releases/2.1.332/linux-\${ARCH}/claude\" \"\$CLAUDE_SHA\" \"\$TMP\" && install -m 0755 \"\$TMP\" \"\$HOME/.local/bin/claude\" || true")
                    appendLine("  rm -f \"\$TMP\"")
                    appendLine("fi ) &")
                    appendLine("PIDS+=(\$!)")
                }
                CodingAgentChoice.OPENCODE -> {
                    appendLine("( if ! command -v opencode >/dev/null 2>&1 && [ -n \"\$ARCH\" ]; then")
                    appendLine("  OC_SHA=\"\$([ \"\$ARCH\" = x64 ] && echo 51a439e5522d4dd05c2ac8e97cf3cfddeffdc3d4116f644acb901741d940fdff || echo d9728b00903624972871c9c19d5c66a1851f8499d532c93666acf5a465454a5e)\"")
                    appendLine("  TMP=\"\$(mktemp)\"")
                    appendLine("  fetch_verified \"https://github.com/anomalyco/opencode/releases/download/v2.4.5/opencode-linux-\${ARCH}.tar.gz\" \"\$OC_SHA\" \"\$TMP\" && tar -xzf \"\$TMP\" -C \"\$HOME/.local/bin\" opencode || true")
                    appendLine("  rm -f \"\$TMP\"")
                    appendLine("fi ) &")
                    appendLine("PIDS+=(\$!)")
                }
                CodingAgentChoice.KIMI -> {
                    appendLine("( if ! command -v kimi >/dev/null 2>&1 && [ -n \"\$UV_TRIPLE\" ]; then")
                    appendLine("  if ! command -v uv >/dev/null 2>&1; then")
                    appendLine("    UV_SHA=\"\$([ \"\$ARCH\" = x64 ] && echo f5721ccf97321af0b405ca7d615a830a332848e3dfb293bcd93e95c829ab37a9 || echo 0fde2c32458c8679c6abfd391a99a3c313527d777859ac2331aa9882bff0aa9e)\"")
                    appendLine("    TMP=\"\$(mktemp)\"")
                    appendLine("    fetch_verified \"https://github.com/astral-sh/uv/releases/download/0.13.13/uv-\${UV_TRIPLE}.tar.gz\" \"\$UV_SHA\" \"\$TMP\" && tar -xzf \"\$TMP\" -C \"\$HOME/.local/bin\" --strip-components=1 || true")
                    appendLine("    rm -f \"\$TMP\"")
                    appendLine("  fi")
                    appendLine("  command -v uv >/dev/null 2>&1 && uv tool install --python 3.12 'kimi-cli==1.52.0' || true")
                    appendLine("fi ) &")
                    appendLine("PIDS+=(\$!)")
                }
                CodingAgentChoice.CODEX, CodingAgentChoice.COPILOT, CodingAgentChoice.GEMINI, CodingAgentChoice.PI -> Unit
            }
        }
        appendLine("for pid in \"\${PIDS[@]}\"; do wait \"\$pid\" || true; done")
    }

    private fun setupScript(
        serverName: String,
        domain: String,
        bootstrapSecret: String,
    ): String {
        val d = '$'
        return """
        #!/bin/bash
        set -Eeuo pipefail
        export HOME=/root
        export DEBIAN_FRONTEND=noninteractive

        SERVER_NAME='$serverName'
        CUSTOM_DOMAIN='$domain'
        LISTEN_TOKEN=${d}(openssl rand -hex 24)
        BOOTSTRAP_SECRET='$bootstrapSecret'
        CORE_AMD64_URL='$HERDR_CORE_AMD64_URL'
        CORE_AMD64_SHA='$HERDR_CORE_AMD64_SHA256'
        CORE_ARM64_URL='$HERDR_CORE_ARM64_URL'
        CORE_ARM64_SHA='$HERDR_CORE_ARM64_SHA256'
        COSIGN_VERSION='$COSIGN_VERSION'
        COSIGN_SHA256_AMD64='$COSIGN_SHA256_AMD64'
        COSIGN_SHA256_ARM64='$COSIGN_SHA256_ARM64'

        mkdir -p /opt/sheprd-relay/bootstrap/steps
        chmod 755 /opt/sheprd-relay
        chmod 700 /opt/sheprd-relay/bootstrap /opt/sheprd-relay/bootstrap/steps
        chmod -R go-rwx /var/lib/cloud/instance /var/lib/cloud/instances /opt/sheprd-server/setup.sh 2>/dev/null || true

        write_status() {
          (
            flock -x 9
            python3 - "${d}{1:-}" "${d}{2:-}" "${d}{3:-}" "${d}{4:-}" <<'PY'
        import json, os, sys
        step_id, step_state, msg, err = sys.argv[1:5]
        steps_dir = "/opt/sheprd-relay/bootstrap/steps"
        order = [
            ("firewall", "Configure firewall & network"),
            ("https", "Install Docker & start HTTPS"),
            ("sheprd", "Download & verify Sheprd"),
            ("relay", "Verify & start private relay"),
            ("services", "Start Sheprd & enroll device"),
            ("ready", "Publish connection info"),
        ]
        if step_id:
            with open(os.path.join(steps_dir, step_id + ".state"), "w") as f:
                f.write(step_state)
        if msg:
            with open(os.path.join(steps_dir, "_message"), "w") as f:
                f.write(msg)
        if err:
            with open(os.path.join(steps_dir, "_error"), "w") as f:
                f.write(err)
        def read_file(name, default=""):
            p = os.path.join(steps_dir, name)
            return open(p).read().strip() if os.path.exists(p) else default
        steps = []
        done_count = 0
        running_count = 0
        failed = False
        for sid, label in order:
            st = read_file(sid + ".state", "pending")
            if st == "done":
                done_count += 1
            elif st == "running":
                running_count += 1
            elif st == "failed":
                failed = True
            steps.append({"id": sid, "label": label, "state": st})
        err_text = read_file("_error") or None
        if err_text:
            failed = True
        pct = min(100, int((done_count * 100 + running_count * 35) / len(order)))
        if failed:
            phase = "failed"
        elif done_count == len(order):
            phase = "ready"
            pct = 100
        elif read_file("services.state") == "running":
            phase = "starting_services"
        else:
            phase = "installing"
        payload = {
            "phase": phase,
            "message": read_file("_message", "Setting up server..."),
            "progress": pct,
            "steps": steps,
            "error": err_text,
        }
        tmp = "/opt/sheprd-relay/bootstrap/status.json.tmp"
        dst = "/opt/sheprd-relay/bootstrap/status.json"
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as f:
            json.dump(payload, f)
        os.chmod(tmp, 0o600)
        os.replace(tmp, dst)
        PY
          ) 9>/opt/sheprd-relay/bootstrap/.status.lock
        }

        STEP_ID="firewall"
        trap 'write_status "${d}{STEP_ID:-setup}" failed "" "Server setup failed during ${d}{STEP_ID:-setup} (line ${d}LINENO)" || true' ERR

        hostnamectl set-hostname "${d}SERVER_NAME" || hostname "${d}SERVER_NAME" || true
        if [ -n "${d}CUSTOM_DOMAIN" ]; then
          DOMAIN="${d}CUSTOM_DOMAIN"
        else
          IP=${d}(curl -fsS --max-time 3 http://169.254.169.254/metadata/v1/interfaces/public/0/ipv4/address 2>/dev/null \
            || curl -fsS --max-time 3 http://169.254.169.254/latest/meta-data/public-ipv4 2>/dev/null \
            || curl -fsS --max-time 5 https://api.ipify.org 2>/dev/null \
            || curl -fsS --max-time 5 https://ifconfig.me/ip)
          DOMAIN="${d}(echo "${d}IP" | tr -d '[:space:]' | tr . -).sslip.io"
        fi
        RELAY_URL="https://${d}{DOMAIN}"
        iptables -C OUTPUT -d 169.254.169.254 -m owner ! --uid-owner 0 -j REJECT 2>/dev/null \
          || iptables -I OUTPUT -d 169.254.169.254 -m owner ! --uid-owner 0 -j REJECT || true
        cat > /etc/systemd/system/sheprd-block-imds.service <<'UNIT'
        [Unit]
        Description=Block cloud metadata service for non-root users
        Before=herdr-core.service sheprd-remote-control.service

        [Service]
        Type=oneshot
        RemainAfterExit=yes
        ExecStart=/bin/sh -c 'iptables -C OUTPUT -d 169.254.169.254 -m owner ! --uid-owner 0 -j REJECT 2>/dev/null || iptables -I OUTPUT -d 169.254.169.254 -m owner ! --uid-owner 0 -j REJECT'

        [Install]
        WantedBy=multi-user.target
        UNIT
        systemctl daemon-reload && systemctl enable sheprd-block-imds.service || true
        write_status firewall running "Configuring firewall & network..."
        ARCH=${d}(dpkg --print-architecture)
        case "${d}ARCH" in
          amd64) RUST_TARGET="x86_64-unknown-linux-musl"; CORE_URL="${d}CORE_AMD64_URL"; CORE_SHA="${d}CORE_AMD64_SHA"; COSIGN_SHA="${d}COSIGN_SHA256_AMD64" ;;
          arm64) RUST_TARGET="aarch64-unknown-linux-musl"; CORE_URL="${d}CORE_ARM64_URL"; CORE_SHA="${d}CORE_ARM64_SHA"; COSIGN_SHA="${d}COSIGN_SHA256_ARM64" ;;
          *) echo "Unsupported architecture: ${d}ARCH" >&2; exit 1 ;;
        esac

        COSIGN="/usr/local/bin/cosign-${d}{COSIGN_VERSION}"
        ensure_cosign() {
          if ! printf '%s  %s\n' "${d}COSIGN_SHA" "${d}COSIGN" | sha256sum -c --status 2>/dev/null; then
            curl -fsSL -o "${d}{COSIGN}.dl" "https://github.com/sigstore/cosign/releases/download/${d}{COSIGN_VERSION}/cosign-linux-${d}{ARCH}"
            printf '%s  %s\n' "${d}COSIGN_SHA" "${d}{COSIGN}.dl" | sha256sum -c --status
            chmod 755 "${d}{COSIGN}.dl"
            mv "${d}{COSIGN}.dl" "${d}COSIGN"
          fi
        }
        ensure_cosign

        install_sheprd() {
          STEP_ID="sheprd"
          write_status sheprd running "Downloading & verifying Sheprd binaries..."
          id -u sheprd >/dev/null 2>&1 || useradd -m -s /bin/bash sheprd
          rm -f /etc/sudoers.d/90-sheprd
          mkdir -p /home/sheprd/projects /home/sheprd/.local/bin /home/sheprd/.local/state/sheprd/remote/relay /home/sheprd/.ssh
          if [ -f /root/.ssh/authorized_keys ] && [ ! -f /home/sheprd/.ssh/authorized_keys ]; then
            cp /root/.ssh/authorized_keys /home/sheprd/.ssh/authorized_keys
          fi
          chmod 700 /home/sheprd/.ssh /home/sheprd/.local/state/sheprd/remote /home/sheprd/.local/state/sheprd/remote/relay
          [ -f /home/sheprd/.ssh/authorized_keys ] && chmod 600 /home/sheprd/.ssh/authorized_keys
          chown -R sheprd:sheprd /home/sheprd
          loginctl enable-linger sheprd || true

          WORK=${d}(mktemp -d)
          trap 'rm -rf "${d}WORK"' RETURN

          LATEST_URL=${d}(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/sheprd-labs/sheprd/releases/latest)
          TAG="${d}{LATEST_URL##*/}"
          VER="${d}{TAG#v}"
          BASE="https://github.com/sheprd-labs/sheprd/releases/download/${d}{TAG}"
          RC_BIN="sheprd-remote-control-${d}{VER}-${d}{RUST_TARGET}"
          ACP_TGZ="sheprd-acp-${d}{VER}-linux-musl.tar.gz"

          curl -fsSL "${d}CORE_URL" -o "${d}WORK/herdr-core.tar.gz" & P1=${d}!
          curl -fsSL "${d}BASE/SHA256SUMS" -o "${d}WORK/SHA256SUMS" & P2=${d}!
          curl -fsSL "${d}BASE/${d}RC_BIN" -o "${d}WORK/${d}RC_BIN" & P3=${d}!
          curl -fsSL "${d}BASE/${d}{RC_BIN}.sig" -o "${d}WORK/${d}{RC_BIN}.sig" & P4=${d}!
          curl -fsSL "${d}BASE/${d}{RC_BIN}.crt" -o "${d}WORK/${d}{RC_BIN}.crt" & P5=${d}!
          curl -fsSL "${d}BASE/${d}ACP_TGZ" -o "${d}WORK/${d}ACP_TGZ" & P6=${d}!
          curl -fsSL "${d}BASE/${d}{ACP_TGZ}.sig" -o "${d}WORK/${d}{ACP_TGZ}.sig" & P7=${d}!
          curl -fsSL "${d}BASE/${d}{ACP_TGZ}.crt" -o "${d}WORK/${d}{ACP_TGZ}.crt" & P8=${d}!
          wait "${d}P1" "${d}P2" "${d}P3" "${d}P4" "${d}P5" "${d}P6" "${d}P7" "${d}P8"

          echo "${d}CORE_SHA  ${d}WORK/herdr-core.tar.gz" | sha256sum -c --status
          (cd "${d}WORK" && grep -E "  (${d}{RC_BIN}|${d}{ACP_TGZ})${d}" SHA256SUMS | sha256sum -c --status)
          RELEASE_ID_RE='^https://github\.com/sheprd-labs/sheprd/\.github/workflows/release\.yml@refs/heads/(main|release/[0-9a-f]{40})${d}'
          "${d}COSIGN" verify-blob \
            --signature "${d}WORK/${d}{RC_BIN}.sig" \
            --certificate "${d}WORK/${d}{RC_BIN}.crt" \
            --certificate-identity-regexp "${d}RELEASE_ID_RE" \
            --certificate-oidc-issuer https://token.actions.githubusercontent.com \
            "${d}WORK/${d}RC_BIN"
          "${d}COSIGN" verify-blob \
            --signature "${d}WORK/${d}{ACP_TGZ}.sig" \
            --certificate "${d}WORK/${d}{ACP_TGZ}.crt" \
            --certificate-identity-regexp "${d}RELEASE_ID_RE" \
            --certificate-oidc-issuer https://token.actions.githubusercontent.com \
            "${d}WORK/${d}ACP_TGZ"

          tar -xzf "${d}WORK/herdr-core.tar.gz" -C "${d}WORK" herdr-core
          install -m 755 "${d}WORK/herdr-core" /usr/local/bin/herdr-core
          ln -sf /usr/local/bin/herdr-core /usr/local/bin/hc
          install -m 755 "${d}WORK/${d}RC_BIN" /usr/local/bin/sheprd-remote-control
          ln -sf /usr/local/bin/sheprd-remote-control /usr/local/bin/herdr-remote-control

          mkdir -p "${d}WORK/acp"
          tar -xzf "${d}WORK/${d}ACP_TGZ" -C "${d}WORK/acp"
          ACP_FOUND=${d}(find "${d}WORK/acp" -type f -name "sheprd-acp*${d}{RUST_TARGET}*" -o -type f -name "sheprd-acp" | head -n 1)
          [ -n "${d}ACP_FOUND" ] && install -m 755 "${d}ACP_FOUND" /usr/local/bin/sheprd-acp
          write_status sheprd done "Sheprd binaries verified"
          STEP_ID="services"
          write_status services running "Starting Sheprd daemons..."

          STATE_DIR="/home/sheprd/.local/state/sheprd/remote"
          python3 - "${d}STATE_DIR" "${d}RELAY_URL" "${d}LISTEN_TOKEN" <<'PY'
        import json, os, sys, time
        state_dir, relay_url, listen_token = sys.argv[1:4]
        tokens_path = os.path.join(state_dir, "relay", "tokens.json")
        with open(tokens_path, "w") as f:
            json.dump({"tokens": {relay_url: listen_token}}, f)
        os.chmod(tokens_path, 0o600)
        enroll = json.load(open("/opt/sheprd-server/enrollment.json"))
        now_ms = int(time.time() * 1000)
        devices = {
            "version": 1,
            "devices": [{
                "id": enroll["device_id"],
                "name": enroll["name"],
                "public_key": enroll["public_key"],
                "created_ms": now_ms,
                "via": "DigitalOcean",
                "relay": {"dial": enroll["dial"], "tunnel": enroll["tunnel"]},
                "relay_ms": now_ms,
                "share_github": False,
            }],
        }
        dev_path = os.path.join(state_dir, "devices.json")
        with open(dev_path, "w") as f:
            json.dump(devices, f)
        os.chmod(dev_path, 0o600)
        PY
          chown -R sheprd:sheprd "${d}STATE_DIR"

          cat > /etc/systemd/system/herdr-core.service <<'UNIT'
        [Unit]
        Description=Herdr Core Daemon
        After=network-online.target
        [Service]
        Type=simple
        User=sheprd
        Group=sheprd
        WorkingDirectory=/home/sheprd/projects
        Environment=HOME=/home/sheprd
        Environment=PATH=/home/sheprd/.local/bin:/usr/local/bin:/usr/bin:/bin
        ExecStart=/usr/local/bin/herdr-core serve
        Restart=always
        RestartSec=2
        LimitNOFILE=65536
        [Install]
        WantedBy=multi-user.target
        UNIT

          cat > /etc/systemd/system/sheprd-remote-control.service <<UNIT
        [Unit]
        Description=Sheprd Remote Control Daemon
        After=network-online.target herdr-core.service
        [Service]
        Type=simple
        User=sheprd
        Group=sheprd
        WorkingDirectory=/home/sheprd/projects
        Environment=HOME=/home/sheprd
        Environment=PATH=/home/sheprd/.local/bin:/usr/local/bin:/usr/bin:/bin
        ExecStart=/usr/local/bin/sheprd-remote-control serve --state-dir /home/sheprd/.local/state/sheprd/remote --port 7443 --bind 127.0.0.1 --relay ${d}{RELAY_URL}
        Restart=always
        RestartSec=2
        LimitNOFILE=65536
        [Install]
        WantedBy=multi-user.target
        UNIT

          systemctl daemon-reload
          systemctl enable --now herdr-core.service sheprd-remote-control.service
          for _ in ${d}(seq 1 80); do
            [ -S "${d}STATE_DIR/control.sock" ] && [ -f "${d}STATE_DIR/tls/ca.pem" ] && break
            sleep 0.25
          done
        }

        install_relay() {
          STEP_ID="firewall"
          sysctl --system >/dev/null 2>&1 || true
          ufw default deny incoming >/dev/null 2>&1 || true
          ufw allow 22/tcp >/dev/null 2>&1 || true
          ufw allow 80/tcp >/dev/null 2>&1 || true
          ufw allow 443/tcp >/dev/null 2>&1 || true
          ufw allow 443/udp >/dev/null 2>&1 || true
          ufw --force enable >/dev/null 2>&1 || true
          write_status firewall done "Installing Docker & starting HTTPS..."

          STEP_ID="https"
          write_status https running "Installing Docker & starting HTTPS..."
          apt-get update -qq
          apt-get install -y --no-install-recommends docker.io docker-compose-v2 git tmux
          systemctl enable --now docker

          cd /opt/sheprd-relay
          umask 077
          DASH_TOKEN=${d}(head -c 32 /dev/urandom | base64 | tr -d '/+=\n')
          printf 'RELAY_DASHBOARD_TOKEN=%s\nRELAY_LISTEN_TOKEN=%s\n' "${d}DASH_TOKEN" "${d}LISTEN_TOKEN" > .env
          printf 'https://%s/dashboard\naccess token: %s\nlisten token: %s\n' "${d}DOMAIN" "${d}DASH_TOKEN" "${d}LISTEN_TOKEN" > /root/sheprd-relay-login.txt
          (umask 022; mkdir -p bans bootstrap; [ -f bans/list ] || printf '# One address or range per line\n' > bans/list)
          chmod 755 bans
          chmod 700 bootstrap
          chmod 644 bans/list
          mkdir -p quic
          chown 65532:65532 quic
          chmod 700 quic

          printf 'RELAY_DOMAIN=%s\nBOOTSTRAP_SECRET=%s\n' "${d}DOMAIN" "${d}BOOTSTRAP_SECRET" > compose.env
          chmod 600 compose.env
          docker compose --env-file compose.env up -d caddy
          write_status https done "HTTPS ready; verifying private relay..."

          STEP_ID="relay"
          write_status relay running "Verifying private relay image with cosign..."

          IMAGE_REPO="ghcr.io/sheprd-labs/sheprd-relay"
          PAYLOAD=${d}("${d}COSIGN" verify "${d}{IMAGE_REPO}:latest" \
            --certificate-identity-regexp '^https://github\.com/sheprd-labs/(sheprd|relay)/\.github/workflows/relay-image\.yml@refs/heads/main${d}' \
            --certificate-oidc-issuer https://token.actions.githubusercontent.com)
          DIGEST=${d}(python3 -c 'import json,sys; d=json.load(sys.stdin); s=sorted({x["critical"]["image"]["docker-manifest-digest"] for x in d}); print(s[0] if len(s)==1 else "")' <<<"${d}PAYLOAD")
          if ! printf '%s' "${d}DIGEST" | grep -Eqx 'sha256:[0-9a-f]{64}'; then
            echo "sheprd-relay cosign verification failed" >&2
            exit 1
          fi
          VERIFIED="${d}{IMAGE_REPO}@${d}{DIGEST}"
          printf 'RELAY_DOMAIN=%s\nRELAY_IMAGE=%s\nBOOTSTRAP_SECRET=%s\n' "${d}DOMAIN" "${d}VERIFIED" "${d}BOOTSTRAP_SECRET" > compose.env
          chmod 600 compose.env
          RELAY_IMAGE="${d}VERIFIED" docker compose --env-file compose.env up -d relay
          write_status relay done "Private relay running"
        }

        install_sheprd & PID_SHEPRD=${d}!
        install_relay & PID_RELAY=${d}!
        SHEPRD_RC=0
        RELAY_RC=0
        wait "${d}PID_SHEPRD" || SHEPRD_RC=${d}?
        wait "${d}PID_RELAY" || RELAY_RC=${d}?
        if [ "${d}SHEPRD_RC" -ne 0 ] || [ "${d}RELAY_RC" -ne 0 ]; then
          write_status "" "" "" "Server setup failed (sheprd=${d}{SHEPRD_RC}, relay=${d}{RELAY_RC})" || true
          exit 1
        fi

        STEP_ID="services"
        write_status services running "Enrolling device & generating server keys..."

        STATE_DIR="/home/sheprd/.local/state/sheprd/remote"
        FINGERPRINT=${d}(openssl x509 -in "${d}STATE_DIR/tls/ca.pem" -noout -fingerprint -sha256 | sed 's/.*=//')
        RELAY_INFO_JSON=${d}(sudo -u sheprd /usr/local/bin/sheprd-remote-control relay-info --state-dir "${d}STATE_DIR" 2>/dev/null || true)
        if [ -z "${d}RELAY_INFO_JSON" ]; then
          PROBE_DIR=${d}(mktemp -d)
          ssh-keygen -q -t ed25519 -N "" -f "${d}PROBE_DIR/id"
          PROBE_PUB=${d}(cut -d' ' -f1-2 "${d}PROBE_DIR/id.pub")
          PROBE_IN=${d}(python3 - "${d}PROBE_PUB" <<'PY'
        import base64, json, os, sys
        from subprocess import check_output
        pem = check_output(["openssl", "ecparam", "-name", "prime256v1", "-genkey", "-noout"])
        der = check_output(["openssl", "ec", "-pubout", "-conv_form", "compressed", "-outform", "DER"], input=pem)
        dial = base64.urlsafe_b64encode(der[-33:]).rstrip(b"=").decode()
        tunnel = base64.urlsafe_b64encode(os.urandom(32)).rstrip(b"=").decode()
        print(json.dumps({"name": "bootstrap-probe", "via": "bootstrap", "dial": dial, "tunnel": tunnel, "ssh_key": sys.argv[1]}))
        PY
        )
          RELAY_INFO_JSON=${d}(printf '%s' "${d}PROBE_IN" | sudo -u sheprd /usr/local/bin/sheprd-remote-control desktop-enroll --state-dir "${d}STATE_DIR")
          PROBE_ID=${d}(python3 - "${d}STATE_DIR/devices.json" <<'PY'
        import json, sys
        d = json.load(open(sys.argv[1]))
        ids = [x["id"] for x in d.get("devices", []) if x.get("name") == "bootstrap-probe"]
        print(ids[-1] if ids else "")
        PY
        )
          [ -n "${d}PROBE_ID" ] && sudo -u sheprd /usr/local/bin/sheprd-remote-control revoke --state-dir "${d}STATE_DIR" --device "${d}PROBE_ID" || true
          rm -rf "${d}PROBE_DIR"
        fi

        write_status services done "Publishing encrypted bootstrap info..."
        STEP_ID="ready"
        write_status ready running "Publishing encrypted bootstrap info..."

        python3 - "${d}SERVER_NAME" "${d}RELAY_URL" "${d}FINGERPRINT" "${d}RELAY_INFO_JSON" "${d}LISTEN_TOKEN" <<'PY'
        import json, os, sys
        computer, relay_url, fingerprint, relay_raw, listen_token = sys.argv[1:6]
        enroll = json.load(open("/opt/sheprd-server/enrollment.json"))
        rinfo = json.loads(relay_raw) if relay_raw.strip() else {}
        payload = {
            "computer": rinfo.get("computer") or computer,
            "relay": relay_url,
            "fingerprint": rinfo.get("fingerprint") or fingerprint,
            "route": rinfo.get("route", ""),
            "identity": rinfo.get("identity", ""),
            "relays": rinfo.get("relays") or [relay_url],
            "device": enroll.get("device_id"),
            "listen_token": listen_token,
        }
        tmp = "/opt/sheprd-relay/bootstrap/info.json.tmp"
        dst = "/opt/sheprd-relay/bootstrap/info.json"
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as f:
            json.dump(payload, f)
        os.chmod(tmp, 0o600)
        os.replace(tmp, dst)
        PY

        write_status ready done "Server ready to connect"

        rm -f /var/lib/cloud/instance/user-data* /var/lib/cloud/instances/*/user-data* /opt/sheprd-server/setup.sh 2>/dev/null || true
        systemd-run --unit=sheprd-bootstrap-shred --on-active=30m /bin/sh -c 'rm -rf /opt/sheprd-relay/bootstrap /opt/sheprd-server/enrollment.json' || true
        if [ -s /opt/sheprd-server/install-agents.sh ]; then
          nohup sudo -u sheprd -H /opt/sheprd-server/install-agents.sh >/var/log/sheprd-agents.log 2>&1 &
        fi
        """.trimIndent() + "\n"
    }
}
