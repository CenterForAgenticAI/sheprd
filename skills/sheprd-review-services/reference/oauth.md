# OAuth for review services

OAuth is optional: a server that answers 404 on
`/.well-known/oauth-protected-resource` takes API keys only. When it is
offered, Sheprd signs in as a public client with PKCE, following RFC 9728
(protected resource metadata), RFC 8414 (authorization server metadata),
RFC 7591 (dynamic client registration) and RFC 8252 (loopback redirects).

The authorization server may be the review service itself (as in the
example) or another origin. Every URL must be `https://`, except on
`localhost`, `127.0.0.1` and `::1`.

## The order Sheprd calls

1. `GET <api_url>/.well-known/oauth-protected-resource`

   ```json
   {"resource": "https://review.example.com/mcp",
    "authorization_servers": ["https://review.example.com"],
    "bearer_methods_supported": ["header"]}
   ```

   Sheprd reads the first `authorization_servers` entry. A 404 means API
   keys only; any other failure is an error.

2. `GET <authorization_server>/.well-known/oauth-authorization-server`

   ```json
   {"issuer": "https://review.example.com",
    "authorization_endpoint": "https://review.example.com/authorize",
    "token_endpoint": "https://review.example.com/token",
    "registration_endpoint": "https://review.example.com/register",
    "response_types_supported": ["code"],
    "grant_types_supported": ["authorization_code", "refresh_token"],
    "code_challenge_methods_supported": ["S256"],
    "token_endpoint_auth_methods_supported": ["none"]}
   ```

   `authorization_endpoint` and `token_endpoint` are required. Without
   `registration_endpoint` the user must enter a client id in Settings
   (`oauth_client_id`), and the checker cannot sign in.

3. Sheprd binds `127.0.0.1:<random port>` and, without a configured client
   id, registers: `POST <registration_endpoint>` with JSON

   ```json
   {"client_name": "Sheprd",
    "redirect_uris": ["http://127.0.0.1:53917/callback"],
    "grant_types": ["authorization_code", "refresh_token"],
    "response_types": ["code"],
    "token_endpoint_auth_method": "none"}
   ```

   Answer 2xx with at least `{"client_id": "..."}`. Refuse (400
   `invalid_redirect_uri`) any redirect URI that is not `http` on
   `127.0.0.1`, `localhost` or `[::1]`. Bound how many clients you keep.

4. Sheprd opens the browser at

   ```
   <authorization_endpoint>?response_type=code&client_id=...
     &redirect_uri=http%3A%2F%2F127.0.0.1%3A53917%2Fcallback
     &code_challenge=<base64url(sha256(verifier))>&code_challenge_method=S256
     &state=<random>&resource=<api_url>/mcp
   ```

   The server signs the person in (or, auto-approving, does not ask) and
   redirects with HTTP 302 to `redirect_uri?code=...&state=...`, `state`
   unchanged. Errors go back the same way as `?error=...&state=...`, but
   only once `client_id` and `redirect_uri` are verified; before that,
   answer the error page directly and never redirect.

5. Sheprd's loopback listener receives `GET /callback?code=...&state=...`,
   checks `state`, and exchanges the code: `POST <token_endpoint>` with
   `Content-Type: application/x-www-form-urlencoded`

   ```
   grant_type=authorization_code&client_id=...&code=...
     &redirect_uri=http%3A%2F%2F127.0.0.1%3A53917%2Fcallback&code_verifier=...
   ```

   ```json
   {"access_token": "...", "token_type": "Bearer",
    "expires_in": 3600, "refresh_token": "..."}
   ```

   `access_token` is required; `expires_in` (seconds) and `refresh_token`
   are optional but expected. Any non-2xx reply fails sign-in; use 400
   with `{"error": "invalid_grant"}`.

6. Before the token expires, Sheprd refreshes: `POST <token_endpoint>`,
   form-encoded,

   ```
   grant_type=refresh_token&refresh_token=...&client_id=...
   ```

   Answer like step 5. A new `refresh_token` replaces the old one; without
   one Sheprd keeps the old. A non-2xx reply makes the user sign in again.

The access token is then sent as `Authorization: Bearer` to `/mcp`. A bad
or expired one gets 401 with
`WWW-Authenticate: Bearer resource_metadata="<api_url>/.well-known/oauth-protected-resource"`.

## Rules the server must keep

- **PKCE S256 only.** Refuse `code_challenge_method` other than `S256`
  and challenges outside 43 to 128 characters. At the token endpoint,
  compare `base64url_nopad(sha256(code_verifier))` with the stored
  challenge in constant time. A wrong verifier fails with `invalid_grant`;
  the checker sends one on purpose.
- **Codes** are random (32 bytes or more), single-use (delete on first
  exchange attempt, success or not), expire within about 60 seconds, and
  are bound to the `client_id`, `redirect_uri` and challenge they were
  issued with.
- **Redirect URIs** must match a registered one. For loopback URIs match
  scheme, host and path and allow any port (RFC 8252 section 7.3), since
  Sheprd picks a new port each sign-in.
- **`state`** is required and returned unchanged.
- **`resource`**, when sent, must be this service's `<api_url>/mcp`; else
  `invalid_target`. Issue tokens only for that resource.
- **Refresh tokens** rotate: each works once, and only for its client.
- **Tokens and codes** never appear in logs or URLs other than the
  redirect. Store hashes if they live in a database.

## Auto-approve servers

A local single-user server may skip the login page: `/authorize`
redirects with a code at once. Everything above still applies. Because
anyone who can reach `/authorize` gets a token, refuse to start in this
mode unless bound to a loopback address, or given an explicit flag such as
`--insecure-auto-approve`. The checker
(`sheprd review-service check URL` without `--api-key`) signs in this way,
headlessly: it fetches the authorize URL without following redirects,
expects a 3xx whose `Location` starts with its redirect URI, and then
exchanges the code twice in separate sign-ins: once with a wrong verifier,
which must fail, and once with the right one.

## Real OAuth servers

A shared server signs people in with the forge they review: redirect from
`/authorize` to GitHub's or GitLab's OAuth (with its own state and PKCE),
and on return map the forge account to a local user, check they can see
the repositories they will query, show a consent page naming Sheprd and
the redirect URI's port, and then redirect to Sheprd's `redirect_uri` with
your own code. Never pass the forge's token to Sheprd. Scope each issued
token to that user's repositories in every tool call.

The checker reports such a server's sign-in as skipped ("asks a person to
approve"); sign in from Settings > Providers > Review services and run the
checker with the API key or a token instead.
