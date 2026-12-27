#!/usr/bin/env bash
# Copies a push relay's secrets, made by make-secrets.sh (and optional fcm/
# secrets for Android), to its droplet over SSH and (re)starts the relay there:
#
#   deploy/push-relay/install-secrets.sh ~/push-sandbox root@203.0.113.7
#
# They replace the droplet's secrets as a whole, once its start.sh has
# checked them: it refuses a missing file, a config for the other
# environment, or any key the relay cannot load, and keeps the old secrets
# until the relay answers with the new ones.
set -euo pipefail

[ "$#" -eq 2 ] || { echo "usage: $0 DIR USER@HOST" >&2; exit 2; }
dir=$1 host=$2
files=(relay-key.pem credential-secret)
for file in "${files[@]}"; do
  [ -f "$dir/$file" ] || { echo "no $dir/$file; make them with make-secrets.sh" >&2; exit 2; }
done

providers=0
if [ -f "$dir/apns/config.json" ]; then
  providers=$((providers + 1))
  files+=(apns/config.json)
  # The APNs keys: apns/AuthKey.p8 for one app, or each key file a list of
  # apps names. The relay's --check on the droplet refuses one that is missing.
  keys=0
  for key in "$dir"/apns/*.p8; do
    [ -f "$key" ] || continue
    files+=("apns/${key##*/}")
    keys=$((keys + 1))
  done
  [ "$keys" -gt 0 ] || { echo "no APNs key in $dir/apns; make them with make-secrets.sh" >&2; exit 2; }
fi

if [ -f "$dir/fcm/config.json" ]; then
  providers=$((providers + 1))
  files+=(fcm/config.json)
  [ -f "$dir/fcm/attestation-roots.pem" ] || {
    echo "no $dir/fcm/attestation-roots.pem; fetch Google's attestation roots (deploy/push-relay/README.md)" >&2
    exit 2
  }
  files+=(fcm/attestation-roots.pem)
  # Service account JSON files: fcm/service-account.json for one app, or each
  # service_account_file a list of apps names.
  accounts=0
  for account in "$dir"/fcm/*.json; do
    [ -f "$account" ] || continue
    name=${account##*/}
    [ "$name" = "config.json" ] && continue
    files+=("fcm/$name")
    accounts=$((accounts + 1))
  done
  [ "$accounts" -gt 0 ] || { echo "no FCM service account .json in $dir/fcm" >&2; exit 2; }
fi

[ "$providers" -gt 0 ] || {
  echo "no $dir/apns/config.json or $dir/fcm/config.json; make secrets first" >&2
  exit 2
}

# The key before a rotation, so handles sealed to it still open, and the
# tokens that turn on /dashboard and /metrics. All are optional.
for optional in relay-key-previous.pem dashboard-token metrics-token; do
  if [ -f "$dir/$optional" ]; then
    files+=("$optional")
  fi
done

# start.sh unpacks them into a fresh directory under its lock, so a dropped
# connection or a second install leaves the old secrets in place, and swaps
# them in only once the relay's own --check accepts them. macOS tar adds no
# AppleDouble files with COPYFILE_DISABLE.
COPYFILE_DISABLE=1 tar -C "$dir" -cf - "${files[@]}" |
  ssh "$host" NEW_SECRETS=1 /opt/sheprd-push-relay/start.sh
