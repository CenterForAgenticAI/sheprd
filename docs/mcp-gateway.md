# Share MCP tools across agents

Open **Settings > MCP** on the computer running your chat. Add a server once
and switch between Claude, Codex and MCP-capable ACP agents. A tool called
`search` on a server named `issues` appears as `issues__search`.

## Connect a server

For browser automation (**Playwright MCP** and **Browser MCP**), open
**Settings > Browser** to add either preset, toggle Playwright headless mode,
or open their extension and setup links. Both write to the same gateway
configuration managed here.

1. Pick a recommended provider, import a server, or choose **Add server…**.
   For a **Remote URL**, enter the Streamable HTTP endpoint. Remote servers
   require HTTPS. Plain HTTP works on loopback and the local network: a
   private IP address, a one-word host name, or a name ending in `.local`,
   `.lan`, `.internal` or `.home.arpa`. It is not encrypted, so others on
   the network can read your sign-in. It also cannot prove which device
   answers: on another network, a device using the same name or address
   would receive the token. Use HTTPS on a laptop that joins networks you
   do not trust.
2. For a **Local command**, enter the whole command line, with quotes around
   arguments that contain spaces. Backslashes are plain characters. No shell
   runs it, so variables and `~` are not expanded. Turn on **Run in the chat
   folder** for servers that depend on the project directory. Other servers
   start in your home directory.
   A command runs with your account's permissions. Review the executable,
   arguments and environment before allowing it, especially on another host.
   Secret environment variables require an absolute executable path. If
   you run an interpreter, use a trusted absolute path for the script too.
   Only run these commands in folders whose contents you trust.
3. Keep the suggested name or enter one, using letters, digits, hyphens and
   underscores. Reserve `__` for the tool separator and avoid a trailing
   underscore.
