//! Fast parallel Ubuntu 24.04 cloud-init generator that deploys full Sheprd
//! (`herdr-core` + `sheprd-acp` + `sheprd-remote-control`) alongside a private
//! cosign-verified `sheprd-relay` + Caddy HTTPS/QUIC proxy on a DigitalOcean
//! droplet. Private client keys never leave the user's device; only public
//! keys enter cloud-init.

use super::{
    error::{Error, Result},
    sizes::CodingAgent,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};

/// Pinned Caddy image digest (kept in step with `deploy/relay/compose.yml`).
pub const CADDY_IMAGE: &str =
    "caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0";
/// Pinned cosign release and per-architecture SHA-256 (matching `deploy/relay/cloud-init.yml`).
pub const COSIGN_VERSION: &str = "v2.6.5";
pub const COSIGN_SHA256_AMD64: &str =
    "c3b4f5410e608af03a5eb0aaac84a4313d8da131248e08ff1759ac70c79d1644";
pub const COSIGN_SHA256_ARM64: &str =
    "426193b4c5da4d4d643e822f48fe0cc8a476ca1782a272704831f5a0cef716d7";

/// Pre-enrollment public keys for a desktop (SSH-over-relay) or phone client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientEnrollment {
    Desktop {
        name: String,
        dial: String,
        tunnel: String,
        ssh_key: String,
    },
    Phone {
        device_id: String,
        name: String,
        public_key: String,
        dial: String,
        tunnel: String,
    },
}

/// Inputs to render one droplet's cloud-init user data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudInitParams {
    pub server_name: String,
    pub custom_domain: Option<String>,
    pub bootstrap_secret: String,
    pub enrollment: Option<ClientEnrollment>,
    pub agents: Vec<CodingAgent>,
}

/// Validates and normalizes a server hostname (RFC 1123 label).
pub fn normalize_server_name(raw: &str) -> Result<String> {
    let name = raw.trim().to_ascii_lowercase();
    let valid = !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !valid {
        return Err(Error::InvalidName(raw.to_owned()));
    }
    Ok(name)
}

/// Validates an optional DNS domain name.
pub fn normalize_domain(raw: &str) -> Result<Option<String>> {
    let trimmed = raw.trim().trim_matches('.').to_ascii_lowercase();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let labels: Vec<&str> = trimmed.split('.').collect();
    let valid = trimmed.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    if !valid {
        return Err(Error::InvalidDomain(raw.to_owned()));
    }
    Ok(Some(trimmed))
}

/// Generates 32 random bytes encoded as base64url without padding (43 safe ASCII chars).
pub fn random_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(Error::Entropy)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Generates a default server hostname like `sheprd-nyc3-4f2a`.
pub fn default_server_name(region: &str) -> Result<String> {
    let mut bytes = [0u8; 2];
    getrandom::fill(&mut bytes).map_err(Error::Entropy)?;
    let suffix = format!("{:02x}{:02x}", bytes[0], bytes[1]);
    let clean_region: String = region
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    let region_part = if clean_region.is_empty() {
        "cloud"
    } else {
        clean_region.as_str()
    };
    Ok(format!("sheprd-{region_part}-{suffix}"))
}

fn render_compose() -> String {
    format!(
        r#"name: sheprd-relay

services:
  relay:
    image: ${{RELAY_IMAGE:-ghcr.io/sheprd-labs/sheprd-relay:latest}}
    restart: unless-stopped
    env_file: .env
    environment:
      RELAY_BEHIND_PROXY: "1"
      RELAY_PUBLIC_HOST: ${{RELAY_DOMAIN:?set RELAY_DOMAIN}}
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
      nofile: {{ soft: 65536, hard: 65536 }}
    logging:
      driver: local
      options: {{ max-size: "10m", max-file: "3" }}

  caddy:
    image: {CADDY_IMAGE}
    restart: unless-stopped
    ports:
      - "80:80"
      - "443:443"
    environment:
      RELAY_DOMAIN: ${{RELAY_DOMAIN:?set RELAY_DOMAIN}}
      BOOTSTRAP_SECRET: ${{BOOTSTRAP_SECRET:?set BOOTSTRAP_SECRET}}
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
"#
    )
}

