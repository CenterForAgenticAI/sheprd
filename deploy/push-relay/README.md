# Running the push relay

`sheprd-push-relay` forwards sealed pushes from each user's
`sheprd-remote-control` daemon to Apple (APNs) and Google (FCM HTTP v1), so
the iOS and Android apps can get alerts and Live Activities without any push
key leaving our hands. `docs/apns-relay-plan.md` has the design.

One relay serves one push environment (APNs only, FCM only, or both), and the
daemon knows each by a name compiled into it (`crates/sheprd-apns/src/relay.rs`),
so there are exactly two:

| Environment | Name | For |
| --- | --- | --- |
| `production` | `push.sheprd.org` | TestFlight / App Store iOS builds and signed release Android builds |
| `sandbox` | `push-sandbox.sheprd.org` | Builds from Xcode and Android debug builds |

Phones get the credentials their handles carry from `POST /v1/attest` (iOS
App Attest) or `POST /v1/attest/android` (Android Keystore Key Attestation).
The sandbox relay takes only Xcode builds (development App Attest) and
sandbox-configured Android builds (for example `org.sheprd.remote.debug`); the
production relay takes only TestFlight / App Store iOS builds and release
Android builds.

## The image

CI (`.github/workflows/push-relay-image.yml`) builds the image natively for
amd64 and arm64, checks that each starts on throwaway secrets and answers,
and on every change to `main` publishes one multi-architecture image, signed
with cosign and with build provenance:

```text
ghcr.io/sheprd-labs/sheprd-push-relay:latest
ghcr.io/sheprd-labs/sheprd-push-relay:sha-COMMIT
```

Before the first deploy, make the package public once (GitHub > the
organization > Packages > sheprd-push-relay > Package settings > Change
visibility), or droplets cannot pull it without credentials.

To check an image by hand, verify its signature against the workflow that
signs it, and deploy the digest it prints, never the tag:

```sh
cosign verify ghcr.io/sheprd-labs/sheprd-push-relay:latest \
  --certificate-identity https://github.com/sheprd-labs/sheprd/.github/workflows/push-relay-image.yml@refs/heads/main \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  | jq -r '.[0].critical.image."docker-manifest-digest"'
```

`scripts/push-relay-image.sh amd64` builds and checks it locally, as CI does.
The pinned base images, Caddy, BuildKit, and cosign follow
`deploy/relay/README.md` ("Pinned images"); move them together.

## Secrets

The relay reads one directory, mounted read-only, and refuses any key file
others can read:

| File | What |
| --- | --- |
| `apns/AuthKey.p8` | Optional (required when `apns/config.json` is present): the APNs key from the Apple Developer site, for this environment |
| `apns/config.json` | Optional (at least one of APNs or FCM is required): `team_id`, `key_id`, `topic` (`so.pen.herdr.remote`), and `sandbox`; or a list of apps (below) |
| `fcm/config.json` | Optional (at least one of APNs or FCM is required): `package_name`, `signature_digests` (APK signing certificate SHA-256 hex), `sandbox`, optional `allow_software_attestation`; or a list of apps (below) |
| `fcm/service-account.json` | Required when `fcm/config.json` is present (or each `service_account_file` named in a list): Firebase / Google Cloud service account JSON with `Firebase Cloud Messaging API Admin` (`firebase.messaging`) permission |
| `fcm/attestation-roots.pem` | Required when `fcm/config.json` is present: PEM-encoded Google Android Key Attestation root CA certificates |
| `relay-key.pem` | The relay's P-256 key (PKCS#8 PEM); phones seal handles to its public half |
| `relay-key-previous.pem` | Optional: the key before a rotation, so older handles still open |
| `credential-secret` | 32 random bytes as hex, keying the device credentials |
| `dashboard-token` | Optional: the token for `/dashboard` (24 or more characters; `make-secrets.sh` writes 32 random bytes as hex). Without it, the dashboard is not served |
| `metrics-token` | Optional: the token for `/metrics`, made the same way and given to Prometheus only. Without it, `/metrics` takes the `dashboard-token`, as older relays did, and with neither it is not served |

Make the base APNs + relay secrets on your own machine, once per environment:

```sh
deploy/push-relay/make-secrets.sh sandbox ~/Downloads/AuthKey_XYZ9876543.p8 ABCDE12345 XYZ9876543 ~/sheprd-push-sandbox
```

