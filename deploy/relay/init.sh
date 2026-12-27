#!/usr/bin/env bash
# Prepare a standalone Compose directory on a Linux Docker host. Does not
# pull or run containers, rotate credentials, or print any secrets.
set -euo pipefail
cd "$(dirname "$0")"
fail() { echo "$*" >&2; exit 1; }
if [[ $# -lt 1 || $# -gt 2 || ( $# == 2 && $2 != --open ) ]]; then
  fail "usage: sudo bash init.sh relay.example.org [--open]"
fi
domain=$1
label='[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?'
[[ ${#domain} -le 253 && $domain =~ ^($label\.)+$label$ ]] || fail 'Use a lowercase DNS name, without scheme or port.'
for path in .env bans bans/list bans/web-hosts metrics metrics/token quic; do
  [[ ! -L $path ]] || fail "Refusing symlink: $path"
done
umask 077
if [[ ! -e .env ]]; then
  image=${RELAY_IMAGE:-}
  if [[ -f image.txt ]]; then image=$(<image.txt); fi
  [[ $image =~ ^ghcr\.io/sheprd-labs/sheprd-relay@sha256:[a-f0-9]{64}$ ]] || fail 'Set RELAY_IMAGE to the verified digest reference (see README.md).'
  tmp=$(mktemp .env.XXXXXXXX)
  trap 'rm -f "$tmp"' EXIT
  printf 'RELAY_DOMAIN=%s\nRELAY_IMAGE=%s\n' "$domain" "$image" > "$tmp"
  # /metrics answers only to this token, on its own port and over HTTPS.
  mkdir -p metrics
  if [[ ! -s metrics/token ]]; then
    token=$(openssl rand -hex 32)
    [[ $token =~ ^[0-9a-f]{64}$ ]] || fail 'Could not generate metrics token.'
    printf '%s\n' "$token" > metrics/token
  fi
  printf 'RELAY_METRICS_TOKEN_FILE=/metrics/token\n' >> "$tmp"
  if [[ ${2:-} != --open ]]; then
    token=$(openssl rand -hex 32)
    [[ $token =~ ^[0-9a-f]{64}$ ]] || fail 'Could not generate listen token.'
    printf 'RELAY_LISTEN_TOKEN=%s\n' "$token" >> "$tmp"
  fi
  ln "$tmp" .env
fi
[[ -f .env ]] || fail 'Missing .env.'
grep -Fxq "RELAY_DOMAIN=$domain" .env || fail 'Existing .env does not match this host.'
grep -Eq '^RELAY_IMAGE=ghcr\.io/sheprd-labs/sheprd-relay@sha256:[a-f0-9]{64}$' .env || fail 'Missing pinned image in .env.'
if [[ ${2:-} != --open ]]; then
  grep -Eq '^RELAY_LISTEN_TOKEN=.{16,}$' .env || fail 'No listen token. Configure .env or explicitly use --open.'
fi
chmod 600 .env
mkdir -p bans metrics quic
touch bans/list bans/web-hosts
chmod 755 bans
chmod 644 bans/list bans/web-hosts
chown -R 65532:65532 metrics quic
chmod 700 metrics quic
if [[ -f metrics/token ]]; then chmod 600 metrics/token; fi
printf 'Prepared https://%s. Review .env privately, then run docker compose up -d.\n' "$domain"
