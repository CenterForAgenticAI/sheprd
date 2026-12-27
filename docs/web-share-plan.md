# Plan: Web shares through a relay

A computer publishes a local web server at a public HTTPS address through its
relay, so any browser reaches it with a valid certificate and no Tailscale,
CA profile, or app. The first target is the Sheprd web UI that
`sheprd-remote-control` already serves, installed as a PWA from anywhere.
Any local port comes next, and so does any other app that uses these
relays. Read `AGENTS.md` and `docs/relay-plan.md` first; their rules apply
throughout.

```text
https://k7q2m9xw.h4x8a2pf.fra1.sheprd-relay.dev
          │        │        │
          │        │        └─ relay zone: one per relay, delegated to it
          │        └────────── host label: one per computer and relay
          └─────────────────── share label: random, one per share
```

## Decisions

| Question | Decision |
| --- | --- |
| Who ends TLS | **The computer** (decided 2026-11-28). The relay reads only the SNI in the TLS ClientHello and forwards the raw TLS bytes, as Tailscale Funnel does. It stays a blind pipe and never holds a share's certificate or key. The rejected option, the ngrok style, has the relay end TLS with one wildcard certificate, which lets it read every request. |
| Domain | **`sheprd-relay.dev`** (decided 2026-11-28), used only for shares and kept apart from `sheprd.org`, so abuse on a share never marks the official site or its cookies. `.dev` is on the HSTS preload list, so browsers reach shares over HTTPS only. Each relay gets its own zone, `REGION.sheprd-relay.dev`. Self-hosted relays use any zone they can delegate. |
| Certificates | **A wildcard for each computer and relay**, `*.HOST.REGION.sheprd-relay.dev`, issued from Let's Encrypt by the computer through ACME DNS-01. The relay answers DNS for its zone and lets each listener set only its own `_acme-challenge` record. A certificate per share, through TLS-ALPN-01, would need no DNS server, but would publish every share name in Certificate Transparency logs within minutes and use up Let's Encrypt's limit of 50 new certificates per registered domain per week. |
| Random names | The share label is random (80 bits, base32) and never reaches CT logs, because only the host's wildcard is logged. A name that is hard to guess is not access control: anything beyond the Sheprd UI sits behind a gate (Access). Readable names such as `myapp.HOST…` can come later as an option. |
| Where it lives | **Relay:** `sheprd-relay`'s `web_share` module, a runtime opt-in (`--web-zone`), still free of other workspace crates. **Listener side:** the relay's existing `client` feature (`Listener::set_web`, `set_acme`, `Pending::arrival`, and `web_share::HostLabel`), so other apps reuse it (Other apps). **Sheprd:** a `web_share` module in `sheprd-remote-control`, which already holds the relay listeners and keeps running when the GUI closes. |
| No web shares | Zero-config `IP.sslip.io` relays: their DNS cannot be delegated. |

## `sheprd-relay.dev`

- **Delegation, at the registrar:** for each relay, `fra1 NS ns.fra1` with
  glue `ns.fra1 A/AAAA` set to that relay's address. Everything under
  `fra1.sheprd-relay.dev` is answered by that relay's DNS. The apex keeps a
  plain page that explains what the domain is and gives the abuse contact.
- **Public Suffix List:** add `*.sheprd-relay.dev` (private section), which
  makes each `HOST.REGION.sheprd-relay.dev` its own site. This is a security
  requirement, not a convenience. Without it, one share can set cookies for
  `.fra1.sheprd-relay.dev` and read or overwrite them on every other
  computer's shares ("cookie tossing"). Browsers would also treat all shares
  as one site. As a side effect, it gives each computer its own Let's
  Encrypt limit. The PSL review takes weeks, so file it in Phase 0. Until it
  lands, web shares stay off on Sheprd's public relays.
- **CAA:** each relay serves
  `0 issue "letsencrypt.org; validationmethods=dns-01"` for its zone, so no
  other CA, and no other validation method, can issue for a share name.
- **Limits before the PSL entry:** 50 new wildcards a week across the whole
  domain (renewals are exempt), enough for testing. Ask Let's Encrypt for a
  higher limit only if the PSL entry is refused.

## The Sheprd PWA

An installed PWA, its service worker, and its Web Push subscription are tied
to one origin, so the Sheprd UI does not get a random label each time:

- Its label is random once, then kept: `SHARE` is fixed for the Sheprd
  target of this computer on this relay, and the computer's relay key (and
  so `HOST`) does not rotate while the share is on. "New address" in Settings
  makes a new label and drops the old one.
