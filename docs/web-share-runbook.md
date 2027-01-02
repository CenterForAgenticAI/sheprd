# Web shares on the public relays: operator runbook

How to take `sheprd-relay.dev` from today to web shares and webhooks on
Sheprd's public relays, in order, with a check after each step. The design
is in the [web share plan](web-share-plan.md), Phase 4. Policy text is in the
[abuse policy](web-share-abuse-policy.md). Replace `<ANGLE BRACKETS>`.

**Do not set `RELAY_WEB_ZONE_ISOLATED=1` before Part C.** It states that the
Public Suffix List (PSL) entry exists. Without the entry, one computer's
share can set cookies for every other computer's.

## Where things stand

Looked up on 2026-12-25, over public DNS, RDAP, and HTTPS:

| Item | State |
| --- | --- |
| Live relays | `sfo3.relay.sheprd.org` and `ams3.relay.sheprd.org`. `fra1.relay.sheprd.org`, which older docs name, does not resolve. |
| Relays' addresses | IPv4 only |
| `sheprd-relay.dev` registration | Namecheap, expires **2027-11-16**: under the PSL's two years |
| Its DNS | Namecheap's (`dns1` and `dns2.registrar-servers.com`), no zones delegated |
| Its mail | Namecheap forwarding is set up; which addresses exist is not visible |
| Its web page | An `http` redirect; **`https` times out**, and browsers use only `https` for `.dev` |
| PSL entry | None, and no request found |

## What can be done when

| Today | After this branch is on `main` | Only after the PSL entry has landed and reached browsers |
| --- | --- | --- |
| A1 to A4 | B1 | C1 to C6 |
| A5, A6 once A1 to A3 are done | | |

The PSL project gives no date and may refuse. It says projects with fewer
than 2,000 to 3,000 users "are quite likely to be declined". Have a true
number ready before filing.

## Part A: the domain (today)

**A1. Renew the domain.** At Namecheap, extend `sheprd-relay.dev` so that it
expires more than two years after the day you file; three more years leaves
room. Turn on auto-renew. More than one year must always remain afterwards.

```sh
curl -sL https://rdap.org/domain/sheprd-relay.dev |
  jq -r '.events[] | select(.eventAction == "expiration").eventDate'
```

**A2. Make the mailboxes.** Under Namecheap > Domain > Email Forwarding, add
`abuse`, `security`, and `hostmaster` (the relay's zone names the last in its
SOA for its own subdomain, so it is a courtesy). Send mail to each from an
outside account and confirm it arrives.

**A3. Serve the apex over HTTPS.** Put a small static site at
`https://sheprd-relay.dev` (Cloudflare, as sheprd.org, or any host) with:

- `/`: what the domain is, linking to `/abuse`;
- `/abuse`: the approved text of the [abuse policy](web-share-abuse-policy.md);
- `/.well-known/security.txt`:

  ```text
  Contact: mailto:security@sheprd-relay.dev
  Contact: mailto:abuse@sheprd-relay.dev
  Expires: <A DATE LESS THAN A YEAR AHEAD, AS 2027-12-01T00:00:00Z>
  Preferred-Languages: en
  Canonical: https://sheprd-relay.dev/.well-known/security.txt
  ```

Remove Namecheap's URL redirect record and add the record the host asks for.
Leave the MX and SPF records. Set no cookies there.

```sh
curl -fsSI https://sheprd-relay.dev/abuse | head -1
curl -fsS https://sheprd-relay.dev/.well-known/security.txt
```

Rollback: put the old redirect record back.

**A4. Approve the abuse policy.** Fill in its placeholders and decide who
reads the mailbox.

**A5. File the PSL request.** The diff and text are drafted in
`~/.cache/sheprd-webhooks-briefs/psl-pull-request.md`. The rule is
`*.sheprd-relay.dev`. You submit it, as the domain's owner.

**A6. Prove ownership.** Once the pull request has a number, add at
Namecheap > Advanced DNS:

| Type | Host | Value | TTL |
| --- | --- | --- | --- |
| TXT | `_psl` | `https://github.com/publicsuffix/list/pull/<NUMBER>` | Automatic |

```sh
dig +short TXT _psl.sheprd-relay.dev
```