It refuses a directory that exists, and prints the relay's public key, which
the offline root key signs once attestation is built.

### Android (FCM)

To enable Android push notifications on the same relay (or on an FCM-only
relay), create `fcm/` inside your secrets directory with `0600` permissions:

1. Fetch Google's current Android Hardware Attestation root certificates
   (includes the 2026 RKP ECDSA P-384 root):

   ```sh
   (umask 077; mkdir -p ~/sheprd-push-production/fcm && \
     curl -fsSL https://android.googleapis.com/attestation/root | jq -r '.[]' \
       > ~/sheprd-push-production/fcm/attestation-roots.pem)
   ```

2. Place the Firebase service account JSON (Firebase Console > Project
   settings > Service accounts > Generate new private key) at
   `fcm/service-account.json` (`chmod 600`).
3. Write `fcm/config.json` (`chmod 600`) for one Android app, or a list of
   apps (below):

   ```json
   {
     "package_name": "org.sheprd.remote",
     "signature_digests": [
       "<release-keystore-sha256-hex>",
       "<google-play-app-signing-sha256-hex>"
     ],
     "sandbox": false,
     "allow_software_attestation": false
   }
   ```

   For `push-sandbox.sheprd.org`, use `"package_name": "org.sheprd.remote.debug"`,
   your debug keystore SHA-256, and `"sandbox": true`.

### Several apps

One relay can push for several iOS apps (each with its own topic, team, and
APNs key) and several Android apps (each with its own package name, signing
certificate digests, and Firebase service account), instead of running one
relay per app.

For iOS, replace `apns/config.json` with a list, and put each key it names in
`apns/`:

```json
{
  "apps": [
    { "team_id": "ABCDE12345", "key_id": "XYZ9876543",
      "topic": "so.pen.herdr.remote", "key_file": "AuthKey.p8" },
    { "team_id": "FGHIJ67890", "key_id": "KLM4567890",
      "topic": "com.example.notes", "key_file": "AuthKey_KLM4567890.p8" }
  ]
}
```

For Android, replace `fcm/config.json` with a list, and put each service
account `.json` it names in `fcm/`:

```json
{
  "apps": [
    {
      "package_name": "org.sheprd.remote",
      "signature_digests": ["<64-hex-sha256>"],
      "service_account_file": "service-account.json"
    },
    {
      "package_name": "com.example.notes",
      "signature_digests": ["<64-hex-sha256>"],
      "service_account_file": "notes-service-account.json"
    }
  ]
}
```

- `key_file` (APNs) is a file name in `apns/` ending in `.p8` (`AuthKey.p8`
  when left out). `service_account_file` (FCM) is a file name in `fcm/` ending
  in `.json` other than `config.json` (`service-account.json` when left out).
  `install-secrets.sh` copies every `apns/*.p8` and every `fcm/*.json`, so the
  relay refuses any other name.
- Two iOS apps of one team may share the same `key_file` with the same
  `key_id`; one file named with another team or key id is refused. Two Android
  apps in one Firebase project may share the same `service_account_file`, or
  separate projects may each have their own `.json` file.
- `sandbox` defaults to `false`, and every APNs and FCM app must agree with
  the others and with the droplet: one relay still serves one environment.
- **Keep the app the relay served alone first.** Credentials phones got
  before the list name no app, and belong to the first app on that platform.
  Newer credentials name their app by a hash of `TEAM_ID.bundle.id` (iOS) or
  `package_name` (Android), so reordering the rest later does not move them.
- A phone's attestation says which app it is (App Attest's RP ID hash on iOS,
  or `attestationApplicationId` package name + APK signing digest on Android),
  so the relay issues a credential only to a configured app, and a handle
  pushes only with its own app's APNs key or Firebase service account.
  Removing an app refuses its handles; their phones attest again and are
  refused too.
- Single-app `apns/config.json` and `fcm/config.json` files keep working
  unchanged, as each platform's first app.

`sheprd-push-relay --secrets DIR --check` loads both lists as the relay would
and logs each APNs and FCM app it would push for. `install-secrets.sh` copies
every `apns/*.p8`, `fcm/*.json`, and `fcm/attestation-roots.pem`. A droplet
made before multi-app APNs checks for `apns/AuthKey.p8` and a top-level
`sandbox` in its `start.sh`; an existing dual APNs+FCM droplet created after
multi-app APNs can accept `fcm/` secrets right away (its `start.sh` unpacks
everything and validates it with `--check`), while FCM-only droplets need the
updated `start.sh` from `create-droplet.sh` (see Recovery, step 3, which keeps
the reserved IP).