- It stays on the relay it was installed from. Moving it to another relay
  changes the origin. The existing home-origin rules
  (`docs/remote-control-plan.md`, One app, many addresses) let that relay's
  origin race the LAN addresses as another address of the same app.
- Pairing a browser works as it does today, with dual approval. The QR or
  link opens the share origin instead of a LAN address, and no CA profile is
  needed, so this becomes the easiest way to pair a phone without the iOS
  app.

## Other apps

The relay serves apps other than Sheprd (`docs/relay-plan.md`). Web shares
keep that:

- Nothing in the relay's web feature knows about Sheprd: host labels, zones,
  messages, and limits only. A relay operator offers web shares to every
  listener that proves a key, or only to those holding its listen token.
- The relay's `client` feature gives a listener what it needs: the host
  label, the `web` and `acme_txt` messages, and browsers' streams. A DNS-01
  helper that returns a certificate and key may join it with Phase 2. TLS
  termination and what is served stay the app's choice.
- `PROTOCOL.md` documents it for apps in other languages, with vectors.

Note that this changes one line of `docs/session-sharing-plan.md`. It says the
viewer "does not try to turn a tunnel into an arbitrary browser HTTP origin."
That plan stays as it is. Web shares are a separate feature with their own
opt-in, and that line should point here.

## Flow

```text
browser ──TCP 443, TLS──▶ relay (peeks at SNI) ══ relay session ══▶ computer
   └──────────── TLS, end to end: the computer holds the key ──────────┘
                                                       │
                       Sheprd web UI (in process) or 127.0.0.1:PORT
```

1. The computer reads `/v1/info` first and goes on only if it names a
   `web` zone: a relay older than web shares closes a listener that sends
   the new messages, and with it the computer's paired devices' sessions.
   It then sends `{"t":"web","on":true}` (QUIC `0x24`), answered `ok`, or
   `unsupported` by a relay without a zone. Both sides derive the host
   label from the route, `base32(SHA-256("sheprd-relay/web/v1\0" ‖
   route))[..16]`, so the relay never has to say it.
2. The computer asks Let's Encrypt for `*.HOST.ZONE` and sends the
   DNS-01 value over its authenticated listen socket:
   `{"t":"acme_txt","value"}`. The relay serves it at
   `_acme-challenge.HOST.ZONE` for 10 minutes, keeps it in memory only,
   and holds one value per route. The certificate and its key stay on the
   computer, mode 0600, and are renewed at two thirds of their lifetime.
   Renewals of the same name are exempt from the weekly limit.
3. A browser resolves `SHARE.HOST.ZONE`. The relay's DNS answers its own A
   and AAAA records for every share name of a well-formed host label, and
   answers with no records, not a refusal, for names and types in the zone
   that have none (DNS, below).
4. The relay accepts TCP 443 and reads the ClientHello, limited to 16 KiB
   and 5 s. If the SNI is a share of a host with web shares on, it opens a
   session to that route with the existing `incoming`/accept machinery,
   marked `web`: the listener hears the browser's address
   (`incoming_web`, or a QUIC stream starting `0x11`), then the ClientHello
   and everything after it as opaque bytes. A share whose host takes no
   browsers gets a TLS `unrecognized_name` alert. Any other name, the
   relay's own included, goes to Caddy with a PROXY protocol v2 header, so
   Caddy still sees the caller's address.
5. The computer ends TLS, maps the share label to its target, and serves the
   request. An unknown label, or one that has expired or been stopped,
   closes the connection.

No Noise layer is needed inside these sessions: the browser's TLS is the
end-to-end layer. Browsers send SNI in plain text because the zone publishes
no ECH config.

## Relay (`crates/sheprd-relay`, built)

Built in `web_share` (names, the ClientHello reader, the visitor header),
`web_share::edge` (the TCP port), `web_share::dns` (the zone), and
`hub/web.rs` (admission). It is a runtime opt-in, not a cargo feature: with
no `--web-zone`, nothing listens and listeners asking get `unsupported`.

- **Options:** `--web-zone`, `--web-listen` (TCP, 443 from outside),
  `--web-fallback HOST:PORT` (where other names go, with a PROXY protocol v2
  header), `--web-dns` (UDP and TCP, 53 from outside), `--web-address` (what
  names resolve to), `--max-web-sessions-per-route` (16), and
  `--web-visits-per-minute` (240). `deploy/relay/compose.web.yml` puts the
  relay on TCP 443 and Caddy behind it (`Caddyfile.web`).