Keep this record for good: removing it can remove the entry. Answer the
reviewers from the address in the request.

## Part B: the relay with the kill switch, web shares still off

**B1. Deploy the image.** It can go out as soon as this branch is merged and
`relay-image.yml` has published it. It changes nothing for users: with no
web zone, the new option does nothing. Each restart drops open sessions,
which reconnect. Do one relay, check it, then the other: **`sfo3` first, then
`ams3`**. On each droplet, as root:

```sh
cd /opt/sheprd-relay
cp compose.env compose.env.before      # the digest to go back to
curl -fsS https://<REGION>.relay.sheprd.org/v1/info | jq -r .quic.pin
./start.sh
```

Define this in each shell on a droplet that runs a `metrics` command below; it
sends the relay's metrics token without putting it on a command line:

```sh
metrics() {
  printf 'header = "Authorization: Bearer %s"\n' "$(cat /opt/sheprd-relay/metrics/token)" |
    curl -sS -K - http://127.0.0.1:9090/metrics
}
```

Check, waiting about a minute for computers to come back:

```sh
curl -fsS https://<REGION>.relay.sheprd.org/v1/info | jq '{pin: .quic.pin, web}'
metrics | grep -E '^relay_(build_info|listeners|web_blocked_hosts)'
```

A 401 means the droplet has no metrics token yet
([Existing droplets](../deploy/relay/README.md#existing-droplets)).

The pin must be the one from before, `web` must be `null`, `build_info` must
name the merged commit, and `relay_web_blocked_hosts` must be `0`.

Rollback: `RELAY_IMAGE=$(sed -n 's/^RELAY_IMAGE=//p' compose.env.before) ./start.sh`

## Part C: web shares (only after the PSL entry)

**C1. Confirm the entry.** Both must hold:

```sh
curl -fsS https://publicsuffix.org/list/public_suffix_list.dat |
  grep -Fx '*.sheprd-relay.dev'
```

and the current stable Chrome, Firefox, and Safari (macOS and iOS) must have
shipped a list with it. The list is built into browsers, and Safari's comes
with the operating system, so allow weeks to months. In Firefox's Browser
Console:

```js
Services.eTLD.getBaseDomainFromHost("a.hhhhhhhhhhhhhhhh.sfo3.sheprd-relay.dev")
// "hhhhhhhhhhhhhhhh.sfo3.sheprd-relay.dev" when it has the entry
```

C3 tests the others for real. People on old browsers stay exposed to cookie
tossing between shares. Sheprd's own web app signs in with bearer tokens, not
cookies, so tossing does not reach it. The cookie planned for shared ports
(web-share-plan.md, Access) does need care: name it with the `__Host-` prefix,
which stops another host from setting it.

**C2. Make a private canary.** Create a droplet that only you can listen on,
so no stranger's page is served while you test:

```sh
RELAY_NAME_PREFIX=sheprd-web-canary RELAY_DOMAIN_SUFFIX=canary.relay.sheprd.org \
  RELAY_SSH_KEYS=<KEY IDS> deploy/relay/create-droplet.sh sfo3
```

Add `sfo3.canary.relay.sheprd.org A <CANARY IP>` at sheprd.org's DNS, then do
C4 and C5 on it with the zone `canary1.sheprd-relay.dev`.

**C3. Test on the canary.** Add it to your own computer as the first relay
with its listen token, turn on `[remote] web_share` and `webhooks`, and wait
for `sheprd remote status` to print both addresses. Then:

- open the share in Chrome, Firefox, Safari, and on an iPhone over cellular;
- in each browser's console on that page, run
  `document.cookie = "toss=1; Domain=canary1.sheprd-relay.dev"; document.cookie`.
  **`toss=1` must not appear.** If it does in any current browser, stop here;
- send a test webhook from GitHub and see it accepted;
- take the host down and bring it back ([below](#taking-a-host-down)).

Do not go on to a public relay until all of these pass.

**C4. Turn the zone on, relay first.** From a checkout of the merged commit,
make the relay's `start.sh`, then copy the files over:

```sh
region=sfo3; host=$region.relay.sheprd.org     # the canary: its own name
sed -n '/path: \/opt\/sheprd-relay\/start.sh/,/^runcmd:/p' deploy/relay/cloud-init.yml |
  sed -n '/content: |/,$p' | sed '1d;$d;s/^      //' |
  sed "s|__RELAY_DOMAIN__|$host|;s|__RELAY_LISTEN_TOKEN__|open|" > /tmp/start.sh
sh -n /tmp/start.sh
scp /tmp/start.sh root@$host:/opt/sheprd-relay/start.sh.new
scp deploy/relay/compose.yml root@$host:/opt/sheprd-relay/compose.yml.new
scp deploy/relay/compose.web.yml deploy/relay/Caddyfile.web root@$host:/opt/sheprd-relay/
```

`open` only matters on a droplet with no `.env`; an existing `.env`, and so
the canary's token, is kept. A canary created from this commit already has
this `start.sh`. On the droplet, read both differences before replacing
anything:

```sh
cd /opt/sheprd-relay
diff start.sh start.sh.new; diff compose.yml compose.yml.new
mkdir -p before && cp -p start.sh compose.yml compose.env .env before/
install -m 700 start.sh.new start.sh && install -m 644 compose.yml.new compose.yml
cat > web.env <<'END'
RELAY_WEB_ZONE=<ZONE, AS sfo3.sheprd-relay.dev>
RELAY_WEB_ZONE_ISOLATED=1
RELAY_WEB_ADDRESS=<PUBLIC IPV4>
RELAY_WEB_BIND=<PUBLIC IPV4>
END
ufw allow 53/udp && ufw allow 53/tcp    # and in any DigitalOcean cloud firewall
./start.sh
```

- `RELAY_WEB_BIND` is needed because Ubuntu's resolver holds
  `127.0.0.53:53`.
- Give IPv4 only. Docker can hide IPv6 callers behind one bridge address,
  which would put every IPv6 visitor under one limit.
- `start.sh` stops Caddy for a moment so the relay can take TCP 443. The
  dashboard, `/v1/info`, and the WebSocket fallback are down for those
  seconds.

Limits, in `.env`, all optional. The defaults (32 hosts, 25 new certificates
a week) are right for the first week. Afterwards raise both together, for
example `RELAY_MAX_WEB_HOSTS=128` and `RELAY_MAX_ACME_HOSTS_PER_WEEK=64`.
Renewals count toward the second, about every 60 days for each host, so keep
it above a seventh of the hosts you expect. One address may take a quarter
of either.

Check from your own computer, before any delegation:

```sh
ip=<PUBLIC IPV4>; zone=<ZONE>
dig +short @$ip a.aaaaaaaaaaaaaaaa.$zone          # the relay's address
dig +short @$ip CAA $zone                         # 0 issue "letsencrypt.org; validationmethods=dns-01"
dig +short +tcp @$ip NS $zone                     # ns.ZONE.
dig +short @$ip example.org                       # nothing: it answers for its zone only
curl -fsS https://<RELAY HOST>/v1/info | jq '{pin: .quic.pin, web}'   # same pin, the zone
```

Then check that a phone still connects through this relay.

**C5. Delegate the zone.** The zone's parent is `sheprd-relay.dev` itself, so
these are ordinary records in its DNS (Namecheap > Advanced DNS), not
nameserver objects at the registry. Add the address first:

| Type | Host | Value | TTL |
| --- | --- | --- | --- |
| A (glue) | `ns.sfo3` | `<sfo3 PUBLIC IPV4>` | 5 min |
| NS | `sfo3` | `ns.sfo3.sheprd-relay.dev.` | 5 min |
| A (glue) | `ns.ams3` | `<ams3 PUBLIC IPV4>` | 5 min |
| NS | `ams3` | `ns.ams3.sheprd-relay.dev.` | 5 min |

Add each relay's pair only when that relay has passed C4. For the canary, use
`canary1` and `ns.canary1`.

```sh
dig +norec @dns1.registrar-servers.com NS $zone   # the NS, and the address under ADDITIONAL
dig +short @1.1.1.1 a.aaaaaaaaaaaaaaaa.$zone
dig +short @8.8.8.8 a.aaaaaaaaaaaaaaaa.$zone
dig +short @1.1.1.1 CAA $zone
```

If the first shows no address under ADDITIONAL, resolvers cannot find the
relay: this DNS host does not send glue, and the domain's DNS must move to
one that does. Not yet tried at Namecheap. Raise the TTLs to an hour after a
quiet week.

**C6. Open the public relays, one at a time.** Turning the zone on also
starts the web app's share for everyone who set `web_share` and lists this
relay first, not only webhooks. Do C4 and C5 on `sfo3`, watch it for a
week, then do `ams3`.

Watch, on each droplet:

```sh
metrics |
  grep -E '^relay_(web_|refused_connections|bans_total|bytes_total)'
```

- `relay_web_hosts` near `RELAY_MAX_WEB_HOSTS`, or
  `relay_web_certificate_hosts` near its weekly limit: raise them.
- `relay_refused_connections_total{limit="per_address"}` rising: with web
  shares on, all TCP 443 connections count per address, including those for
  the relay's own name.
- `relay_web_visits_total{outcome="offline"}` high: names of hosts that left,
  or scanning.

## Taking a host down

On the relay the name gives, with a label, a name, or a pasted URL:

```sh
echo '<URL OR HOST LABEL>  # <REPORT NUMBER>' >> /opt/sheprd-relay/bans/web-hosts
sleep 35
cd /opt/sheprd-relay && docker compose --env-file compose.env logs --since 2m relay | grep 'web block file'
metrics | grep '^relay_web_blocked_hosts'
```

A `lines=[N]` warning means that line named no host in this relay's zone.
From elsewhere, `openssl s_client -connect NAME:443 -servername NAME` must
fail with `unrecognized name`. To lift it, delete the line.

## Turning web shares off

Reverse of C4 and C5. Paired devices reconnect after the restart.

```sh
cd /opt/sheprd-relay && mv web.env web.env.off && ./start.sh
curl -fsS https://<RELAY HOST>/v1/info | jq .web      # null
```

Then remove the zone's NS and `ns` records. Do that before giving up a
droplet's address: whoever gets the address next would answer for the zone
and could get certificates under it. Leave the PSL entry and `_psl` record
if web shares will return.

To undo the files too: `cp -p before/* before/.env . && ./start.sh`.

## Could webhooks go live before the PSL entry?

**Yes, without a zone**: `RELAY_WEBHOOKS=on` takes them at the relay's own
name, with no page, cookie, or certificate per computer, so nothing below
applies to it. The relay can then read them
([plan](webhooks-plan.md#decisions)). The rest of this section is about
opening the web zone early for webhooks the relay cannot read.

**Recommendation: no, not by opening the zone early.**

- **What is true of a hooks origin.** It serves no page and no cookie, and
  GitHub's sender keeps no cookies. A delivery is judged by its token and
  signature alone. A cookie tossed from another host cannot affect it.
- **Why that is not enough.** The zone is not limited to hooks. The relay
  sees a host label, not what a share serves, and any program that proves a
  key can turn web shares on. Opening it for hooks opens it for pages: a
  stranger could set cookies for every host's web app, and one phishing page
  could get all of `sheprd-relay.dev` blocklisted as a single site. It would
  also turn on the web app for existing users who set `web_share`.
- **The flag would be false.** `--web-zone-isolated` says the entry exists.
- **Certificates.** Until the entry lands, the whole domain is one
  registered domain to Let's Encrypt: 50 new certificates in 7 days (one
  more every 202 minutes), across every relay, computer, and the apex site.
  Two relays at the default 25 a week reach exactly 50, and each relay's
  count starts again when it restarts. Renewals do not count. That would
  suit a test, not a launch. The entry gives each computer its own limit,
  but it is a side effect: the PSL refuses requests made to get around
  limits, and Let's Encrypt has its own form for more, which takes weeks.

**If unread webhooks cannot wait**, there is one sound way, which needs a
decision and is not built: a zone mode in which the relay accepts browsers only from
GitHub's published webhook ranges (`hooks` in `GET /meta`) and refuses every
other address. No browser could then reach a page, so cookies and phishing
do not arise, and the relay enforces it without reading anything. It would
serve GitHub only, need the ranges kept fresh and failing closed, stay under
the 50 a week, and need its own flag, never the isolated one. It would also
give the PSL request real users to point to.