fn render_caddyfile() -> &'static str {
    r#"{
	servers {
		protocols h1 h2
	}
}

{$RELAY_DOMAIN} {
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
			header Authorization "Bearer {$BOOTSTRAP_SECRET}"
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
			header Authorization "Bearer {$BOOTSTRAP_SECRET}"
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
"#
}

fn render_agents_script(agents: &[CodingAgent]) -> String {
    let mut script = String::from(
        "#!/bin/bash\nset -uo pipefail\n\
export HOME=/home/sheprd\n\
export PATH=\"$HOME/.local/bin:$HOME/.opencode/bin:/usr/local/bin:/usr/bin:/bin\"\n\
mkdir -p \"$HOME/.local/bin\"\n\
case \"$(uname -m)\" in\n\
  x86_64|amd64) ARCH=\"x64\"; UV_TRIPLE=\"x86_64-unknown-linux-gnu\" ;;\n\
  aarch64|arm64) ARCH=\"arm64\"; UV_TRIPLE=\"aarch64-unknown-linux-gnu\" ;;\n\
  *) ARCH=\"\"; UV_TRIPLE=\"\" ;;\n\
esac\n\
fetch_verified() {\n\
  local url=\"$1\" sha=\"$2\" dst=\"$3\"\n\
  [ -n \"$sha\" ] && curl -fsSL \"$url\" -o \"$dst\" && printf '%s  %s\\n' \"$sha\" \"$dst\" | sha256sum -c - >/dev/null 2>&1\n\
}\n",
    );
    let mut npm_packages: Vec<&'static str> = Vec::new();
    for agent in agents {
        match agent {
            CodingAgent::Claude => {
                npm_packages.push("@agentclientprotocol/claude-agent-acp@0.115.0");
            }
            CodingAgent::Codex => {
                npm_packages.push("@openai/codex@0.174.0");
                npm_packages.push("@agentclientprotocol/codex-acp@2.13.0");
            }
            CodingAgent::Copilot => npm_packages.push("@github/copilot@1.0.121"),
            CodingAgent::Gemini => npm_packages.push("@google/gemini-cli@0.72.0"),
            CodingAgent::Pi => {
                npm_packages.push("@mariozechner/pi-coding-agent@0.73.1");
                npm_packages.push("pi-acp@0.0.35");
            }
            CodingAgent::OpenCode | CodingAgent::Kimi => {}
        }
    }
    if !npm_packages.is_empty() {
        script.push_str(
            "if ! command -v npm >/dev/null 2>&1 && [ -n \"$ARCH\" ]; then\n\
  NODE_SHA=\"$([ \"$ARCH\" = x64 ] && echo c54118104acc524633b5abe106bbf44a53126ec8b4e5fa105cb92b5d7de8a1a1 || echo 8bd3dc69eee8f3f226315a80d7d1d4faccf217a4c8fae500168ac2e38f3bdba3)\"\n\
  NODE_TGZ=\"$(mktemp)\"\n\
  if fetch_verified \"https://nodejs.org/dist/v22.23.5/node-v22.23.5-linux-${ARCH}.tar.gz\" \"$NODE_SHA\" \"$NODE_TGZ\"; then\n\
    tar -xzf \"$NODE_TGZ\" -C \"$HOME/.local\" --strip-components=1\n\
  fi\n\
  rm -f \"$NODE_TGZ\"\n\
fi\n",
        );
    }
    script.push_str("PIDS=()\n");
    if !npm_packages.is_empty() {
        script.push_str(&format!(
            "( if command -v npm >/dev/null 2>&1; then npm install --ignore-scripts -g --prefix \"$HOME/.local\" {} || true; fi ) &\nPIDS+=($!)\n",
            npm_packages.join(" ")
        ));
    }
    for agent in agents {
        match agent {
            CodingAgent::Claude => script.push_str(
                "( if ! command -v claude >/dev/null 2>&1 && [ -n \"$ARCH\" ]; then\n\
  CLAUDE_SHA=\"$([ \"$ARCH\" = x64 ] && echo a2df1f41bb00250992926420d0063f89b127cb81abdd284dbefb80c50ff1d026 || echo 50c305fcb8912851ce774429131d94ed6f84edbe3d8d0ed7a59dade5d893acc0)\"\n\
  TMP=\"$(mktemp)\"\n\
  fetch_verified \"https://downloads.claude.ai/claude-code-releases/2.1.332/linux-${ARCH}/claude\" \"$CLAUDE_SHA\" \"$TMP\" && install -m 0755 \"$TMP\" \"$HOME/.local/bin/claude\" || true\n\
  rm -f \"$TMP\"\n\
fi ) &\nPIDS+=($!)\n",
            ),
            CodingAgent::OpenCode => script.push_str(
                "( if ! command -v opencode >/dev/null 2>&1 && [ -n \"$ARCH\" ]; then\n\
  OC_SHA=\"$([ \"$ARCH\" = x64 ] && echo 51a439e5522d4dd05c2ac8e97cf3cfddeffdc3d4116f644acb901741d940fdff || echo d9728b00903624972871c9c19d5c66a1851f8499d532c93666acf5a465454a5e)\"\n\
  TMP=\"$(mktemp)\"\n\
  fetch_verified \"https://github.com/anomalyco/opencode/releases/download/v2.4.5/opencode-linux-${ARCH}.tar.gz\" \"$OC_SHA\" \"$TMP\" && tar -xzf \"$TMP\" -C \"$HOME/.local/bin\" opencode || true\n\
  rm -f \"$TMP\"\n\
fi ) &\nPIDS+=($!)\n",
            ),
            CodingAgent::Kimi => script.push_str(
                "( if ! command -v kimi >/dev/null 2>&1 && [ -n \"$UV_TRIPLE\" ]; then\n\
  if ! command -v uv >/dev/null 2>&1; then\n\
    UV_SHA=\"$([ \"$ARCH\" = x64 ] && echo f5721ccf97321af0b405ca7d615a830a332848e3dfb293bcd93e95c829ab37a9 || echo 0fde2c32458c8679c6abfd391a99a3c313527d777859ac2331aa9882bff0aa9e)\"\n\
    TMP=\"$(mktemp)\"\n\
    fetch_verified \"https://github.com/astral-sh/uv/releases/download/0.13.13/uv-${UV_TRIPLE}.tar.gz\" \"$UV_SHA\" \"$TMP\" && tar -xzf \"$TMP\" -C \"$HOME/.local/bin\" --strip-components=1 || true\n\
    rm -f \"$TMP\"\n\
  fi\n\
  command -v uv >/dev/null 2>&1 && uv tool install --python 3.12 'kimi-cli==1.52.0' || true\n\
fi ) &\nPIDS+=($!)\n",
            ),
            CodingAgent::Codex | CodingAgent::Copilot | CodingAgent::Gemini | CodingAgent::Pi => {}
        }
    }
    script.push_str("for pid in \"${PIDS[@]}\"; do wait \"$pid\" || true; done\n");
    script
}