- **DNS:** a hand-written authoritative responder for the zone only: A and
  AAAA for `ns.ZONE` and every share name of a well-formed host, SOA, NS,
  and CAA at the apex, TXT for `_acme-challenge.HOST`. A name that exists
  but has no record of the type asked (CAA at `HOST.ZONE`, so a CA climbs
  to the apex's) gets an empty NOERROR answer with the SOA. Other names in
  the zone are NXDOMAIN, names outside it REFUSED, and it never recurses. Per address it
  allows 6,000 questions a minute. Past that, UDP answers are cut to the
  question with TC set rather than dropped, since a UDP source can be
  forged, so a real resolver retries over TCP, where the limit holds.
- **Admission:** browsers are anonymous dialers, so they are opt-in at
  three levels: the operator sets a zone, the listener turns web shares on,
  and the listener chooses which share labels it serves. Browsers are
  counted apart from the owner's devices (64 per route), against the
  session limit per address and its wide block, and under their own rate.
  A change of dial keys never ends their sessions; turning web shares off
  does.
- **Metrics:** `relay_web_visits_total` by outcome, and the `web`
  connection kind, never naming a label or an address, and gauges of hosts
  with web shares on, hosts turned off, and hosts that set a DNS-01 value in
  the last week.
- **Kill switch:** `--web-block-file` names a file of host labels, share
  names, or URLs, re-read every 30 seconds. A host in it loses its browsers'
  sessions and its DNS-01 value at once, browsers get `unrecognized_name`,
  and its listener hears `busy`, which clients already retry; its devices
  and every other host are untouched. The dashboard stays read-only.
- **Protocol:** "Web shares" in `PROTOCOL.md`, `vectors/web_share.json`,
  status 10 `unsupported`. Older relays close a listener that sends the new
  messages, counting it as malformed, so clients must read `web` in
  `/v1/info` first; `Listener::set_web` says so, and Phase 2 checks it
  before sending anything.

## Computer (`sheprd-remote-control`, `web_share`)

Built for the Sheprd web app (Phase 2a), behind `[remote] web_share = true`
(the daemon's `--web-share`):

- **Which relay:** the first one the daemon listens on. It reads that
  relay's `/v1/info` with the connection (`client::reach_with_info`) and
  sends nothing about web shares to a relay that names no zone, whose
  status says so (`no_zone`).
- **ACME:** `instant-acme` on the ring provider, DNS-01 for
  `*.HOST.ZONE`, the value set through the listener (`set_acme`). The
  account (one per CA directory), the share label, the chain, and its key
  live in the daemon's state under `web-share/`, 0600. A certificate is
  renewed with a third of its life left; a failure waits 15 minutes,
  doubling to 6 hours. `--acme-directory URL` and `--acme-root FILE` point
  it at Let's Encrypt staging or a private CA.
- **TLS:** `tokio-rustls` with the share's certificate, HTTP/1.1. A name
  other than the share's own under the same wildcard is closed after the
  handshake: the relay routes by host, so the label is checked here.
- **Web app target:** served in process by the same axum router phones use
  on the network, keyed by the browser's address and marked as relayed.
  The share's origin joins this computer's origins while it serves, so
  the web app's own API calls are admitted.
- **CT watch:** for Let's Encrypt production, the daemon keeps the normalized
  serial numbers of certificates it requested (`web-share/known-serials.json`,
  0600) and periodically queries Certificate Transparency (`crt.sh`) for
  unexpired certificates under `HOST.ZONE`. Any unexpected serial logs a
  warning and surfaces in `WebShareState::Ready { warning }`, `sheprd remote
  status`, and Settings > Remote control.
- **Status:** `sheprd remote status` prints `Web share: URL`, or why it
  waits (`waiting`, `no_zone`, `issuing`, `failed` with the whole error), plus
  any CT warning.
- **Tests:** `web_share/tests.rs` runs a browser through a loopback relay
  to the router with a locally issued wildcard; `web_share/tests/pebble.rs`
  (opt-in, `SHEPRD_TEST_PEBBLE`, `SHEPRD_TEST_PEBBLE_CERTS`) gets a real
  certificate from Pebble, Let's Encrypt's test CA, checked against the
  relay's DNS, then loads the web app trusting only Pebble's root.

Still to do for Phase 2: the Settings toggle and `sheprd web share --sheprd`,
`web list`, `web stop`; pairing a browser from the share's origin; and a
run against Let's Encrypt staging on a delegated zone.

Later, for ports (Phase 3):

- **Port target:** a reverse proxy to `127.0.0.1:PORT` (hyper, with
  WebSocket upgrades). It forwards `X-Forwarded-For`, `X-Forwarded-Proto`,
  and `Host`, and never connects to an address other than loopback. Dev
  servers that check `Host` (Vite's `allowedHosts`) need the share name:
  `sheprd web share` prints it.
- **Records:** share id, label, target, access mode, expiry, and creator, in
  the daemon's state. They survive restarts until they expire or are stopped.

## Access

- **Sheprd UI:** its own pairing and authentication. Nothing new.
- **Ports, by default:** a link token. The share URL carries `?k=TOKEN`
  once. The computer swaps it for a `Secure; HttpOnly; SameSite=Lax` cookie
  scoped to that host and redirects to a clean URL. Requests without the
  cookie get a plain 403 page.
- **Ports, `--public`:** no gate, chosen explicitly, with a shorter default
  expiry (1 hour).
- Every share has an expiry (24 hours by default). The share appears in
  Sheprd's sharing indicator, and you can stop it from the desktop, the CLI,
  or the phone.

## Interface

Per the CLI contract, each action gets its command, help, tests, and docs
when it ships:

```text
sheprd web share --sheprd [--relay NAME] [--expires 1h]
sheprd web share --port 3000 [--public] [--expires 24h] [--json]
sheprd web list [--json]
sheprd web stop ID
```

- **Desktop:** Settings > Remote control gets "Open on the web through a
  relay". The ports UI gets "Share publicly…" on a listening port, which
  shows the URL, a copy button, the expiry, and Stop.
- **Phone:** later, a list of shares with Stop.

## Phases

| Phase | Delivers | Gate |
| --- | --- | --- |
| 0. Spike | A relay test that routes by SNI and splices to a listener (done: `web_quic.rs` runs real TLS through it). DNS-01 issuance against Pebble through the relay's DNS. File the PSL entry for `*.sheprd-relay.dev`, and delegate one test zone. | Pebble issues a wildcard through the relay's DNS, and the PSL request is filed. |
| 1. Relay (built) | SNI router, DNS, listener messages, limits, metrics, `PROTOCOL.md` and vectors, `deploy/relay` docs for the NS record, and `compose.web.yml` (relay on TCP 443, Caddy behind it). | Bit flips and cuts of the ClientHello and DNS parsers never panic. Existing QUIC and WebSocket tests pass unchanged. The QUIC `client` listener supports them (`set_web`, `set_acme`, `Pending::arrival`); `client-ws` does not yet. |
| 2. Sheprd UI on the web | ACME, TLS, and the in-process UI target (built, behind `[remote] web_share`). The Settings toggle, `sheprd web share --sheprd`, `web list`, `web stop`. | A phone on cellular opens the UI on a self-hosted relay with a valid certificate and no profile installed. |
| 3. Any port | Reverse proxy, link-token gate, `--port`, `--public`, and the ports UI button. | WebSocket and HMR through the share. A request without a token is refused. |
| 4. Public relays | Zones under `sheprd-relay.dev` for Sheprd's relays, an abuse contact and takedown process, the operator kill switch (built), and per-host caps (built: sessions, visits, hosts and certificates per address). The number of share labels is not capped: the relay does not know which are real, so a visitor could spend a computer's allowance with made-up names. Steps in the [runbook](web-share-runbook.md), policy [drafted](web-share-abuse-policy.md). | The PSL entry has landed and the abuse policy is written. Until then, web shares stay off on Sheprd's relays. |

## Threats and limits

- **The relay** sees visitor and computer addresses, timing, sizes, and
  which host label each visitor reaches, and it can deny service. Through
  its DNS it could also obtain a certificate for a host label and pose as
  that computer. This is the cost of relay-controlled DNS. Mitigations: a CAA
  record pinning the zone to Let's Encrypt, and the computer watching CT for
  certificates under its host label that it did not request and warning.
  For Sheprd's relays, document that the operator is trusted in this way,
  much as Tailscale is trusted for Funnel.
- **CT** logs each host's wildcard, which links a host label to a period of
  use. It does not reveal share labels.
- **Abuse:** phishing or malware hosted on a share can burn the share
  domain. That is why `sheprd-relay.dev` is separate from `sheprd.org`,
  and the PSL entry limits browser reputation damage to that one host. A
  relay that cannot read the content cannot show an interstitial warning
  page, so takedown means turning the host label off.
- **Multiple relays:** a share lives on one relay, chosen nearest to the
  computer. Moving it to another relay when the first is down is deferred.
- **HTTP/3:** not offered for shares, because UDP 443 belongs to the relay's
  QUIC.
