# Direct connections between computers on different networks

Status: stage 0, measuring. No product code yet. Off by default when it
ships.

Two fleet computers on one local network connect directly
(`desktop/direct.rs`). On different networks, without Tailscale, every byte
crosses a [relay](relay-plan.md). This plan lets them try a direct UDP path
first, by hole punching, and keeps the relay for when that fails.

## What we know

A spike on 2026-12-20 compared iroh 1.7 with our relay:

| Path | Round trip |
| --- | --- |
| Our relay, San Francisco | 19–23 ms, about 5 MB/s at most |
| Our tunnel over direct TCP, same network | 0.8 ms |
| iroh direct, same network | about 1 ms |

With **simulated** NATs, iroh went direct between two home networks and
whenever one side was open. It stayed on its relay with a strict NAT or
blocked UDP. Stage 0 replaces these with numbers from real networks.

## Stage 0 results

`crates/sheprd-relay/examples/punch.rs` measures one pair. It needs only a
way to run a command on the other computer:

```sh
cargo build --release -p sheprd-relay --example punch --no-default-features --features client
target/release/examples/punch -- ssh HOST /path/to/punch answer
```

It asks public STUN servers for each side's address, and prints whether the
two met, how long it took, the round trip, and the throughput, but no
addresses.

| Date | Pair | Direct | Notes |
| --- | --- | --- | --- |
| 2026-12-26 | Home router alone | – | Keeps one public port for every destination, and for at least 25 s idle, on 3 computers with 3 STUN operators: the kind that can be punched |
| 2026-12-26 | Two Linux computers, same home, local addresses | Yes | Checks the program, not a NAT: 194 ms to open, 1.7 ms round trip, one of them on Wi-Fi with the other's firewall on |
| 2026-12-26 | The same two, through their shared public address | No | The router does not loop traffic back; such pairs use the local route |
| | Home and a phone hotspot | to do | |
| | Home and an office | to do | |

### Home (San Francisco area) to New York, 2026-12-26

A real path and a real home router. The far side was a temporary cloud
server, with each kind of network set up in front of it. Ours ran 5 times
per kind, iroh 1.7 with its public relays 3 times.

| Far side | Ours | iroh | Our time to open |
| --- | --- | --- | --- |
| Open to the internet | 5 of 5 direct | 3 of 3 | 78–88 ms |
| Firewall dropping unasked UDP | 5 of 5 | 3 of 3 | 81–188 ms |
| Home-style NAT | 5 of 5 | 3 of 3 | 80–170 ms |
| Strict NAT, another port per destination | **0 of 5** | **0 of 3**, stayed on its relay | – |

Our time starts once addresses are swapped, which adds about a round trip
through the relay. iroh took 170–180 ms to go direct to the open server and
about 610 ms otherwise, with its own signalling included, so the two are not
directly comparable.

What direct is worth on this pair:

- **Round trip: nothing.** Direct is 74–80 ms. Our San Francisco relay is
  almost on the way: 13 ms from home plus 61 ms from New York, 74 ms by
  ping. Through Amsterdam it would be about 253 ms.
- **Throughput: a lot, one way.** 29–43 MB/s down and 10–13 MB/s up over 150
  MB, against about 5 MB/s through our relay in the earlier spike. The relay
  limits a session to 4 MiB/s by default, so raising that limit is the
  cheaper way to get part of this.

So punching helps latency only where no relay lies near the path, such as two
computers close to each other and far from San Francisco and Amsterdam. The
relay figures are sums of pings, not a session through it.

### Raising the relay's session limit instead, 2026-12-27

The private San Francisco relay went from 4 to 32 MiB/s per session
(`RELAY_SESSION_BANDWIDTH`). SSH from one home computer to two others through
it, 40 MB each way, 3 times each; every byte crossed the home connection
twice, up and down:

| | 4 MiB/s | 32 MiB/s |
| --- | --- | --- |
| Up, average (best) | 4.5 (4.6) MB/s | 7.7 (10.5) MB/s |
| Down, average (best) | 2.7 (4.6) MB/s | 3.6 (6.9) MB/s |

Runs vary widely, down most of all, for reasons not found. The best upload is
about what this home connection sends. The relay stayed idle (load 0.16).

The limit is not the only one. The relay lets a QUIC stream have 256 KiB in
flight (`quic::window::SESSION`), about 4 MB/s over a 61 ms leg such as New
York to San Francisco, by calculation. Since then a session that fills its
window grows to 1 MiB in flight while the relay has memory to spare, about
17 MB/s over that leg by calculation. In a test with a 60 ms round trip added
on one machine it moved about 2.5 times what the small window could. It has not
been measured between real computers, and running relays need the new build.