fn render_enrollment_json(enrollment: &Option<ClientEnrollment>) -> Result<String> {
    let value = match enrollment {
        Some(ClientEnrollment::Desktop {
            name,
            dial,
            tunnel,
            ssh_key,
        }) => serde_json::json!({
            "kind": "desktop",
            "name": name,
            "via": "DigitalOcean",
            "dial": dial,
            "tunnel": tunnel,
            "ssh_key": ssh_key,
        }),
        Some(ClientEnrollment::Phone {
            device_id,
            name,
            public_key,
            dial,
            tunnel,
        }) => serde_json::json!({
            "kind": "phone",
            "device_id": device_id,
            "name": name,
            "public_key": public_key,
            "dial": dial,
            "tunnel": tunnel,
        }),
        None => serde_json::json!({ "kind": "none" }),
    };
    serde_json::to_string(&value).map_err(|error| Error::Format(error.to_string()))
}

/// Renders the complete `#cloud-config` user data for a fast, full Sheprd +
/// relay Ubuntu 24.04 DigitalOcean droplet.
pub fn render_cloud_init(params: &CloudInitParams) -> Result<String> {
    let server_name = normalize_server_name(&params.server_name)?;
    let domain = params
        .custom_domain
        .as_deref()
        .map(normalize_domain)
        .transpose()?
        .flatten()
        .unwrap_or_default();
    let pinned = crate::core_install::pinned()?;
    let core_amd64 = pinned
        .targets
        .get("linux-x86_64")
        .ok_or(crate::core_install::Error::NoPinnedBuild("linux-x86_64"))?;
    let core_arm64 = pinned
        .targets
        .get("linux-aarch64")
        .ok_or(crate::core_install::Error::NoPinnedBuild("linux-aarch64"))?;

    let compose_b64 = STANDARD.encode(render_compose().as_bytes());
    let caddyfile_b64 = STANDARD.encode(render_caddyfile().as_bytes());
    let enroll_b64 = STANDARD.encode(render_enrollment_json(&params.enrollment)?.as_bytes());
    let agents_b64 = STANDARD.encode(render_agents_script(&params.agents).as_bytes());

    let setup_script = format!(
        r#"#!/bin/bash
set -Eeuo pipefail
export HOME=/root
export DEBIAN_FRONTEND=noninteractive

SERVER_NAME='{server_name}'
CUSTOM_DOMAIN='{domain}'
# Generated on-host so the long-lived relay listen token never sits in cloud-init user-data.
LISTEN_TOKEN=$(openssl rand -hex 24)
BOOTSTRAP_SECRET='{bootstrap_secret}'
CORE_AMD64_URL='{core_amd64_url}'
CORE_AMD64_SHA='{core_amd64_sha}'
CORE_ARM64_URL='{core_arm64_url}'
CORE_ARM64_SHA='{core_arm64_sha}'
COSIGN_VERSION='{COSIGN_VERSION}'
COSIGN_SHA256_AMD64='{COSIGN_SHA256_AMD64}'
COSIGN_SHA256_ARM64='{COSIGN_SHA256_ARM64}'

mkdir -p /opt/sheprd-relay/bootstrap/steps
chmod 755 /opt/sheprd-relay
chmod 700 /opt/sheprd-relay/bootstrap /opt/sheprd-relay/bootstrap/steps
# Lock down cloud-init user-data copies on disk so non-root users cannot read BOOTSTRAP_SECRET.
chmod -R go-rwx /var/lib/cloud/instance /var/lib/cloud/instances /opt/sheprd-server/setup.sh 2>/dev/null || true

write_status() {{
  (
    flock -x 9
    python3 - "${{1:-}}" "${{2:-}}" "${{3:-}}" "${{4:-}}" <<'PY'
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
    steps.append({{"id": sid, "label": label, "state": st}})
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
payload = {{
    "phase": phase,
    "message": read_file("_message", "Setting up server..."),
    "progress": pct,
    "steps": steps,
    "error": err_text,
}}
tmp = "/opt/sheprd-relay/bootstrap/status.json.tmp"
dst = "/opt/sheprd-relay/bootstrap/status.json"
fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, "w") as f:
    json.dump(payload, f)
os.chmod(tmp, 0o600)
os.replace(tmp, dst)
PY
  ) 9>/opt/sheprd-relay/bootstrap/.status.lock
}}

STEP_ID="firewall"
trap 'write_status "${{STEP_ID:-setup}}" failed "" "Server setup failed during ${{STEP_ID:-setup}} (line $LINENO)" || true' ERR

hostnamectl set-hostname "$SERVER_NAME" || hostname "$SERVER_NAME" || true
if [ -n "$CUSTOM_DOMAIN" ]; then
  DOMAIN="$CUSTOM_DOMAIN"
else
  IP=$(curl -fsS --max-time 3 http://169.254.169.254/metadata/v1/interfaces/public/0/ipv4/address 2>/dev/null \
    || curl -fsS --max-time 3 http://169.254.169.254/latest/meta-data/public-ipv4 2>/dev/null \
    || curl -fsS --max-time 5 https://api.ipify.org 2>/dev/null \
    || curl -fsS --max-time 5 https://ifconfig.me/ip)
  DOMAIN="$(echo "$IP" | tr -d '[:space:]' | tr . -).sslip.io"
fi
RELAY_URL="https://${{DOMAIN}}"
# Block cloud metadata service (IMDS) for all non-root users so unprivileged processes
# and coding agents can never read cloud-init user-data after setup finishes.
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
ARCH=$(dpkg --print-architecture)
case "$ARCH" in
  amd64)
    RUST_TARGET="x86_64-unknown-linux-musl"
    CORE_URL="$CORE_AMD64_URL"
    CORE_SHA="$CORE_AMD64_SHA"
    COSIGN_SHA="$COSIGN_SHA256_AMD64"
    ;;
  arm64)
    RUST_TARGET="aarch64-unknown-linux-musl"
    CORE_URL="$CORE_ARM64_URL"
    CORE_SHA="$CORE_ARM64_SHA"
    COSIGN_SHA="$COSIGN_SHA256_ARM64"
    ;;
  *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