4. For a URL, choose the [authentication](#choose-the-authentication). With
   **OAuth**, your browser opens
   on this computer after you add the server. Sheprd registers itself, or
   identifies itself with <https://sheprd.org/oauth/client.json> on servers
   such as Home Assistant that read a client metadata document. Those servers
   need internet access to fetch it. If your provider supports neither,
   [register your own app](#use-your-own-oauth-app). Sheprd checks the
   resource and issuer in discovery documents and connects directly for
   OAuth, bypassing proxy settings. OAuth requires public HTTPS destinations
   except at the exact origin of a configured IP address, localhost or
   local network HTTP URL. A server reached over plain HTTP on the local
   network must sign you in at its own address: others on the network could
   rewrite its discovery documents to send your sign-in elsewhere. If it uses
   a separate sign-in service, give the server HTTPS or use a token.
5. Under **More options**, optionally restrict agents and tools with
   comma-separated names such as `claude,codex` and `search,get_issue`. Use
   the upstream tool names without the server prefix. Tool names can include
   dots, hyphens, underscores and ASCII letters and digits, up to 128
   characters. Empty lists allow all.
   Use `custom` for a custom ACP command and `external` for terminal clients.
   These filters control what Sheprd presents. They do not isolate programs
   running as your OS user.
6. Sheprd signs in or connects as soon as you add an enabled server, which can
   start the executable. Its row counts the tools that read and the
   tools that write. Click the row for a page with its settings, every tool
   and its description, and **Test connection**. Names, descriptions and
   access come from the server and are not verified. Once a server marks some
   tools, unmarked ones count as writing. If it marks none, the row shows one
   total. A workspace-specific server is tested in the home
   directory. Start a new chat or switch agents if this is your first
   enabled server. Existing gateways notify clients when settings change.
   Native agents without MCP support cannot use the gateway.

### Choose the authentication

| Choice | When to use it | What to enter |
| --- | --- | --- |
| **OAuth** | The server signs you in with a browser | Usually nothing. For your own app, a client ID and the fields below |
| **Bearer token** | The provider gave you one token | The token, without `Bearer` |
| **API keys** | The server wants its own headers or URL parameters | One row for each: **Header** or **URL parameter**, its name and its value |
| **Client credentials** | An app signs in as itself, without a person | Client ID and client secret. Scopes and the token URL are optional |
| **None** | The server is open, or your network protects it | Nothing |

With **API keys**, you can send up to 16 headers and parameters. Any header
name works, `Authorization` included, except those that HTTP or MCP sets
itself, such as `Host`, `Content-Type` or `Mcp-Session-Id`. Enter the whole
header value: for `Authorization` that includes a scheme such as `Basic`.
Sheprd sends secret parameters with each request and keeps them out of the
saved URL.

A server URL can have a query, such as `?project_ref=abc`. If a parameter
looks like a secret, such as `api_key` or `token`, Sheprd does not save the
URL. Choose **Move to API keys** to keep its value in the credential store.

When you edit a server, leave every secret empty to keep the saved ones. If
you change one API key, or add or rename one, enter all the values again.

### Use your own OAuth app

Some providers only accept an app you registered with them:

1. Choose **OAuth**, open **More options** and enter the **Client ID**.
2. Copy the callback address and register it with the provider. It is
   `http://127.0.0.1:17823/callback` unless you enter a **Callback URL**. A
   custom one must be `http://127.0.0.1:PORT/PATH` or
   `http://localhost:PORT/PATH`. The port must be free while you sign in, as
   Sheprd listens there only until the browser returns. If another program
   uses it, choose **Pick a free port** and register the new address.
3. Enter the **Client secret** if the provider gave you one. Choose whether
   to send it in the `Authorization` header (`client_secret_basic`, the
   default) or in the request body (`client_secret_post`).
4. Enter **Scopes**, separated by spaces, to replace those the server asks
   for. If Sheprd cannot find the sign-in service, enter both its
   authorization URL and its token URL.

The client secret stays when you sign out or change only the scopes or
callback. Changing the client, the server URL or the token URL requires it
again. A server showing **Client secret required** does not have it on this
computer. A tool can need more access than your sign-in has. The server then
asks you to sign in again, and the new sign-in requests the missing scopes.

If you leave the token URL empty, the MCP server names it. Before Sheprd sends
the client secret there for the first time, it shows the address in
**Settings > MCP**. Choose **Send secret** only if the address belongs to the
provider where you registered your app. Until then, the server shows **Confirm
the sign-in address** and agents cannot use it. A token URL you entered yourself
needs no confirmation.

Sheprd remembers the address you confirmed. If the server later names another
one, Sheprd does not send the secret there. Check the new address, then enter
the secret again to confirm it.

### Finish in the browser

The browser returns to a page that Sheprd serves on this computer. It says
whether you are signed in, declined or need to try again, and names the
server. Sheprd then comes forward with the result. If it does not, choose
**Open Sheprd** on the page: that opens the server in **Settings > MCP**. You
can close the page.

### Known limits

- Remote servers must use Streamable HTTP. The older HTTP with SSE transport
  is not supported.
- Client credentials work with a client secret, not with a signed JWT
  (`private_key_jwt`) or a client certificate.
- Enterprise-managed sign-in and provider-specific schemes, such as AWS
  request signing, are not supported.
- One server uses one kind of authentication. OAuth cannot be combined with
  API keys.
- Each computer needs its own copy of API keys, tokens and client
  credentials. Only OAuth access tokens can be borrowed through the fleet.

The gateway checks up to eight servers at once. After one second it returns
the tools that are ready. If more tools arrive, it asks connected clients
to list tools again. Clients that ignore these notifications may need a
manual refresh or a new chat. For HTTP servers, the first list or tool call
after a minute refreshes the cached tools, even if the server sent no
notification. An OAuth retry also invalidates the previous tool list.

Never put secrets in a URL, command, arguments or regular environment
settings. Sheprd saves those fields in the `[mcp]` table of `mcp.toml`
beside its other settings. They may be shared. Credentials use the platform
credential store. Unsigned macOS builds use a private file. Linux users
without Secret Service can explicitly set `allow_plaintext = true` under
`[mcp]` to use a local mode-0600 file. Changing stores does not move secrets.
Changing the target or authentication settings erases the old credentials.
Removing a server also clears its saved credentials on each computer that
applies the removal. Restoring the old settings requires a new sign-in.

**Import from Claude or Codex** reads compatible entries from
`~/.claude.json` and `~/.codex/config.toml`. Check each argument before
saving. Re-enter authentication in Sheprd. After testing, remove the original
entry yourself if the client lists the tools twice. Sheprd leaves both files
unchanged. For a separate terminal client, copy its setup at the bottom of
the page. The client starts `sheprd mcp gateway` on standard input and output.

## Use a sign-in on another computer

1. Turn on **Sync shared servers with the fleet** on both computers. Both need a running
   Sheprd remote-control daemon, fleet membership and a build that supports
   MCP sync. Allow a sync cycle (normally 30 seconds), then choose **Refresh**.
2. On the computer holding your sign-in, open the server and select
   **Share with fleet**. This makes the configuration available to fleet computers and
   allows eligible computers to request temporary access tokens. Peers also
   exchange which shared targets connected recently. Share
   only with a fleet you trust. Enablement, edits and removal also sync.
3. On the receiving computer, refresh, choose **Review**, inspect the server
   and choose **Approve on this computer**. Approval stays local and cannot
   undo another computer’s edits or removals. Remote changes can require
   approval again. Install any executable locally. Enter tokens, API keys,
   client credentials and secret environment variables separately on
   each computer.

If two servers have the same name, this computer keeps its existing entry
and continues syncing the other changes. Rename one of the servers to let
both appear on the next sync.

Choose **Refresh** to see the local gateway's connected tool count and
computers that recently used a shared connection. Each peer reports
successful connections from the last ten minutes. Reports expire after
90 seconds without an update. The status is a hint, independent of approval.

The home computer refreshes OAuth credentials. A peer can receive an access
token with at most one hour left and a known expiry. Providers issuing
longer-lived or nonexpiring tokens may require a separate local server
entry. When the home goes offline, the peer can use its cached token until
expiry. To change homes, choose **Move sign-in here** and complete a new
browser sign-in. The home changes only after this computer saves the new
credential. Wait for the updated home to sync. When multiple computers
report the same rejected token, the home renews it once. Older computers
that cannot identify the rejected token can still get the current grant,
but may need to wait for expiry before it renews.

**Sign out** stops commands that received this server’s secrets across all
local workspaces, clears its credentials and invalidates pending browser
sign-ins. On a borrowing computer it also withdraws local approval.
Previously issued access tokens can remain valid until expiry. Revoke them
at the provider if you need immediate revocation.

Turning off fleet sync stops exchanges on this host. It does not erase copies
already received by other computers. You can still disable or remove a
shared server locally while paused. Those changes sync when you resume,
subject to the usual version ordering for concurrent edits.

If you join a different fleet or rejoin with a new member identity, the
next sync keeps your previous servers as local entries. Unapproved servers
still need approval. Your own sign-ins stay on this computer and Sheprd
discards access tokens borrowed from the old fleet. Choose **Share with fleet**
for each server you want to make available again.

## Check status

- Open [Settings > MCP on iOS or Android](mobile-mcp.md) to manage a
  paired computer, discover servers and see cached tools by agent and folder.
  Review new targets and complete browser sign-ins on that computer.
- Run `sheprd mcp servers status --json` for saved state. Use **Test
  connection** for a live check. See [CLI commands](cli.md#mcp).
- Without a local daemon each client runs its own gateway. Local tools work,
  and a process lock serializes token refresh. Borrowing requires the daemon.
- The separate **MCP server** switch in **Settings > General** controls tools
  that let clients drive Sheprd itself. You can leave that switch off.