### Notes

macOS can refuse local addresses to a program without the Local Network
permission, which looks like a failed punch. The program reports it as
`send_refused`. Public addresses are not affected.

## Decisions proposed

| Question | Proposal |
| --- | --- |
| Who | Computers of one fleet, both ways. Not phones, shared sessions, web shares, or plain hosts running `sheprd-relay-agent`. |
| Turning it on | `[remote] hole_punching = true` on both computers; `false` by default. |
| Transport | `quinn`, which the relay client already uses. The tunnel, fleet proof, and SSH inside it do not change. |
| Why not iroh | It brings its own identities, discovery, and relays beside ours. It stays the yardstick: if our punching does clearly worse in the same tests, embed iroh with our signalling instead. |
| Where it appears | Inside the relay route (`relay-connect`, `r-ID`), not as a new route. The fixed route order (local, SSH, relay, Tailscale), the host key alias, and open chats stay as they are. |
| Moving a running session | Never. An SSH login keeps the path it started on; the next login may use another. |

## How a connection opens

1. The connecting computer dials the relay as today, and proves its fleet
   key inside the tunnel, with a new purpose byte for punching.
2. Over that tunnel, both sides swap candidates: their public address as the
   relay sees it, their global IPv6 addresses, a one-use QUIC certificate
   hash, and a nonce. At most 8 addresses each.
3. Both start QUIC to the other's candidates at once. Each side's first
   packet opens its own NAT. The first handshake with the agreed certificate
   wins, and the rest are dropped.
4. The same `sheprd-tunnel` session runs over it, against the identity
   pinned at pairing. A path to the wrong machine fails there.
5. The SSH login takes the direct path if it is ready within a short head
   start (750 ms to begin with), else the relay. A path that opens later is
   kept for the next login.

The app shares one SSH login per host, so without the head start a host
would usually stay on the relay until it reconnects.

## What has to change

- **One UDP socket.** `client::connect` opens a socket per connection, so the
  address the relay sees is not the one punched from. The daemon and the
  connection broker each need one endpoint that talks to relays, dials
  peers, and accepts them.
- **The relay says what address it sees.** A new message, announced in
  `/v1/info`. An older relay drops a listener that sends it something
  unknown, so clients must check first.
- **Capability in the signed fleet record.** An older daemon takes an
  unknown purpose byte for the start of SSH, so a computer must never send
  the new one to a member that did not announce it.
- **The broker is Unix only.** On Windows each login opens its own
  connection, so it would punch every time. Start with macOS and Linux.
- **Status.** `sheprd remote status` and the host's menu say whether a host
  is reached directly or through a relay, and why punching last failed.

## Safety

- Candidates are read only after the fleet proof, so a stranger cannot make a
  computer send packets anywhere.
- Refuse loopback, multicast, link-local, and private addresses. Send a few
  packets per address, with one attempt per member at a time and a growing
  wait after failures.
- The relay learns nothing new. Fleet computers learn each other's public
  addresses, which is one reason this is limited to one fleet.
- The accepting endpoint answers only while an attempt is open, and only the
  certificate agreed for it.
- Removing a member closes its direct connections at once, as it does its
  relay sessions.

## Stages

| Stage | Work | Go on when |
| --- | --- | --- |
| 0. Measure | A test program run between real networks: two homes, an office, a phone hotspot, and a cloud host (done). Record direct or not, time to open, round trip, and throughput. | At least half the pairs that need a relay today go direct, and it is clearly faster. |
| 1. Relay | Report the address it sees; one shared endpoint in the client. | Deployed on our relays; older clients unaffected. |
| 2. Punch | Signalling, candidates, and the direct tunnel, behind the setting. | The tests below pass, and a failed punch adds no more than the head start to a login. |
| 3. Use it | Status, docs, and daily use on our own fleet. | No lost sessions traced to it in two weeks. |
| 4. Default | Decide on turning it on for everyone. | Your decision, with stage 3's numbers. |

Stage 0 can end this plan: if few real pairs go direct, faster relays or more
regions help more people.

## Tests

- Linux network namespaces with each NAT kind: open, home, strict, and
  blocked UDP. The simulated routers must drop unsolicited packets on their
  WAN side, or conntrack remaps ports and punching fails falsely.
- Loss of the direct path mid-session, a laptop changing networks, sleep and
  wake, and both computers dialing each other at once.
- Old and new daemons and relays in every combination.
- A removed member, a wrong certificate, a wrong identity, and hostile
  candidates.

## Decided

- A new login may wait up to 750 ms for a direct path (2026-12-26).

## To decide

- Should a computer with a direct path stop preferring Tailscale last? This
  plan leaves the order alone.