**Keep that directory offline**, in a password manager or on an encrypted
disk. `relay-key.pem` and `credential-secret` must survive the droplet: a
relay with new ones answers `refused` to every handle phones made, and each
phone repairs itself only when it next opens. None of them go in user data,
which the droplet's metadata service and DigitalOcean's API both hand out.

## DigitalOcean

```sh
doctl auth init
doctl compute ssh-key list                    # your key's id
PUSH_RELAY_SSH_KEYS=12345678 deploy/push-relay/create-droplet.sh sandbox fra1
```

It makes one `s-1vcpu-1gb` droplet, `sheprd-push-relay-sandbox`, tagged
`sheprd-push-relay`, with only ports 22, 80, and 443 open, and a reserved IP
for it, so the name keeps pointing at a rebuilt droplet. It refuses to make
a second droplet for an environment. Then:

1. Add an A record for `push-sandbox.sheprd.org` to the reserved IP it
   printed. Caddy keeps asking Let's Encrypt for a certificate until the name
   resolves.
2. Copy the secrets over, which starts the relay:

   ```sh
   deploy/push-relay/install-secrets.sh ~/sheprd-push-sandbox root@RESERVED_IP
   ```

3. `curl https://push-sandbox.sheprd.org/healthz` answers `ok`.

Do the same with `production` for `push.sheprd.org`, with the production APNs
key and its own secrets.

Adding a DigitalOcean Cloud Firewall in front is worth it: inbound TCP 80 and
443, and 22 from your own address only. Outbound needs DNS, APNs
(`17.0.0.0/8`, TCP 443), FCM & Google OAuth (`fcm.googleapis.com` and
`oauth2.googleapis.com`, TCP 443), Let's Encrypt, GHCR, and Ubuntu's mirrors.

### What a droplet runs

`/opt/sheprd-push-relay/start.sh`, which the user data writes. One run at a
time holds its lock, from staging new secrets to the relay answering; a
second run while one is going refuses to start.

1. It checks the secrets: every file is there, and `apns/config.json` and/or
   `fcm/config.json` (one app, or every app in a list) are for the environment
   this droplet serves. New secrets from `install-secrets.sh` arrive on stdin
   and are unpacked into `secrets.new`.
2. Like the relay's droplets, it installs cosign by pinned SHA-256, verifies
   `ghcr.io/sheprd-labs/sheprd-push-relay:latest` against
   `push-relay-image.yml` on `main`, and writes the digest the signature
   covers to `compose.env`. A missing or foreign signature leaves the running
   relay alone.
3. New secrets then go through that image's `sheprd-push-relay --check`,
   which loads them exactly as the relay does, so an empty or malformed key
   is refused here. Refused ones are deleted and nothing else changes.
   Accepted ones become `secrets`, and the old ones wait in `secrets.old`.
4. It gives the secrets and `data/` to the image's user (65532), private to
   it, recreates the relay container, which reads its secrets only as it
   starts, and makes sure Caddy runs.
5. It asks the relay for `/healthz` from Caddy's container for up to 30
   seconds. With an answer, `secrets.old` goes; without one, the old secrets
   come back and the relay is recreated on them.

At first boot it stops at step 1, with `no secrets/apns/config.json` in
`/var/log/cloud-init-output.log`, until `install-secrets.sh` runs it.

The relay keeps revocations in SQLite at `/opt/sheprd-push-relay/data`, so
they survive restarts (`--store`, plan "Storage"). Nothing there is useful
to a thief: no tokens, payloads, or secrets.

## Updating

```sh
ssh root@RESERVED_IP /opt/sheprd-push-relay/start.sh
```

It verifies `:latest` and moves to its digest. To run a digest you verified
yourself, set `PUSH_RELAY_IMAGE=ghcr.io/sheprd-labs/sheprd-push-relay@sha256:…`
in front. Run compose there only with `--env-file compose.env`, which holds
the digest last verified.

A restart costs nothing a push depends on: each push carries its own handle,
so the next one works at once.

## Monitoring

- `https://DOMAIN/healthz` answers `ok`, for an uptime check.
- `docker compose --env-file compose.env logs relay` on the droplet. Logs
  hold no tokens, payloads, or addresses.
