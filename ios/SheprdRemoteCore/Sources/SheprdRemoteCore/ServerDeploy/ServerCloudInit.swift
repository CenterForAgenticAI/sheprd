import Foundation
import Security

/// Renders fast, parallel Ubuntu 24.04 cloud-init user data that installs full
/// Sheprd (`herdr-core` + `sheprd-acp` + `sheprd-remote-control`) and its own
/// private cosign-verified `sheprd-relay` + Caddy HTTPS/QUIC proxy on a
/// DigitalOcean droplet. Only the phone's PUBLIC keys enter cloud-init.
public enum ServerCloudInit {
    public static let caddyImage =
        "caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0"
    public static let cosignVersion = "v2.6.5"
    public static let cosignSha256Amd64 =
        "c3b4f5410e608af03a5eb0aaac84a4313d8da131248e08ff1759ac70c79d1644"
    public static let cosignSha256Arm64 =
        "426193b4c5da4d4d643e822f48fe0cc8a476ca1782a272704831f5a0cef716d7"

    // Pinned herdr-core release matching `scripts/release/herdr-core.json`.
    public static let herdrCoreAmd64URL =
        "https://releases.herdr.dev/core/0.1.22/herdr-core-linux-x86_64.tar.gz"
    public static let herdrCoreAmd64Sha256 =
        "3054ec3992ce80c5715d721caa9dcefa6056721d15dc113f4750afce763ba5df"
    public static let herdrCoreArm64URL =
        "https://releases.herdr.dev/core/0.1.22/herdr-core-linux-aarch64.tar.gz"
    public static let herdrCoreArm64Sha256 =
        "98757985245d45f8d73dd85e68b139b7f167c28488bb89edd9834c3f5a5cf4cf"

    public enum ValidationError: Error, LocalizedError, Equatable {
        case invalidServerName(String)
        case invalidDomain(String)

        public var errorDescription: String? {
            switch self {
            case let .invalidServerName(name):
                "Invalid server name '\(name)'. Use lowercase letters, numbers, and hyphens."
            case let .invalidDomain(domain):
                "Invalid custom domain '\(domain)'."
            }
        }
    }

    public struct PhoneEnrollment: Equatable, Sendable {
        public let deviceID: String
        public let name: String
        public let publicKey: String
        public let dial: String
        public let tunnel: String

        public init(deviceID: String, name: String, publicKey: String, dial: String, tunnel: String) {
            self.deviceID = deviceID
            self.name = name
            self.publicKey = publicKey
            self.dial = dial
            self.tunnel = tunnel
        }
    }

    public struct Params: Equatable, Sendable {
        public let serverName: String
        public let customDomain: String?
        public let bootstrapSecret: String
        public let phone: PhoneEnrollment
        public let agents: [CodingAgentChoice]

        public init(
            serverName: String,
            customDomain: String? = nil,
            bootstrapSecret: String,
            phone: PhoneEnrollment,
            agents: [CodingAgentChoice] = [.claude]
        ) {
            self.serverName = serverName
            self.customDomain = customDomain
            self.bootstrapSecret = bootstrapSecret
            self.phone = phone
            self.agents = agents
        }
    }

    public static func normalizeServerName(_ raw: String) throws -> String {
        let name = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz0123456789-")
        guard !name.isEmpty,
              name.count <= 63,
              !name.hasPrefix("-"),
              !name.hasSuffix("-"),
              name.unicodeScalars.allSatisfy({ allowed.contains($0) })
        else {
            throw ValidationError.invalidServerName(raw)
        }
        return name
    }

    public static func normalizeDomain(_ raw: String?) throws -> String? {
        guard let raw else { return nil }
        let trimmed = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .trimmingCharacters(in: CharacterSet(charactersIn: "."))
            .lowercased()
        if trimmed.isEmpty { return nil }
        let labels = trimmed.split(separator: ".", omittingEmptySubsequences: false)
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz0123456789-")
        let ok = trimmed.count <= 253 && labels.count >= 2 && labels.allSatisfy { label in
            !label.isEmpty
                && label.count <= 63
                && !label.hasPrefix("-")
                && !label.hasSuffix("-")
                && label.unicodeScalars.allSatisfy { allowed.contains($0) }
        }
        guard ok else { throw ValidationError.invalidDomain(raw) }
        return trimmed
    }