COSIGN="/usr/local/bin/cosign-${{COSIGN_VERSION}}"
ensure_cosign() {{
  if ! printf '%s  %s\n' "$COSIGN_SHA" "$COSIGN" | sha256sum -c --status 2>/dev/null; then
    curl -fsSL -o "${{COSIGN}}.dl" "https://github.com/sigstore/cosign/releases/download/${{COSIGN_VERSION}}/cosign-linux-${{ARCH}}"
    printf '%s  %s\n' "$COSIGN_SHA" "${{COSIGN}}.dl" | sha256sum -c --status
    chmod 755 "${{COSIGN}}.dl"
    mv "${{COSIGN}}.dl" "$COSIGN"
  fi
}}
ensure_cosign

install_sheprd() {{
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

  # Resolve latest release version via redirect (no GitHub API rate limit).
  LATEST_URL=$(curl -fsSLI -o /dev/null -w '%{{url_effective}}' https://github.com/sheprd-labs/sheprd/releases/latest)
  TAG="${{LATEST_URL##*/}}"
  VER="${{TAG#v}}"
  BASE="https://github.com/sheprd-labs/sheprd/releases/download/${{TAG}}"
  RC_BIN="sheprd-remote-control-${{VER}}-${{RUST_TARGET}}"
  ACP_TGZ="sheprd-acp-${{VER}}-linux-musl.tar.gz"

  curl -fsSL "$CORE_URL" -o "$WORK/herdr-core.tar.gz" &
  P1=$!
  curl -fsSL "$BASE/SHA256SUMS" -o "$WORK/SHA256SUMS" &
  P2=$!
  curl -fsSL "$BASE/$RC_BIN" -o "$WORK/$RC_BIN" &
  P3=$!
  curl -fsSL "$BASE/${{RC_BIN}}.sig" -o "$WORK/${{RC_BIN}}.sig" &
  P4=$!
  curl -fsSL "$BASE/${{RC_BIN}}.crt" -o "$WORK/${{RC_BIN}}.crt" &
  P5=$!
  curl -fsSL "$BASE/$ACP_TGZ" -o "$WORK/$ACP_TGZ" &
  P6=$!
  curl -fsSL "$BASE/${{ACP_TGZ}}.sig" -o "$WORK/${{ACP_TGZ}}.sig" &
  P7=$!
  curl -fsSL "$BASE/${{ACP_TGZ}}.crt" -o "$WORK/${{ACP_TGZ}}.crt" &
  P8=$!
  wait "$P1" "$P2" "$P3" "$P4" "$P5" "$P6" "$P7" "$P8"

  echo "$CORE_SHA  $WORK/herdr-core.tar.gz" | sha256sum -c --status
  (cd "$WORK" && grep -E "  (${{RC_BIN}}|${{ACP_TGZ}})$" SHA256SUMS | sha256sum -c --status)
  RELEASE_ID_RE='^https://github\.com/sheprd-labs/sheprd/\.github/workflows/release\.yml@refs/heads/(main|release/[0-9a-f]{{40}})$'
  "$COSIGN" verify-blob \
    --signature "$WORK/${{RC_BIN}}.sig" \
    --certificate "$WORK/${{RC_BIN}}.crt" \
    --certificate-identity-regexp "$RELEASE_ID_RE" \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com \
    "$WORK/$RC_BIN"
  "$COSIGN" verify-blob \
    --signature "$WORK/${{ACP_TGZ}}.sig" \
    --certificate "$WORK/${{ACP_TGZ}}.crt" \
    --certificate-identity-regexp "$RELEASE_ID_RE" \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com \
    "$WORK/$ACP_TGZ"

  tar -xzf "$WORK/herdr-core.tar.gz" -C "$WORK" herdr-core
  install -m 755 "$WORK/herdr-core" /usr/local/bin/herdr-core
  ln -sf /usr/local/bin/herdr-core /usr/local/bin/hc
  install -m 755 "$WORK/$RC_BIN" /usr/local/bin/sheprd-remote-control
  ln -sf /usr/local/bin/sheprd-remote-control /usr/local/bin/herdr-remote-control

  mkdir -p "$WORK/acp"
  tar -xzf "$WORK/$ACP_TGZ" -C "$WORK/acp"
  ACP_FOUND=$(find "$WORK/acp" -type f -name "sheprd-acp*${{RUST_TARGET}}*" -o -type f -name "sheprd-acp" | head -n 1)
  if [ -n "$ACP_FOUND" ]; then
    install -m 755 "$ACP_FOUND" /usr/local/bin/sheprd-acp
  fi
  write_status sheprd done "Sheprd binaries verified"
  STEP_ID="services"
  write_status services running "Starting Sheprd daemons..."

  STATE_DIR="/home/sheprd/.local/state/sheprd/remote"
  python3 - "$STATE_DIR" "$RELAY_URL" "$LISTEN_TOKEN" <<'PY'
import json, os, sys, time
state_dir, relay_url, listen_token = sys.argv[1:4]
tokens_path = os.path.join(state_dir, "relay", "tokens.json")
with open(tokens_path, "w") as f:
    json.dump({{"tokens": {{relay_url: listen_token}}}}, f)
os.chmod(tokens_path, 0o600)
with open("/opt/sheprd-server/enrollment.json") as f:
    enroll = json.load(f)
if enroll.get("kind") == "phone":
    now_ms = int(time.time() * 1000)
    devices = {{
        "version": 1,
        "devices": [{{
            "id": enroll["device_id"],
            "name": enroll["name"],
            "public_key": enroll["public_key"],
            "created_ms": now_ms,
            "via": "DigitalOcean",
            "relay": {{"dial": enroll["dial"], "tunnel": enroll["tunnel"]}},
            "relay_ms": now_ms,
            "share_github": False,
        }}],
    }}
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
ExecStart=/usr/local/bin/sheprd-remote-control serve --state-dir /home/sheprd/.local/state/sheprd/remote --port 7443 --bind 127.0.0.1 --relay ${{RELAY_URL}}
Restart=always
RestartSec=2
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
UNIT

  systemctl daemon-reload
  systemctl enable --now herdr-core.service sheprd-remote-control.service

  for _ in $(seq 1 80); do
    if [ -S "$STATE_DIR/control.sock" ] && [ -f "$STATE_DIR/tls/ca.pem" ]; then
      break
    fi
    sleep 0.25
  done
}}

install_relay() {{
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

  # Bring Caddy up right away so /bootstrap/status is served over HTTPS while
  # cosign verifies the relay image and Sheprd finishes starting.
  printf 'RELAY_DOMAIN=%s\nBOOTSTRAP_SECRET=%s\n' "$DOMAIN" "$BOOTSTRAP_SECRET" > compose.env
  chmod 600 compose.env
  docker compose --env-file compose.env up -d caddy
  write_status https done "HTTPS ready; verifying private relay..."

  STEP_ID="relay"
  write_status relay running "Verifying private relay image with cosign..."

  IMAGE_REPO="ghcr.io/sheprd-labs/sheprd-relay"
  PAYLOAD=$("$COSIGN" verify "${{IMAGE_REPO}}:latest" \
    --certificate-identity-regexp '^https://github\.com/sheprd-labs/(sheprd|relay)/\.github/workflows/relay-image\.yml@refs/heads/main$' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com)
  DIGEST=$(python3 -c 'import json,sys; d=json.load(sys.stdin); s=sorted({{x["critical"]["image"]["docker-manifest-digest"] for x in d}}); print(s[0] if len(s)==1 else "")' <<<"$PAYLOAD")
  if ! printf '%s' "$DIGEST" | grep -Eqx 'sha256:[0-9a-f]{{64}}'; then
    echo "sheprd-relay cosign verification failed" >&2
    exit 1
  fi
  VERIFIED="${{IMAGE_REPO}}@${{DIGEST}}"
  printf 'RELAY_DOMAIN=%s\nRELAY_IMAGE=%s\nBOOTSTRAP_SECRET=%s\n' "$DOMAIN" "$VERIFIED" "$BOOTSTRAP_SECRET" > compose.env
  chmod 600 compose.env
  RELAY_IMAGE="$VERIFIED" docker compose --env-file compose.env up -d relay
  write_status relay done "Private relay running"
}}

install_sheprd &
PID_SHEPRD=$!
install_relay &
PID_RELAY=$!
SHEPRD_RC=0
RELAY_RC=0
wait "$PID_SHEPRD" || SHEPRD_RC=$?
wait "$PID_RELAY" || RELAY_RC=$?
if [ "$SHEPRD_RC" -ne 0 ] || [ "$RELAY_RC" -ne 0 ]; then
  write_status "" "" "" "Server setup failed (sheprd=${{SHEPRD_RC}}, relay=${{RELAY_RC}})" || true
  exit 1
fi

# Finalize bootstrap info once both Sheprd and the relay are up.
STEP_ID="services"
write_status services running "Enrolling device & generating server keys..."
STATE_DIR="/home/sheprd/.local/state/sheprd/remote"
FINGERPRINT=$(openssl x509 -in "$STATE_DIR/tls/ca.pem" -noout -fingerprint -sha256 | sed 's/.*=//')
DESKTOP_JSON="null"
ENROLL_KIND=$(python3 -c 'import json; print(json.load(open("/opt/sheprd-server/enrollment.json")).get("kind","none"))')
if [ "$ENROLL_KIND" = "desktop" ]; then
  DESKTOP_JSON=$(sudo -u sheprd /usr/local/bin/sheprd-remote-control desktop-enroll --state-dir "$STATE_DIR" < /opt/sheprd-server/enrollment.json)
fi

RELAY_INFO_JSON=$(sudo -u sheprd /usr/local/bin/sheprd-remote-control relay-info --state-dir "$STATE_DIR" 2>/dev/null || true)
if [ -z "$RELAY_INFO_JSON" ] && [ "$DESKTOP_JSON" = "null" ]; then
  # Compatibility path for published binaries before `relay-info`:
  # probe route & identity via one ephemeral desktop-enroll, then immediately revoke it.
  PROBE_DIR=$(mktemp -d)
  ssh-keygen -q -t ed25519 -N "" -f "$PROBE_DIR/id"
  PROBE_PUB=$(cut -d' ' -f1-2 "$PROBE_DIR/id.pub")
  PROBE_IN=$(python3 - "$PROBE_PUB" <<'PY'
import base64, json, os, sys
from subprocess import check_output
# Ephemeral P-256 compressed pubkey + random 32-byte X25519 pubkey for probe only.
pem = check_output(["openssl", "ecparam", "-name", "prime256v1", "-genkey", "-noout"])
der = check_output(["openssl", "ec", "-pubout", "-conv_form", "compressed", "-outform", "DER"], input=pem)
dial = base64.urlsafe_b64encode(der[-33:]).rstrip(b"=").decode()
tunnel = base64.urlsafe_b64encode(os.urandom(32)).rstrip(b"=").decode()
print(json.dumps({{"name": "bootstrap-probe", "via": "bootstrap", "dial": dial, "tunnel": tunnel, "ssh_key": sys.argv[1]}}))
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
  if [ -n "$PROBE_ID" ]; then
    sudo -u sheprd /usr/local/bin/sheprd-remote-control revoke --state-dir "$STATE_DIR" --device "$PROBE_ID" || true
  fi
  rm -rf "$PROBE_DIR"
fi

write_status services done "Publishing encrypted bootstrap info..."
STEP_ID="ready"
write_status ready running "Publishing encrypted bootstrap info..."

python3 - "$SERVER_NAME" "$RELAY_URL" "$FINGERPRINT" "$DESKTOP_JSON" "$RELAY_INFO_JSON" "$LISTEN_TOKEN" <<'PY'
import json, os, sys
computer, relay_url, fingerprint, desktop_raw, relay_raw, listen_token = sys.argv[1:7]
enroll = json.load(open("/opt/sheprd-server/enrollment.json"))
desktop = json.loads(desktop_raw) if desktop_raw != "null" else None
rinfo = json.loads(relay_raw) if relay_raw.strip() else (desktop or {{}})
payload = {{
    "computer": rinfo.get("computer") or computer,
    "relay": relay_url,
    "fingerprint": rinfo.get("fingerprint") or fingerprint,
    "route": rinfo.get("route", ""),
    "identity": rinfo.get("identity", ""),
    "relays": rinfo.get("relays") or [relay_url],
    "device": enroll.get("device_id") if enroll.get("kind") == "phone" else None,
    "desktop": desktop,
    "listen_token": listen_token,
}}
tmp = "/opt/sheprd-relay/bootstrap/info.json.tmp"
dst = "/opt/sheprd-relay/bootstrap/info.json"
fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, "w") as f:
    json.dump(payload, f)
os.chmod(tmp, 0o600)
os.replace(tmp, dst)
PY

write_status ready done "Server ready to connect"

# Shred cloud-init user-data residue on disk immediately so non-root processes cannot recover BOOTSTRAP_SECRET.
rm -f /var/lib/cloud/instance/user-data* /var/lib/cloud/instances/*/user-data* /opt/sheprd-server/setup.sh 2>/dev/null || true

# Auto-shred bootstrap metadata after 30 minutes.
systemd-run --unit=sheprd-bootstrap-shred --on-active=30m /bin/sh -c 'rm -rf /opt/sheprd-relay/bootstrap /opt/sheprd-server/enrollment.json' || true

# Install coding agents asynchronously as the unprivileged `sheprd` user
# (Node.js is SHA-256 verified into ~/.local and npm runs with --ignore-scripts).
if [ -s /opt/sheprd-server/install-agents.sh ]; then
  nohup sudo -u sheprd -H /opt/sheprd-server/install-agents.sh >/var/log/sheprd-agents.log 2>&1 &
fi
"#,
        bootstrap_secret = params.bootstrap_secret,
        core_amd64_url = core_amd64.url,
        core_amd64_sha = core_amd64.sha256,
        core_arm64_url = core_arm64.url,
        core_arm64_sha = core_arm64.sha256,
    );
    let setup_b64 = STANDARD.encode(setup_script.as_bytes());

    Ok(format!(
        r#"#cloud-config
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
    content: {compose_b64}
  - path: /opt/sheprd-relay/Caddyfile
    permissions: "0644"
    encoding: b64
    content: {caddyfile_b64}
  - path: /opt/sheprd-server/enrollment.json
    permissions: "0600"
    encoding: b64
    content: {enroll_b64}
  - path: /opt/sheprd-server/install-agents.sh
    permissions: "0755"
    encoding: b64
    content: {agents_b64}
  - path: /opt/sheprd-server/setup.sh
    permissions: "0700"
    encoding: b64
    content: {setup_b64}

runcmd:
  - /opt/sheprd-server/setup.sh
"#
    ))
}