- `https://DOMAIN/dashboard`: a read-only page, live each second, signed in
  to with the `dashboard-token`. Three wrong tokens block that address for
  15 minutes; a sign-in lasts 12 hours, and a restart signs everyone out.
- `https://DOMAIN/metrics`: the same numbers and more for Prometheus, with
  the `metrics-token` as a bearer token, read here without putting it on a
  command line:

  ```sh
  printf 'header = "Authorization: Bearer %s"\n' "$(cat ~/sheprd-push-sandbox/metrics-token)" |
    curl -sS -K - https://push-sandbox.sheprd.org/metrics
  ```

  A Prometheus job sets `authorization: { credentials_file: … }` and
  `scheme: https` ([docs/metrics.md](../../docs/metrics.md) has one, and
  every series). A missing or wrong token gets 401, and an address that keeps
  trying gets 429; the right token is always let in.

Each exists only when the secrets hold its token; without one, it answers
404. For a collector on the same machine, `--metrics 127.0.0.1:PORT` also
serves `/metrics` alone, with no token, on loopback only. Caddy passes every path to the relay, which checks the token
itself. The main series, all since the relay started:

| Series | What |
| --- | --- |
| `sheprd_push_relay_pushes_total{outcome}` | Pushes by the reply the daemon got: `delivered`, `gone`, `refused`, `limited`, `expired`, `invalid`, `unavailable` |
| `sheprd_push_relay_push_types_total{type}` | Pushes asked for, by `alert`, `background`, `liveactivity` |
| `sheprd_push_relay_push_platforms_total{platform}` | Pushes routed upstream, by `apns` and `fcm` |
| `sheprd_push_relay_attestations_total{outcome}` | `issued`, `invalid`, `refused`, `limited`, `unavailable` |
| `sheprd_push_relay_challenges_total{outcome}` | `issued`, `limited`, `unavailable` |
| `sheprd_push_relay_revocations_total{outcome}` | Revocations by reply |
| `sheprd_push_relay_limited_total{limit}` | Refusals by rate limit: `source`, `attest`, `device`, `handle`, `revoke`, `apns` (Apple's 429), and `fcm` (Google's 429) |
| `sheprd_push_relay_attested_devices` | Distinct devices that attested |
| `sheprd_push_relay_active_devices{window}` | Distinct devices pushed to in the last `24h` and `7d` |
| `sheprd_push_relay_device_events_skipped_total{count}` | Attestations (`attested`) and pushes (`active`) left out of the device counts because they were full; each event counts, so one device can be skipped many times |
| `sheprd_push_relay_dashboard_logins_total{outcome}` | Dashboard sign-ins |

No label carries an address, token, handle, device, or payload. Devices
are counted in memory by the id their credential carries, an attested App
Attest key, hashed under a key drawn at start, never written down or
logged, and at most 131,072 of each kind; a restart starts every count
again. The 7-day count reaches its full meaning only after a week of
uptime.

To turn them on for a relay that has none, or to change a token, write it to
the secrets directory you keep offline and install it as usual, which
restarts the relay:

```sh
(umask 077; openssl rand -hex 32 > ~/sheprd-push-sandbox/dashboard-token)
(umask 077; openssl rand -hex 32 > ~/sheprd-push-sandbox/metrics-token)
deploy/push-relay/install-secrets.sh ~/sheprd-push-sandbox root@RESERVED_IP
```

Once a relay has started with a `metrics-token`, one written over that file
where it runs is read within 30 seconds, without a restart.

## Recovery

If the host, the APNs key, or the relay key may be in someone else's hands.
Try it once on the sandbox relay before production is offered to anyone.

1. Revoke the APNs key in the Apple Developer site (Certificates, Identifiers
   & Profiles > Keys), and make a new one for the same environment.
2. Make new secrets with `make-secrets.sh` into a new directory.
3. Delete the droplet, and make a clean one in the same region, keeping its
   reserved IP so DNS needs no change:
   `PUSH_RELAY_RESERVED_IP=IP PUSH_RELAY_SSH_KEYS=… deploy/push-relay/create-droplet.sh ENVIRONMENT REGION`.
4. `install-secrets.sh` the new secrets.
5. Sign the new relay key with the offline root key, and publish the
   signature where phones fetch it (with attestation, not built yet).
6. Phones pick up the new key at their next attest. Old handles stop
   working, and daemons drop them as stale.

The offline root key never touches the server or CI.