    public static func randomSecret() -> String {
        var bytes = [UInt8](repeating: 0, count: 32)
        _ = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        return Base64URL.encode(Data(bytes))
    }

    public static func defaultServerName(region: String) -> String {
        var bytes = [UInt8](repeating: 0, count: 2)
        _ = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        let suffix = String(format: "%02x%02x", bytes[0], bytes[1])
        let clean = region.lowercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        return "sheprd-\(clean.isEmpty ? "cloud" : clean)-\(suffix)"
    }

    public static func render(_ params: Params) throws -> String {
        let serverName = try normalizeServerName(params.serverName)
        let domain = try normalizeDomain(params.customDomain) ?? ""

        let composeB64 = Data(composeYAML.utf8).base64EncodedString()
        let caddyB64 = Data(caddyfile.utf8).base64EncodedString()
        let enrollDict: [String: String] = [
            "kind": "phone",
            "device_id": params.phone.deviceID,
            "name": params.phone.name,
            "public_key": params.phone.publicKey,
            "dial": params.phone.dial,
            "tunnel": params.phone.tunnel,
        ]
        let enrollData = try JSONSerialization.data(withJSONObject: enrollDict, options: [.sortedKeys])
        let enrollB64 = enrollData.base64EncodedString()
        let agentsB64 = Data(agentsScript(params.agents).utf8).base64EncodedString()
        let setupB64 = Data(
            setupScript(
                serverName: serverName,
                domain: domain,
                bootstrapSecret: params.bootstrapSecret
            ).utf8
        ).base64EncodedString()

        return """
        #cloud-config
        ssh_pwauth: false
        write_files:
          - path: /etc/sysctl.d/90-sheprd-relay.conf
            permissions: "0644"
            content: |
              net.core.rmem_max = 7500000
              net.core.wmem_max = 7500000
          - path: /opt/sheprd-relay/compose.yml
            permissions: "0644"
            encoding: b64
            content: \(composeB64)
          - path: /opt/sheprd-relay/Caddyfile
            permissions: "0644"
            encoding: b64
            content: \(caddyB64)
          - path: /opt/sheprd-server/enrollment.json
            permissions: "0600"
            encoding: b64
            content: \(enrollB64)
          - path: /opt/sheprd-server/install-agents.sh
            permissions: "0755"
            encoding: b64
            content: \(agentsB64)
          - path: /opt/sheprd-server/setup.sh
            permissions: "0700"
            encoding: b64
            content: \(setupB64)

        runcmd:
          - /opt/sheprd-server/setup.sh
        """
    }

    private static var composeYAML: String {
        """
        name: sheprd-relay

        services:
          relay:
            image: ${RELAY_IMAGE:-ghcr.io/sheprd-labs/sheprd-relay:latest}
            restart: unless-stopped
            env_file: .env
            environment:
              RELAY_BEHIND_PROXY: "1"
              RELAY_PUBLIC_HOST: ${RELAY_DOMAIN:?set RELAY_DOMAIN}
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
            image: \(caddyImage)
            restart: unless-stopped
            ports:
              - "80:80"
              - "443:443"
            environment:
              RELAY_DOMAIN: ${RELAY_DOMAIN:?set RELAY_DOMAIN}
              BOOTSTRAP_SECRET: ${BOOTSTRAP_SECRET:?set BOOTSTRAP_SECRET}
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
        """
    }

    private static let caddyfile = """
    {
    \tservers {
    \t\tprotocols h1 h2
    \t}
    }

    {$RELAY_DOMAIN} {
    \t@dashboard path /dashboard*
    \tencode @dashboard zstd gzip
    \theader {
    \t\tStrict-Transport-Security "max-age=31536000"
    \t\t-Server
    \t}
    \theader /healthz Access-Control-Allow-Origin "*"
    \troute /bootstrap* {
    \t\t@bootstrap_info {
    \t\t\tpath /bootstrap/info
    \t\t\theader Authorization "Bearer {$BOOTSTRAP_SECRET}"
    \t\t}
    \t\thandle @bootstrap_info {
    \t\t\theader Cache-Control "no-store"
    \t\t\theader Content-Type "application/json"
    \t\t\trewrite * /info.json
    \t\t\troot * /bootstrap
    \t\t\tfile_server
    \t\t}
    \t\t@bootstrap_status {
    \t\t\tpath /bootstrap/status
    \t\t\theader Authorization "Bearer {$BOOTSTRAP_SECRET}"
    \t\t}
    \t\thandle @bootstrap_status {
    \t\t\theader Cache-Control "no-store"
    \t\t\theader Content-Type "application/json"
    \t\t\trewrite * /status.json
    \t\t\troot * /bootstrap
    \t\t\tfile_server
    \t\t}
    \t\thandle {
    \t\t\trespond 404
    \t\t}
    \t}
    \treverse_proxy relay:8080
    }
    """

