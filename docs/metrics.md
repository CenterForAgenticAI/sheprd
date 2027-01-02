# Metrics

Sheprd's app, its relay and its push relay each serve numbers for Prometheus
at `/metrics`, in text format 0.0.4. Grafana reads them from Prometheus. None
of them sends anything anywhere: Prometheus asks.

| Service | Address | Who may read |
| --- | --- | --- |
| [App](#app) | `http://127.0.0.1:9464/metrics` | Anything on this computer. Off until turned on |
| [Relay](#relay) | `127.0.0.1:9090/metrics`, and `https://DOMAIN/metrics` once it has a token | Its metrics token, which `deploy/relay` makes for a new relay. Without one, anyone on the host |
| [Push relay](#push-relay) | `https://DOMAIN/metrics` | Its metrics token |

**What no metric carries:** an address, a user, device or session ID, a push
or access token, a customer's host name, a URL or path, a repository name, a
command, a payload, or an error message. Every label has a fixed set of values.
Labels such as `service`, `region` and `environment` are added by Prometheus,
below.

Counts start at zero when a service starts; use `rate()` or `increase()`,
which expect that. A scrape reads counters in memory and asks no database,
host or provider, so every 15 to 30 seconds is fine.

## Agent history without Prometheus

The app's **Usage > Machines** page charts agents working and waiting for you,
CPU and memory on every connected computer, over 1 hour to 90 days, with
nothing to set up. `sheprd metrics` prints the same.

The Sheprd remote control service on each computer takes a reading every five
seconds, also while the app is closed. It keeps each minute for a day in
`metrics-minutes.jsonl` and each half hour for about 90 days in
`metrics-history.json`, in its state directory. A service started with another
`--state-dir` is found too. They hold counts and a random
ID for the computer, no name, path or command. The app reads them over the
connection it already has, once a minute while the page shows. A computer whose
Sheprd is older, or whose remote control service never ran, says so in its row.
A cloud machine is asked through its provider's command, every five
minutes while it is connected and the page shows. From 24 hours up, CPU and
memory are each half hour's busy peak, without its briefest 5%.
A Windows computer leaves out agents in its WSL distributions: each one is a
device of its own, whose service records them.
A device reached by a socket path (`--socket`) has no history: the socket may
lead to any computer.

## Turning it on

### App

Turn on Settings > Labs > **Prometheus metrics**, or:

```sh
sheprd config set features.prometheus true
sheprd config set prometheus.port 9464      # the default
curl -s http://127.0.0.1:9464/metrics
```

An agent in Sheprd can run these commands for you: ask it to turn on Sheprd's
metrics. They apply at once, without a restart.

It listens on 127.0.0.1 only and has no password, so the address cannot be
changed, only the port. Requests whose `Host` is not `127.0.0.1`, `localhost`
or `[::1]` get 403. To collect from another machine, run a collector here, or
use `ssh -L 9464:127.0.0.1:9464 THIS_COMPUTER`. When the port is taken, the app
logs it and tries again every two seconds. Only the first Sheprd app running
serves metrics, and the demo never does. Builds without the `prometheus`
Cargo feature have no such setting.

### Relays

Give every relay a token of its own, used for nothing else.

- Relay: `RELAY_METRICS_TOKEN_FILE` (or `RELAY_METRICS_TOKEN`), 16 or more
  characters. A new relay set up from `deploy/relay` has one, in
  `metrics/token` beside its `compose.yml`; for an older one, steps are in
  [deploy/relay/README.md](../deploy/relay/README.md#prometheus-over-https).
- Push relay: `metrics-token` in its secrets directory, 24 or more characters.
  Steps in [deploy/push-relay/README.md](../deploy/push-relay/README.md#monitoring).

Token files, Docker secrets included, are read again every 30 seconds, so a
token can be changed without a restart. A token in the environment cannot.

A missing or wrong token gets 401; past ten at once or ten a minute from one
address, 429. The right token is always let in, even from an address that has
sent wrong ones. A token in the query string is never read.

To scrape without a token, stay on the machine:

- Relay: `--metrics 127.0.0.1:9090`, the default. On any other address with no
  token it refuses every scrape, unless `RELAY_METRICS_UNAUTHENTICATED=1` says
  only a collector reaches that port.
- Push relay: `--metrics 127.0.0.1:PORT`, off by default, loopback only.

## Prometheus

```yaml
scrape_configs:
  - job_name: sheprd-relay
    scheme: https
    scrape_interval: 30s
    authorization:
      credentials_file: /etc/prometheus/secrets/relay-fra1
    static_configs:
      - targets: [fra1.relay.example.org]
        labels: { service: relay, region: fra1, environment: production }

  - job_name: sheprd-push-relay
    scheme: https
    scrape_interval: 30s
    authorization:
      credentials_file: /etc/prometheus/secrets/push-relay
    static_configs:
      - targets: [push.example.org]
        labels: { service: push-relay, environment: production }

  # The app, by a Prometheus on the same computer.
  - job_name: sheprd-app
    scrape_interval: 15s
    static_configs:
      - targets: ["127.0.0.1:9464"]
```

`credentials_file` holds the token alone. Use one job per relay, as each has
its own token.

### Checking by hand

```sh
curl -s -o /dev/null -w '%{http_code}\n' https://DOMAIN/metrics          # 401
curl -s -o /dev/null -w '%{http_code}\n' -H 'Authorization: Bearer wrong' \
  https://DOMAIN/metrics                                                 # 401
# The token goes through standard input, so it shows in no process list.
printf 'header = "Authorization: Bearer %s"\n' "$(cat TOKEN_FILE)" |
  curl -sS -K - https://DOMAIN/metrics | promtool check metrics          # no output
```

### Useful queries

```promql
# Bandwidth, in Mbps
sum by (region) (rate(relay_bytes_total[5m])) * 8 / 1e6
# Data carried in a day, in GB (30d for a month)
sum by (region) (increase(relay_bytes_total[1d])) / 1e9
# Average bytes a session carries
sum(rate(relay_session_bytes_sum[1h])) / sum(rate(relay_sessions_started_total[1h]))
# Average bandwidth of an open session, in bits a second
sum(rate(relay_bytes_total[5m])) * 8 / sum(avg_over_time(relay_sessions[5m]))
# Session length, 95th percentile
histogram_quantile(0.95, sum by (le) (rate(relay_session_duration_seconds_bucket[1h])))
# Most connections in a day
max_over_time(sum(relay_connections)[1d:1m])
# Alert: over 80% of a limit
relay_sessions / ignoring(resource) relay_capacity{resource="sessions"} > 0.8
sum without (kind) (relay_connections)
  / ignoring(resource) relay_capacity{resource="connections"} > 0.8
max without (direction) (rate(relay_bytes_total[5m]))
  / ignoring(resource) relay_capacity{resource="bandwidth_bytes_per_second"} > 0.8
# Pushes Apple and Google did not take
sum by (provider, reason) (rate(sheprd_push_relay_provider_errors_total[5m]))
# Agents waiting for you
sum(sheprd_agents{state="blocked"})
# Agent-hours of work in a day
increase(sheprd_agent_seconds_total{state="working"}[1d]) / 3600
```

`relay_bytes_total` counts what sessions carry. A provider bills the whole of
its network traffic, TLS, QUIC and retransmissions included, so its number is
somewhat higher.

## Every metric

A counter ends in `_total` and only grows. A histogram `NAME` is served as
`NAME_bucket{le}`, `NAME_sum` and `NAME_count`. A label's possible values are
all listed. Latency buckets run from 1 ms to 60 s; session lengths from 1 s to
7 days; session bytes from 1 KiB up.

### Every service

| Metric | Type | Labels | Unit | What |
| --- | --- | --- | --- | --- |
| `process_cpu_seconds_total` | counter | | seconds | CPU time used, user and system |
| `process_resident_memory_bytes` | gauge | | bytes | Memory it holds in RAM |
| `process_open_fds`, `process_max_fds` | gauge | | | File descriptors open, and the most it may open. The relays on Linux |
| `process_threads` | gauge | | | Threads running. The relays on Linux |
| `process_start_time_seconds` | gauge | | seconds | When it started, in Unix seconds. The app; the relays have a `start_time_seconds` of their own |

The relays read the first two on Linux only, which their images are.

### App metrics

Counted about once a second, over every device any window shows; a device two
windows show counts once. Devices that cannot be reached add no workspaces,
tabs or agents. `herdr1` workspaces are the Herdr 1 daemon's; `app` ones are
those Sheprd keeps for Herdr 2 and tmux.

| Metric | Type | Labels | Unit | What |
| --- | --- | --- | --- | --- |
| `sheprd_build_info` | gauge | `version` |  | The app's version. |
| `sheprd_windows` | gauge |  |  | Windows open. |
| `sheprd_devices` | gauge | `location`: `local`, `remote`; `state`: `connecting`, `disabled`, `offline`, `online` |  | Devices this app lists, by whether they can be reached. |
| `sheprd_workspaces` | gauge | `location`: `local`, `remote`; `backend`: `app`, `herdr1` |  | Workspaces open on reachable devices, by who keeps them. |
| `sheprd_worktrees` | gauge | `location`: `local`, `remote`; `backend`: `app`, `herdr1` |  | Workspaces that are linked Git worktrees, by who keeps them. |
| `sheprd_tabs` | gauge | `location`: `local`, `remote`; `backend`: `app`, `herdr1` |  | Tabs of those workspaces. |
| `sheprd_agents` | gauge | `location`: `local`, `remote`; `backend`: `app`, `herdr1`; `state`: `blocked`, `done`, `idle`, `unknown`, `working` |  | Agents on reachable devices, by state. |
| `sheprd_agents_by_kind` | gauge | `agent`: one Sheprd has an icon for, such as `claude`, or `generic`; `state`: `blocked`, `done`, `idle`, `unknown`, `working` |  | The same agents by program, for each seen since the exporter started; generic is any other. |
| `sheprd_agent_seconds_total` | counter | `state`: `blocked`, `done`, `idle`, `unknown`, `working` | seconds | Time agents spent in each state while this app watched, in seconds. |
| `sheprd_agent_state_changes_total` | counter | `state`: `blocked`, `done`, `idle`, `unknown`, `working` |  | Times an agent was seen to enter a state from another. |
| `sheprd_app_tabs` | gauge | `kind`: `app`, `blank`, `file`, `machine`, `review`, `terminal`, `web` |  | Tabs the app itself keeps, by what they show. |
| `sheprd_remote_control_running` | gauge |  |  | Whether this computer's remote control service answers. |
| `sheprd_phones_connected` | gauge |  |  | Paired devices with a stream open to this computer now. |
| `sheprd_phones_paired` | gauge |  |  | Devices paired with this computer, once Settings or the status bar read them. |
| `sheprd_keep_awake` | gauge |  |  | Whether the app is keeping this computer awake. |
| `sheprd_network_latency_seconds` | gauge |  | seconds | Median time to open a connection to the internet, while the status bar shows network quality. |
| `sheprd_network_loss_ratio` | gauge |  | ratio, 0 to 1 | Share of those connections that failed over five minutes. |
| `sheprd_plan_usage_ratio` | gauge | `provider`: the plan's service, such as `claude`; `window`: `daily`, `monthly`, `session`, `weekly` | ratio, 0 to 1 | Share of an AI plan's window used on this computer's sign-in, as last read. |
| `sheprd_plan_reset_timestamp_seconds` | gauge | `provider`: the plan's service, such as `claude`; `window`: `daily`, `monthly`, `session`, `weekly` | seconds | When that window starts again, in Unix seconds. |
| `sheprd_plan_updated_timestamp_seconds` | gauge |  | seconds | When the plans were last read, in Unix seconds. |
| `sheprd_host_cpu_usage_ratio` | gauge |  | ratio, 0 to 1 | Share of this computer's cores busy. |
| `sheprd_host_cpu_cores` | gauge |  |  | This computer's cores. |
| `sheprd_host_load1` | gauge |  |  | This computer's one minute load average. |
| `sheprd_host_memory_used_bytes` | gauge |  | bytes | This computer's memory in use. |
| `sheprd_host_memory_total_bytes` | gauge |  | bytes | This computer's memory. |
| `sheprd_host_disk_available_bytes` | gauge |  | bytes | Free space on the disk holding the home folder. |
| `sheprd_host_disk_total_bytes` | gauge |  | bytes | Size of the disk holding the home folder. |
| `sheprd_host_gpu_usage_ratio` | gauge |  | ratio, 0 to 1 | Share of the time this computer's GPUs were busy. |
| `sheprd_host_gpu_memory_used_bytes` | gauge |  | bytes | Video memory in use. |
| `sheprd_host_gpu_memory_total_bytes` | gauge |  | bytes | This computer's video memory. |
| `sheprd_scrapes_total` | counter |  |  | Scrapes answered since the exporter started. |

- Agent time and changes come from looking once a second: a state that came
  and went in between is missed, and so is everything while the app was closed,
  its computer asleep, or the device out of reach. Several Sheprds watching the
  same device each count it.
- Plan usage is read only for the device on screen, so this computer's can be
  old: compare `sheprd_plan_updated_timestamp_seconds` with `time()`. Limits a
  service names itself, such as one model's, are left out, as their names can
  be anything.
- Host numbers need the status bar's system load, or its history, turned on;
  GPU ones need the GPU shown.

### Relay metrics

Every one is also served as `sheprd_relay_*`, a deprecated name kept for
existing dashboards. To store each once, drop those:

```yaml
    metric_relabel_configs:
      - source_labels: [__name__]
        regex: sheprd_relay_.*
        action: drop
```

A *dialer* is a phone or browser reaching a computer; a *listener* is that
computer. `from_dialer` bytes go towards the computer. The two directions of
`relay_bytes_total` add up to what was carried, once.

| Metric | Type | Labels | Unit | What |
| --- | --- | --- | --- | --- |
| `relay_build_info` | gauge | `version`; `commit` |  | The relay's version, and the commit it was built from. |
| `relay_start_time_seconds` | gauge |  | seconds | When the relay started, in Unix seconds. |
| `relay_connections` | gauge | `kind`: `accept`, `dial`, `listen`, `quic`, `web` |  | Open sockets by kind. |
| `relay_listeners` | gauge |  |  | Routes with a listener. |
| `relay_pending_dials` | gauge |  |  | Dials waiting for their listener. |
| `relay_sessions` | gauge |  |  | Spliced sessions open now. |
| `relay_bytes_total` | counter | `direction`: `from_dialer`, `from_listener` | bytes | Bytes carried, by direction. |
| `relay_frames_total` | counter | `direction`: `from_dialer`, `from_listener` |  | Frames carried, by direction. |
| `relay_dials_total` | counter | `outcome`: `bad_route`, `busy`, `limited`, `offline`, `spliced`, `timeout`, `unauthorized` |  | Dials by outcome. |
| `relay_web_visits_total` | counter | `outcome`: `blocked`, `busy`, `fallback`, `limited`, `not_tls`, `offline`, `spliced`, `timeout` |  | Connections to the web share port, by outcome. |
| `relay_listens_total` | counter | `outcome`: `bad_proof`, `forbidden`, `full`, `limited`, `ready`, `replaced`, `timeout` |  | Listen attempts by outcome. |
| `relay_refused_connections_total` | counter | `limit`: `banned`, `per_address`, `total` |  | Sockets refused by a connection limit. |
| `relay_sessions_ended_total` | counter | `reason`: `banned`, `closed`, `expired`, `idle`, `protocol`, `revoked` |  | Sessions ended, by reason. |
| `relay_throttled_seconds_total` | counter | `limit`: `budget`, `session`, `total` | seconds | Time frames waited on a bandwidth limit. |
| `relay_strikes_total` | counter | `offense`: `bad_proof`, `bandwidth`, `connection_cap`, `limited`, `malformed`, `probe` |  | Offenses counted against addresses, by kind. |
| `relay_bans_total` | counter | `offense`: `bad_proof`, `bandwidth`, `connection_cap`, `limited`, `malformed`, `probe` |  | Addresses banned automatically, by the offense that did it. |
| `relay_dashboard_logins_total` | counter | `outcome`: `blocked`, `failed`, `limited`, `succeeded` |  | Dashboard logins by outcome. |
| `relay_session_duration_seconds` | histogram |  | seconds | How long sessions lasted. |
| `relay_connections_total` | counter | `kind`: `accept`, `dial`, `listen`, `quic`, `web`; `outcome`: `accepted`, `banned`, `per_address`, `rate_limited`, `total` |  | Sockets that reached the relay, by what they are for and whether a limit or ban refused them. |
| `relay_sessions_started_total` | counter |  |  | Sessions spliced. |
| `relay_session_setup_duration_seconds` | histogram |  | seconds | From a dial or a browser's visit arriving to its session starting, the listener's accept included. |
| `relay_handshake_duration_seconds` | histogram | `outcome`: `completed`, `failed` | seconds | How long QUIC handshakes and WebSocket challenges took. |
| `relay_session_bytes` | histogram | `direction`: `from_dialer`, `from_listener` | bytes | Bytes each ended session carried, by direction. |
| `relay_handshake_failures_total` | counter | `reason`: `closed`, `malformed`, `timeout`, `transport` |  | QUIC handshakes and WebSocket challenges that failed, by reason. |
| `relay_backpressure_events_total` | counter | `direction`: `from_dialer`, `from_listener` |  | Frames whose write waited for the receiving peer to read. |
| `relay_dropped_frames_total` | counter | `reason`: `peer_gone`, `protocol` |  | Frames read from one peer and not delivered to the other, by reason. |
| `relay_refusals_total` | counter | `reason`: `banned`, `buffer_full`, `connections_per_address`, `connections_total`, `listener_queue_full`, `listener_unavailable`, `listeners_per_address`, `listeners_total`, `rate_limited`, `sessions_per_address`, `sessions_per_key`, `sessions_per_route`, `sessions_total` |  | Connections, listeners, dials and visits refused by a limit or a ban, by reason. |
| `relay_rate_limited_total` | counter | `reason`: `connect`, `dial`, `dns_lookup`, `listen`, `listener_message`, `metrics_auth`, `static_share`, `web_visit`, `webhook` |  | Requests refused by a rate limit, by which. |
| `relay_auth_failures_total` | counter | `reason`: `dashboard_token`, `delete_token`, `dial_key`, `dial_proof`, `listen_proof`, `listen_token`, `metrics_token` |  | Missing or wrong credentials, by which. |
| `relay_timeouts_total` | counter | `stage`: `accept`, `handshake`, `listener_silence`, `request`, `session_idle`, `static_upload`, `web_fallback`, `web_hello` |  | Waits that ran out, by what was waited for. |
| `relay_errors_total` | counter | `kind`: `accept`, `config_reload`, `random`, `web_fallback` |  | Failures of the relay itself, by kind. |
| `relay_web_bytes_total` | counter | `direction`: `from_dialer`, `from_listener` | bytes | Bytes of web shares, by direction: from_dialer is from the browser. Also in relay_bytes_total. |
| `relay_web_sessions` | gauge |  |  | Browsers' connections to web shares open now, also in relay_sessions. |
| `relay_webhooks_forwarded_total` | counter |  |  | Webhooks forwarded to a listening computer. |
| `relay_webhooks_total` | counter | `outcome`: `accepted`, `bad_answer`, `busy`, `malformed`, `offline`, `queue_full`, `rate_limited`, `refused`, `timeout` |  | Webhooks sent to the relay's own name, by what became of them. |
| `relay_webhooks_waited_total` | counter |  |  | Webhooks that waited for the relay to have room for a session, whatever became of them. |
| `relay_webhook_hosts` | gauge |  |  | Distinct hosts webhooks were forwarded to since the relay started. |
| `relay_webhook_active_hosts` | gauge | `window`: `24h`, `7d` |  | Distinct hosts webhooks were forwarded to within the window, since the relay started. |
| `relay_webhook_repositories` | gauge |  |  | Distinct repositories webhooks were forwarded for since the relay started. |
| `relay_webhook_active_repositories` | gauge | `window`: `24h`, `7d` |  | Distinct repositories webhooks were forwarded for within the window, since the relay started. |
| `relay_banned` | gauge |  |  | Addresses banned automatically now. |
| `relay_web_hosts` | gauge |  |  | Listeners with web shares on. |
| `relay_web_blocked_hosts` | gauge |  |  | Hosts whose web shares the operator turned off. |
| `relay_web_certificate_hosts` | gauge |  |  | Distinct hosts that set a DNS-01 value in the last 7 days. |
| `relay_buffer_refusals_total` | counter | `scope`: `address`, `block`, `total` | | QUIC admissions refused by the first exhausted buffer budget. A breakdown of `buffer_full` that excludes failed attempts to grow existing streams. |
| `relay_buffered_bytes` | gauge |  | bytes | Bytes reserved for QUIC peers' windows now: the most the relay may be holding for them, not what it holds. |
| `relay_snapshots` | gauge |  |  | Static session snapshots held. |
| `relay_snapshot_bytes` | gauge |  | bytes | Bytes held for static session snapshots and uploads under way. |
| `relay_queue_depth` | gauge | `queue`: `accept`, `notify` |  | Dials waiting: accept, for their listener to accept; notify, for it to read of them. |
| `relay_capacity` | gauge | `resource`: `bandwidth_bytes_per_second`, `buffered_bytes`, `buffered_bytes_per_address`, `buffered_bytes_per_block`, `connections`, `listeners`, `session_bandwidth_bytes_per_second`, `sessions`, `snapshot_bytes`, `web_certificate_hosts`, `web_hosts` |  | The most the relay is set to hold or carry, by resource. An unlimited one is absent. |

- `relay_connections` counts sockets, not people: a session has a `dial` and an
  `accept`, and QUIC connections carry many.
- `relay_capacity` leaves out resources that are turned off or unlimited.
  Bandwidth limits apply to each direction.
- `relay_refusals_total` gathers refusals the older `relay_dials_total`,
  `relay_listens_total` and `relay_refused_connections_total` also count by
  outcome; do not add them together.
- `relay_webhooks_forwarded_total`, `relay_webhook_hosts`,
  `relay_webhook_repositories`, and their active window counts cover webhooks
  forwarded at the relay's own name (`--webhooks on`) and accepted by their
  listener (200 or 202); webhooks sent through a web zone stay inside TLS and
  are counted only in `relay_web_*`. The distinct host and repository counts
  start again at each restart, hold at most 131,072 entries as keyed hashes in
  memory, and never expose a route or repository name. A repository is told
  apart by its server and ID, so a rename does not count it again; one sent
  without an ID goes by its name.
- To see why webhooks are lost, compare
  `sum by (outcome) (rate(relay_webhooks_total[5m]))` with
  `sum by (reason) (rate(relay_refusals_total[5m]))`: `busy` beside
  `sessions_per_address` points to the address session cap. For `buffer_full`,
  check `relay_buffer_refusals_total` by scope. A QUIC dial can run out of
  buffer before it reaches the dial counter. A `queue_full` outcome means
  too many waited for one computer. Compare the
  reasons with each other, not their rate with the webhooks': a webhook that
  waits for room tries up to some 15 times, and each refused try counts in
  `relay_refusals_total` and as `busy` in `relay_dials_total`.
  `relay_webhooks_waited_total` counts each such webhook once. The relay
  also logs, at most every 10 seconds, how full each limit was, without
  naming the computer.

### Push relay metrics

| Metric | Type | Labels | Unit | What |
| --- | --- | --- | --- | --- |
| `sheprd_push_relay_build_info` | gauge | `version`; `commit` |  | The relay's version, and the commit it was built from. |
| `sheprd_push_relay_start_time_seconds` | gauge |  | seconds | When the relay started, in Unix seconds. |
| `sheprd_push_relay_pushes_total` | counter | `outcome`: `delivered`, `expired`, `gone`, `invalid`, `limited`, `refused`, `revoked`, `unavailable` |  | Pushes by the reply the caller got. |
| `sheprd_push_relay_push_types_total` | counter | `type`: `alert`, `background`, `liveactivity` |  | Pushes asked for, by push type. |
| `sheprd_push_relay_push_platforms_total` | counter | `platform`: `apns`, `fcm` |  | Pushes routed upstream, by push platform. |
| `sheprd_push_relay_attestations_total` | counter | `outcome`: `invalid`, `issued`, `limited`, `refused`, `unavailable` |  | Attestations by outcome. |
| `sheprd_push_relay_challenges_total` | counter | `outcome`: `issued`, `limited`, `unavailable` |  | Challenge requests by outcome. |
| `sheprd_push_relay_revocations_total` | counter | `outcome`: `delivered`, `expired`, `gone`, `invalid`, `limited`, `refused`, `revoked`, `unavailable` |  | Revocations by the reply the caller got. |
| `sheprd_push_relay_limited_total` | counter | `limit`: `apns`, `attest`, `device`, `fcm`, `handle`, `revoke`, `source` |  | Requests refused by a rate limit, by limit. |
| `sheprd_push_relay_rate_limited_total` | counter | `reason`: `apns`, `attest`, `device`, `fcm`, `handle`, `revoke`, `source` |  | The same as sheprd_push_relay_limited_total, under the name the relay uses. |
| `sheprd_push_relay_dashboard_logins_total` | counter | `outcome`: `blocked`, `failed`, `limited`, `succeeded` |  | Dashboard logins by outcome. |
| `sheprd_push_relay_attested_devices` | gauge |  |  | Distinct devices attested since the relay started. |
| `sheprd_push_relay_devices` | gauge | `platform`: `apns`, `fcm` |  | Distinct devices attested since the relay started, by platform. |
| `sheprd_push_relay_active_devices` | gauge | `window`: `24h`, `7d` |  | Distinct devices pushed to within the window, since the relay started. |
| `sheprd_push_relay_device_events_skipped_total` | counter | `count`: `active`, `attested` |  | Attestations and pushes left out of the device counts because they were full; one device can be skipped many times. |
| `sheprd_push_relay_platform_pushes_total` | counter | `platform`: `apns`, `fcm`; `outcome`: `delivered`, `expired`, `gone`, `invalid`, `limited`, `refused`, `revoked`, `unavailable` |  | Pushes whose handle opened, by platform and the reply the caller got. |
| `sheprd_push_relay_provider_requests_total` | counter | `provider`: `apns`, `fcm`; `outcome`: `accepted`, `error`, `gone`, `rate_limited`, `rejected` |  | Pushes handed to a provider, by its answer; accepted is not proof a phone got one. |
| `sheprd_push_relay_provider_errors_total` | counter | `provider`: `apns`, `fcm`; `reason`: `connect`, `credentials`, `disabled`, `other`, `protocol`, `rate_limited`, `request`, `server`, `timeout` |  | Pushes a provider did not take, by reason; a token that is gone is not one. |
| `sheprd_push_relay_device_registrations_total` | counter | `platform`: `apns`, `fcm`; `outcome`: `invalid`, `issued`, `limited`, `refused`, `unavailable` |  | Devices asking to register by attesting, by platform and outcome. |
| `sheprd_push_relay_device_unregistrations_total` | counter | `reason`: `gone`, `revoked` |  | Handles that stopped working: revoked by their computer, or on each push whose token the provider says is gone. |
| `sheprd_push_relay_retries_total` | counter | `provider`: `apns`, `fcm` |  | Requests to a provider sent again within one push, on a new connection or with a new access token. |
| `sheprd_push_relay_provider_duration_seconds` | histogram | `provider`: `apns`, `fcm` | seconds | How long a provider took to answer a push, retries included. |
| `sheprd_push_relay_delivery_duration_seconds` | histogram | `platform`: `apns`, `fcm` | seconds | From a push reaching the relay to its provider's answer, for pushes that got that far. |
| `sheprd_push_relay_database_duration_seconds` | histogram | `operation`: `check`, `purge`, `revoke` | seconds | How long the store of revocations took, waiting for it included. |
| `sheprd_push_relay_database_errors_total` | counter | `operation`: `check`, `purge`, `revoke` |  | Operations the store of revocations failed. |
| `sheprd_push_relay_database_operations_in_flight` | gauge |  |  | Operations waiting for the store of revocations now. |
| `sheprd_push_relay_pushes_in_flight` | gauge |  |  | Pushes waiting for a provider's answer now. |
| `sheprd_push_relay_scrapes_refused_total` | counter |  |  | Scrapes of /metrics refused for a missing or wrong token. |

- `outcome="delivered"` and `outcome="accepted"` mean Apple or Google took the
  push. Neither says whether a phone showed it, so there is no delivery rate to
  read here.
- `sheprd_push_relay_pushes_total` keeps its one label, as before; use
  `sheprd_push_relay_platform_pushes_total` for the platform. A push whose
  handle never opened has no platform, so the second can be lower.
- `sheprd_push_relay_devices` and the other device counts start again at each
  restart, and hold at most 131,072.

## What is not measured

- **Relay: `web_requests_total{status_class}` and
  `web_request_duration_seconds`.** A web share's TLS ends on the computer
  sharing it. The relay passes the bytes and cannot see requests or statuses.
  `relay_web_visits_total`, `relay_web_sessions`, `relay_web_bytes_total` and
  the session histograms are what it can see.
- **Relay: `certificate_renewals_total` and
  `certificate_earliest_expiry_timestamp_seconds`.** Those computers hold and
  renew the shares' certificates, and Caddy the relay's own. An expiry check
  on `https://DOMAIN/healthz` (Prometheus's blackbox exporter) covers Caddy's.
- **Push relay: `queue_depth` and `queue_wait_seconds`.** It has no queue: a
  push goes to its provider while the caller waits.
  `sheprd_push_relay_pushes_in_flight` and
  `sheprd_push_relay_database_operations_in_flight` show it backing up.
- **Push relay: whether a phone got a push.** Apple and Google do not say.
- **Relay: cost.** Prometheus can multiply `relay_bytes_total` by a price.
