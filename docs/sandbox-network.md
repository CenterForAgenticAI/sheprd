# Sandbox networking on Linux

A Firecracker sandbox starts offline on every boot. It has no network card.
The local host user can open a web proxy for one running sandbox. The broker
keeps the policy in memory. It never writes a grant into a VM, disk, template,
snapshot or reusable settings file.

```sh
sheprd-machine-broker sandbox new build
sheprd-machine-broker sandbox network build restricted pypi.org files.pythonhosted.org
sheprd-machine-broker sandbox run build -- curl -fsSI https://pypi.org/simple/
sheprd-machine-broker sandbox network build --json
sheprd-machine-broker sandbox network build offline
```

Use `sandbox network NAME [MODE] [--socket PATH] [--json]`. Omit the mode
to read it. For example, the query above reports
`{"machine":"build","network":{"mode":"restricted","domains":["pypi.org","files.pythonhosted.org"]}}`.
The CLI claims the sandbox as a human driver and releases it afterwards. It
does not take over a busy machine. An online mode starts a stopped sandbox.
A query or `offline` leaves a stopped sandbox stopped.

| Mode | Destinations |
| --- | --- |
| `offline` | None. Disconnect active sessions and remove the host proxy listener. |
| `restricted DOMAIN...` | Only the listed DNS names, case insensitive, on HTTP 80 and HTTPS 443. Include every redirect, mirror and download host. |
| `public` | Public IPv4 destinations, including literals, on HTTP 80 and CONNECT 443. |
| `private IPv4:PORT...` | Only the literal RFC 1918 sockets listed, e.g. `10.2.3.4:8080`. No DNS. The host itself stays blocked. |

Lists accept 1 to 64 entries. Wildcards, URL patterns, ranges and IPv6
are unsupported. Each change replaces the entire policy and disconnects
existing sessions. **Access stays open for other commands and drivers of
that running sandbox**, including background processes. Revoke it with
`offline` or stop the sandbox before handing it off. A broker restart, VM
restart, snapshot restore or clone starts offline. The control socket is
local to this Linux host user and broker process. Anyone with that host
account's privileges is trusted. No MCP tool grants access.

## Tools and limits

The sandbox agent sets lower- and upper-case `http_proxy`, `https_proxy` and
`no_proxy` for exec. The loopback relay remains available when offline, but
then there is no host listener to connect to. Tools that ignore proxy
variables cannot connect directly. No host tap device, firewall change,
privileged helper, guest DNS server or extra CA is needed. The Linux host
uses `getent -s dns ahostsv4` for absolute DNS queries. The Nix build
pins the executable in the Nix store. Other builds use `/usr/bin/getent`. Failure
to resolve or enumerate interfaces denies the connection.

- Plain HTTP supports one bodyless GET or HEAD per connection. The broker
  validates Host, reconstructs the request, and asks the origin to close.
  Use HTTPS for credentials, uploads and package operations that need POST.
- HTTPS uses CONNECT. In restricted mode the first TLS record must contain
  a complete ClientHello with a single cleartext SNI matching the approved
  host. Encrypted or fragmented ClientHello is refused. Certificate checks
  remain the guest client's responsibility. The broker cannot inspect an
  encrypted HTTP Host, URL, or payload. Trust the approved service, including
  its ability to relay traffic or route requests on shared infrastructure.
  Public and private CONNECT allow arbitrary bytes to the permitted socket.
- The host checks names before DNS, rejects any nonpermitted IPv4 answer,
  and connects to a checked numeric address. Public destinations exclude
  all directly attached IPv4 subnets, local interface addresses, private,
  loopback, shared, link-local, documentation, benchmarking, multicast and
  reserved ranges, and the Azure host virtual IP. Publicly numbered internal
  services beyond those subnets may be reachable. Use restricted mode on
  such networks. Private grants intentionally allow specific LAN services.
- Each sandbox has up to 16 simultaneous proxy connections and 64 new
  workers per second. Each connection has a 16 KiB header limit, 64 headers,
  10 seconds for the proxy request, 5 seconds for DNS, 2 seconds to connect,
  10 seconds for TLS setup, 30 seconds idle, 10 minutes total, and 1 GiB of
  relayed data in both directions combined. DNS output is limited to 32 KiB
  and 64 distinct IPv4 addresses.

## Transport

The guest forwards a local TCP stream to host CID 2, vsock port 7471.
Firecracker connects it to the host's private `agent.sock_7471` using its
[guest-initiated vsock convention](https://github.com/firecracker-microvm/firecracker/blob/main/docs/vsock.md#guest-initiated-connections).
The broker checks the Firecracker peer and owns the listener and workers.
The separate host-only policy socket checks Unix peer credentials in both
directions. Linux socket handling and DNS are separate from the portable
[policy checks](../crates/sheprd-machine-broker/src/backend/linux/network/policy.rs).
Address exclusions draw on the [IANA IPv4 special-purpose registry](https://www.iana.org/assignments/iana-ipv4-special-registry/)
and [Azure platform address](https://learn.microsoft.com/en-us/azure/virtual-network/what-is-ip-address-168-63-129-16).