    private static func agentsScript(_ agents: [CodingAgentChoice]) -> String {
        var lines = [
            "#!/bin/bash",
            "set -uo pipefail",
            "export HOME=/home/sheprd",
            "export PATH=\"$HOME/.local/bin:$HOME/.opencode/bin:/usr/local/bin:/usr/bin:/bin\"",
            "mkdir -p \"$HOME/.local/bin\"",
            "case \"$(uname -m)\" in",
            "  x86_64|amd64) ARCH=\"x64\"; UV_TRIPLE=\"x86_64-unknown-linux-gnu\" ;;",
            "  aarch64|arm64) ARCH=\"arm64\"; UV_TRIPLE=\"aarch64-unknown-linux-gnu\" ;;",
            "  *) ARCH=\"\"; UV_TRIPLE=\"\" ;;",
            "esac",
            "fetch_verified() {",
            "  local url=\"$1\" sha=\"$2\" dst=\"$3\"",
            "  [ -n \"$sha\" ] && curl -fsSL \"$url\" -o \"$dst\" && printf '%s  %s\\n' \"$sha\" \"$dst\" | sha256sum -c - >/dev/null 2>&1",
            "}",
        ]
        var npmPackages: [String] = []
        for agent in agents {
            switch agent {
            case .claude: npmPackages.append("@agentclientprotocol/claude-agent-acp@0.115.0")
            case .codex:
                npmPackages.append("@openai/codex@0.174.0")
                npmPackages.append("@agentclientprotocol/codex-acp@2.13.0")
            case .copilot: npmPackages.append("@github/copilot@1.0.121")
            case .gemini: npmPackages.append("@google/gemini-cli@0.72.0")
            case .pi:
                npmPackages.append("@mariozechner/pi-coding-agent@0.73.1")
                npmPackages.append("pi-acp@0.0.35")
            case .opencode, .kimi: break
            }
        }
        if !npmPackages.isEmpty {
            lines.append(contentsOf: [
                "if ! command -v npm >/dev/null 2>&1 && [ -n \"$ARCH\" ]; then",
                "  NODE_SHA=\"$([ \"$ARCH\" = x64 ] && echo c54118104acc524633b5abe106bbf44a53126ec8b4e5fa105cb92b5d7de8a1a1 || echo 8bd3dc69eee8f3f226315a80d7d1d4faccf217a4c8fae500168ac2e38f3bdba3)\"",
                "  NODE_TGZ=\"$(mktemp)\"",
                "  if fetch_verified \"https://nodejs.org/dist/v22.23.5/node-v22.23.5-linux-${ARCH}.tar.gz\" \"$NODE_SHA\" \"$NODE_TGZ\"; then",
                "    tar -xzf \"$NODE_TGZ\" -C \"$HOME/.local\" --strip-components=1",
                "  fi",
                "  rm -f \"$NODE_TGZ\"",
                "fi",
            ])
        }
        lines.append("PIDS=()")
        if !npmPackages.isEmpty {
            lines.append("( if command -v npm >/dev/null 2>&1; then npm install --ignore-scripts -g --prefix \"$HOME/.local\" \(npmPackages.joined(separator: " ")) || true; fi ) &")
            lines.append("PIDS+=($!)")
        }
        for agent in agents {
            switch agent {
            case .claude:
                lines.append(contentsOf: [
                    "( if ! command -v claude >/dev/null 2>&1 && [ -n \"$ARCH\" ]; then",
                    "  CLAUDE_SHA=\"$([ \"$ARCH\" = x64 ] && echo a2df1f41bb00250992926420d0063f89b127cb81abdd284dbefb80c50ff1d026 || echo 50c305fcb8912851ce774429131d94ed6f84edbe3d8d0ed7a59dade5d893acc0)\"",
                    "  TMP=\"$(mktemp)\"",
                    "  fetch_verified \"https://downloads.claude.ai/claude-code-releases/2.1.332/linux-${ARCH}/claude\" \"$CLAUDE_SHA\" \"$TMP\" && install -m 0755 \"$TMP\" \"$HOME/.local/bin/claude\" || true",
                    "  rm -f \"$TMP\"",
                    "fi ) &",
                    "PIDS+=($!)",
                ])
            case .opencode:
                lines.append(contentsOf: [
                    "( if ! command -v opencode >/dev/null 2>&1 && [ -n \"$ARCH\" ]; then",
                    "  OC_SHA=\"$([ \"$ARCH\" = x64 ] && echo 51a439e5522d4dd05c2ac8e97cf3cfddeffdc3d4116f644acb901741d940fdff || echo d9728b00903624972871c9c19d5c66a1851f8499d532c93666acf5a465454a5e)\"",
                    "  TMP=\"$(mktemp)\"",
                    "  fetch_verified \"https://github.com/anomalyco/opencode/releases/download/v2.4.5/opencode-linux-${ARCH}.tar.gz\" \"$OC_SHA\" \"$TMP\" && tar -xzf \"$TMP\" -C \"$HOME/.local/bin\" opencode || true",
                    "  rm -f \"$TMP\"",
                    "fi ) &",
                    "PIDS+=($!)",
                ])
            case .kimi:
                lines.append(contentsOf: [
                    "( if ! command -v kimi >/dev/null 2>&1 && [ -n \"$UV_TRIPLE\" ]; then",
                    "  if ! command -v uv >/dev/null 2>&1; then",
                    "    UV_SHA=\"$([ \"$ARCH\" = x64 ] && echo f5721ccf97321af0b405ca7d615a830a332848e3dfb293bcd93e95c829ab37a9 || echo 0fde2c32458c8679c6abfd391a99a3c313527d777859ac2331aa9882bff0aa9e)\"",
                    "    TMP=\"$(mktemp)\"",
                    "    fetch_verified \"https://github.com/astral-sh/uv/releases/download/0.13.13/uv-${UV_TRIPLE}.tar.gz\" \"$UV_SHA\" \"$TMP\" && tar -xzf \"$TMP\" -C \"$HOME/.local/bin\" --strip-components=1 || true",
                    "    rm -f \"$TMP\"",
                    "  fi",
                    "  command -v uv >/dev/null 2>&1 && uv tool install --python 3.12 'kimi-cli==1.52.0' || true",
                    "fi ) &",
                    "PIDS+=($!)",
                ])
            case .codex, .copilot, .gemini, .pi:
                break
            }
        }
        lines.append("for pid in \"${PIDS[@]}\"; do wait \"$pid\" || true; done")
        return lines.joined(separator: "\n") + "\n"
    }

    private static func setupScript(
        serverName: String,
        domain: String,
        bootstrapSecret: String
    ) -> String {
        """
        #!/bin/bash
        set -Eeuo pipefail
        export HOME=/root
        export DEBIAN_FRONTEND=noninteractive

        SERVER_NAME='\(serverName)'
        CUSTOM_DOMAIN='\(domain)'
        LISTEN_TOKEN=$(openssl rand -hex 24)
        BOOTSTRAP_SECRET='\(bootstrapSecret)'
        CORE_AMD64_URL='\(herdrCoreAmd64URL)'
        CORE_AMD64_SHA='\(herdrCoreAmd64Sha256)'
        CORE_ARM64_URL='\(herdrCoreArm64URL)'
        CORE_ARM64_SHA='\(herdrCoreArm64Sha256)'
        COSIGN_VERSION='\(cosignVersion)'
        COSIGN_SHA256_AMD64='\(cosignSha256Amd64)'
        COSIGN_SHA256_ARM64='\(cosignSha256Arm64)'

        mkdir -p /opt/sheprd-relay/bootstrap/steps
        chmod 755 /opt/sheprd-relay
        chmod 700 /opt/sheprd-relay/bootstrap /opt/sheprd-relay/bootstrap/steps
        chmod -R go-rwx /var/lib/cloud/instance /var/lib/cloud/instances /opt/sheprd-server/setup.sh 2>/dev/null || true

        write_status() {
          (
            flock -x 9
            python3 - "${1:-}" "${2:-}" "${3:-}" "${4:-}" <<'PY'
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
        trap 'write_status "${STEP_ID:-setup}" failed "" "Server setup failed during ${STEP_ID:-setup} (line $LINENO)" || true' ERR

        hostnamectl set-hostname "$SERVER_NAME" || hostname "$SERVER_NAME" || true
        if [ -n "$CUSTOM_DOMAIN" ]; then
          DOMAIN="$CUSTOM_DOMAIN"
        else
          IP=$(curl -fsS --max-time 3 http://169.254.169.254/metadata/v1/interfaces/public/0/ipv4/address 2>/dev/null \\
            || curl -fsS --max-time 3 http://169.254.169.254/hetzner/v1/metadata/public-ipv4 2>/dev/null | cut -d/ -f1 \\
            || curl -fsS --max-time 3 http://169.254.169.254/latest/meta-data/public-ipv4 2>/dev/null \\
            || curl -fsS --max-time 5 https://api.ipify.org 2>/dev/null \\
            || curl -fsS --max-time 5 https://ifconfig.me/ip)
          DOMAIN="$(echo "$IP" | tr -d '[:space:]' | tr . -).sslip.io"
        fi
        RELAY_URL="https://${DOMAIN}"
        iptables -C OUTPUT -d 169.254.169.254 -m owner ! --uid-owner 0 -j REJECT 2>/dev/null \\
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
        ARCH=$(dpkg --print-architecture)
        case "$ARCH" in
          amd64) RUST_TARGET="x86_64-unknown-linux-musl"; CORE_URL="$CORE_AMD64_URL"; CORE_SHA="$CORE_AMD64_SHA"; COSIGN_SHA="$COSIGN_SHA256_AMD64" ;;
          arm64) RUST_TARGET="aarch64-unknown-linux-musl"; CORE_URL="$CORE_ARM64_URL"; CORE_SHA="$CORE_ARM64_SHA"; COSIGN_SHA="$COSIGN_SHA256_ARM64" ;;
          *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
        esac

        COSIGN="/usr/local/bin/cosign-${COSIGN_VERSION}"
        ensure_cosign() {
          if ! printf '%s  %s\n' "$COSIGN_SHA" "$COSIGN" | sha256sum -c --status 2>/dev/null; then
            curl -fsSL -o "${COSIGN}.dl" "https://github.com/sigstore/cosign/releases/download/${COSIGN_VERSION}/cosign-linux-${ARCH}"
            printf '%s  %s\n' "$COSIGN_SHA" "${COSIGN}.dl" | sha256sum -c --status
            chmod 755 "${COSIGN}.dl"
            mv "${COSIGN}.dl" "$COSIGN"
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

          WORK=$(mktemp -d)
          trap 'rm -rf "$WORK"' RETURN

          LATEST_URL=$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/sheprd-labs/sheprd/releases/latest)
          TAG="${LATEST_URL##*/}"
          VER="${TAG#v}"
          BASE="https://github.com/sheprd-labs/sheprd/releases/download/${TAG}"
          RC_BIN="sheprd-remote-control-${VER}-${RUST_TARGET}"
          ACP_TGZ="sheprd-acp-${VER}-linux-musl.tar.gz"

          curl -fsSL "$CORE_URL" -o "$WORK/herdr-core.tar.gz" & P1=$!
          curl -fsSL "$BASE/SHA256SUMS" -o "$WORK/SHA256SUMS" & P2=$!
          curl -fsSL "$BASE/$RC_BIN" -o "$WORK/$RC_BIN" & P3=$!
          curl -fsSL "$BASE/${RC_BIN}.sig" -o "$WORK/${RC_BIN}.sig" & P4=$!
          curl -fsSL "$BASE/${RC_BIN}.crt" -o "$WORK/${RC_BIN}.crt" & P5=$!
          curl -fsSL "$BASE/$ACP_TGZ" -o "$WORK/$ACP_TGZ" & P6=$!
          curl -fsSL "$BASE/${ACP_TGZ}.sig" -o "$WORK/${ACP_TGZ}.sig" & P7=$!
          curl -fsSL "$BASE/${ACP_TGZ}.crt" -o "$WORK/${ACP_TGZ}.crt" & P8=$!
          wait "$P1" "$P2" "$P3" "$P4" "$P5" "$P6" "$P7" "$P8"

          echo "$CORE_SHA  $WORK/herdr-core.tar.gz" | sha256sum -c --status
          (cd "$WORK" && grep -E "  (${RC_BIN}|${ACP_TGZ})$" SHA256SUMS | sha256sum -c --status)
          RELEASE_ID_RE='^https://github\\.com/sheprd-labs/sheprd/\\.github/workflows/release\\.yml@refs/heads/(main|release/[0-9a-f]{40})$'
          "$COSIGN" verify-blob \\
            --signature "$WORK/${RC_BIN}.sig" \\
            --certificate "$WORK/${RC_BIN}.crt" \\
            --certificate-identity-regexp "$RELEASE_ID_RE" \\
            --certificate-oidc-issuer https://token.actions.githubusercontent.com \\
            "$WORK/$RC_BIN"
          "$COSIGN" verify-blob \\
            --signature "$WORK/${ACP_TGZ}.sig" \\
            --certificate "$WORK/${ACP_TGZ}.crt" \\
            --certificate-identity-regexp "$RELEASE_ID_RE" \\
            --certificate-oidc-issuer https://token.actions.githubusercontent.com \\
            "$WORK/$ACP_TGZ"

          tar -xzf "$WORK/herdr-core.tar.gz" -C "$WORK" herdr-core
          install -m 755 "$WORK/herdr-core" /usr/local/bin/herdr-core
          ln -sf /usr/local/bin/herdr-core /usr/local/bin/hc
          install -m 755 "$WORK/$RC_BIN" /usr/local/bin/sheprd-remote-control
          ln -sf /usr/local/bin/sheprd-remote-control /usr/local/bin/herdr-remote-control

          mkdir -p "$WORK/acp"
          tar -xzf "$WORK/$ACP_TGZ" -C "$WORK/acp"
          ACP_FOUND=$(find "$WORK/acp" -type f -name "sheprd-acp*${RUST_TARGET}*" -o -type f -name "sheprd-acp" | head -n 1)
          [ -n "$ACP_FOUND" ] && install -m 755 "$ACP_FOUND" /usr/local/bin/sheprd-acp
          write_status sheprd done "Sheprd binaries verified"
          STEP_ID="services"
          write_status services running "Starting Sheprd daemons..."

          STATE_DIR="/home/sheprd/.local/state/sheprd/remote"
          python3 - "$STATE_DIR" "$RELAY_URL" "$LISTEN_TOKEN" <<'PY'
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
          chown -R sheprd:sheprd "$STATE_DIR"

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
        ExecStart=/usr/local/bin/sheprd-remote-control serve --state-dir /home/sheprd/.local/state/sheprd/remote --port 7443 --bind 127.0.0.1 --relay ${RELAY_URL}
        Restart=always
        RestartSec=2
        LimitNOFILE=65536
        [Install]
        WantedBy=multi-user.target
        UNIT

          systemctl daemon-reload
          systemctl enable --now herdr-core.service sheprd-remote-control.service
          for _ in $(seq 1 80); do
            [ -S "$STATE_DIR/control.sock" ] && [ -f "$STATE_DIR/tls/ca.pem" ] && break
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
          DASH_TOKEN=$(head -c 32 /dev/urandom | base64 | tr -d '/+=\n')
          printf 'RELAY_DASHBOARD_TOKEN=%s\nRELAY_LISTEN_TOKEN=%s\n' "$DASH_TOKEN" "$LISTEN_TOKEN" > .env
          printf 'https://%s/dashboard\naccess token: %s\nlisten token: %s\n' "$DOMAIN" "$DASH_TOKEN" "$LISTEN_TOKEN" > /root/sheprd-relay-login.txt
          (umask 022; mkdir -p bans bootstrap; [ -f bans/list ] || printf '# One address or range per line\n' > bans/list)
          chmod 755 bans
          chmod 700 bootstrap
          chmod 644 bans/list
          mkdir -p quic
          chown 65532:65532 quic
          chmod 700 quic

          printf 'RELAY_DOMAIN=%s\nBOOTSTRAP_SECRET=%s\n' "$DOMAIN" "$BOOTSTRAP_SECRET" > compose.env
          chmod 600 compose.env
          docker compose --env-file compose.env up -d caddy
          write_status https done "HTTPS ready; verifying private relay..."

          STEP_ID="relay"
          write_status relay running "Verifying private relay image with cosign..."

          IMAGE_REPO="ghcr.io/sheprd-labs/sheprd-relay"
          PAYLOAD=$("$COSIGN" verify "${IMAGE_REPO}:latest" \\
            --certificate-identity-regexp '^https://github\\.com/sheprd-labs/(sheprd|relay)/\\.github/workflows/relay-image\\.yml@refs/heads/main$' \\
            --certificate-oidc-issuer https://token.actions.githubusercontent.com)
          DIGEST=$(python3 -c 'import json,sys; d=json.load(sys.stdin); s=sorted({x["critical"]["image"]["docker-manifest-digest"] for x in d}); print(s[0] if len(s)==1 else "")' <<<"$PAYLOAD")
          if ! printf '%s' "$DIGEST" | grep -Eqx 'sha256:[0-9a-f]{64}'; then
            echo "sheprd-relay cosign verification failed" >&2
            exit 1
          fi
          VERIFIED="${IMAGE_REPO}@${DIGEST}"
          printf 'RELAY_DOMAIN=%s\nRELAY_IMAGE=%s\nBOOTSTRAP_SECRET=%s\n' "$DOMAIN" "$VERIFIED" "$BOOTSTRAP_SECRET" > compose.env
          chmod 600 compose.env
          RELAY_IMAGE="$VERIFIED" docker compose --env-file compose.env up -d relay
          write_status relay done "Private relay running"
        }

        install_sheprd & PID_SHEPRD=$!
        install_relay & PID_RELAY=$!
        SHEPRD_RC=0
        RELAY_RC=0
        wait "$PID_SHEPRD" || SHEPRD_RC=$?
        wait "$PID_RELAY" || RELAY_RC=$?
        if [ "$SHEPRD_RC" -ne 0 ] || [ "$RELAY_RC" -ne 0 ]; then
          write_status "" "" "" "Server setup failed (sheprd=${SHEPRD_RC}, relay=${RELAY_RC})" || true
          exit 1
        fi

        STEP_ID="services"
        write_status services running "Enrolling device & generating server keys..."

        STATE_DIR="/home/sheprd/.local/state/sheprd/remote"
        FINGERPRINT=$(openssl x509 -in "$STATE_DIR/tls/ca.pem" -noout -fingerprint -sha256 | sed 's/.*=//')
        RELAY_INFO_JSON=$(sudo -u sheprd /usr/local/bin/sheprd-remote-control relay-info --state-dir "$STATE_DIR" 2>/dev/null || true)
        if [ -z "$RELAY_INFO_JSON" ]; then
          PROBE_DIR=$(mktemp -d)
          ssh-keygen -q -t ed25519 -N "" -f "$PROBE_DIR/id"
          PROBE_PUB=$(cut -d' ' -f1-2 "$PROBE_DIR/id.pub")
          PROBE_IN=$(python3 - "$PROBE_PUB" <<'PY'
        import base64, json, os, sys
        from subprocess import check_output
        pem = check_output(["openssl", "ecparam", "-name", "prime256v1", "-genkey", "-noout"])
        der = check_output(["openssl", "ec", "-pubout", "-conv_form", "compressed", "-outform", "DER"], input=pem)
        dial = base64.urlsafe_b64encode(der[-33:]).rstrip(b"=").decode()
        tunnel = base64.urlsafe_b64encode(os.urandom(32)).rstrip(b"=").decode()
        print(json.dumps({"name": "bootstrap-probe", "via": "bootstrap", "dial": dial, "tunnel": tunnel, "ssh_key": sys.argv[1]}))
        PY
        )
          RELAY_INFO_JSON=$(printf '%s' "$PROBE_IN" | sudo -u sheprd /usr/local/bin/sheprd-remote-control desktop-enroll --state-dir "$STATE_DIR")
          PROBE_ID=$(python3 - "$STATE_DIR/devices.json" <<'PY'
        import json, sys
        d = json.load(open(sys.argv[1]))
        ids = [x["id"] for x in d.get("devices", []) if x.get("name") == "bootstrap-probe"]
        print(ids[-1] if ids else "")
        PY
        )
          [ -n "$PROBE_ID" ] && sudo -u sheprd /usr/local/bin/sheprd-remote-control revoke --state-dir "$STATE_DIR" --device "$PROBE_ID" || true
          rm -rf "$PROBE_DIR"
        fi

        write_status services done "Publishing encrypted bootstrap info..."
        STEP_ID="ready"
        write_status ready running "Publishing encrypted bootstrap info..."

        python3 - "$SERVER_NAME" "$RELAY_URL" "$FINGERPRINT" "$RELAY_INFO_JSON" "$LISTEN_TOKEN" <<'PY'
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
        """
    }
}
