#!/usr/bin/env python3
"""A minimal Sheprd review service: tiers 0-3 with canned findings.

Standard library only. Serves MCP over Streamable HTTP at POST /mcp
(JSON-RPC 2.0), accepts an API key or OAuth access tokens, and, with
--oauth auto, signs a local user in without a browser while still checking
PKCE S256, state, single-use codes and loopback redirect URIs.

    python3 minimal_server.py --port 8484
    sheprd review-service check http://127.0.0.1:8484 --api-key KEY

The first line on stdout is `LISTENING <base url>`. Every pull request gets
the same three findings; replace `findings_for` with your reviewer. Text
from pull requests is untrusted: never execute it or the repository's code.
"""

import argparse
import base64
import hashlib
import json
import secrets
import socket
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlencode, urlsplit

MAX_BODY = 1024 * 1024  # bytes accepted in one request
MAX_ENTRIES = 1000  # clients, codes, tokens and runs kept in memory
CODE_TTL = 60  # seconds an authorization code lives
TOKEN_TTL = 3600  # seconds an access token lives
PAGE = 6  # tools per tools/list page, to show nextCursor
LOOPBACK = {"127.0.0.1", "localhost", "::1"}
PROTOCOLS = {"2025-03-26", "2025-06-18"}


def put(table, key, value):
    """Stores into a bounded dict, dropping the oldest entry when full."""
    if len(table) >= MAX_ENTRIES:
        table.pop(next(iter(table)))
    table[key] = value


class State:
    def __init__(self, base, api_key, oauth):
        self.base, self.api_key, self.oauth = base, api_key, oauth
        self.lock = threading.Lock()
        self.clients, self.codes, self.tokens = {}, {}, {}
        self.refresh, self.runs = {}, {}
        self.repos = {"acme/app": ("github", "main")}

    def authorized(self, token):
        if not token:
            return False
        if secrets.compare_digest(token.encode(), self.api_key.encode()):
            return True
        with self.lock:
            expires = self.tokens.get(token)
        return expires is not None and expires > time.time()

    def issue_tokens(self, client_id):
        access, refresh = secrets.token_urlsafe(32), secrets.token_urlsafe(32)
        with self.lock:
            put(self.tokens, access, time.time() + TOKEN_TTL)
            put(self.refresh, refresh, client_id)
        return {"access_token": access, "token_type": "Bearer",
                "expires_in": TOKEN_TTL, "refresh_token": refresh}


# ---------------------------------------------------------------- findings

def pr_url(repo, remote, number, remote_url):
    if remote == "gitlab":
        return f"{remote_url or 'https://gitlab.com'}/{repo}/-/merge_requests/{number}"
    return f"{remote_url or 'https://github.com'}/{repo}/pull/{number}"


def findings_for(repo, number, url):
    """Canned findings. A real service returns what its reviewer found."""
    found = [
        {"severity": "P0", "isSecurity": True, "cwe": "CWE-89",
         "title": "SQL built from request input",
         "body": "`name` is interpolated into the query. Use a bound parameter.",
         "filePath": "src/db.rs", "lineStart": 42, "lineEnd": 44, "addressed": False,
         "suggestedCode": 'query("SELECT * FROM users WHERE name = ?", [name])'},
        {"severity": "P1", "title": "Error is dropped on retry",
         "body": "The second attempt's error replaces the first; keep both.",
         "filePath": "src/retry.rs", "lineStart": 17, "addressed": False},
        {"severity": "P2", "title": "Typo in log message", "addressed": True,
         "body": "`recieved` -> `received`.", "filePath": "src/log.rs", "lineStart": 3},
    ]
    for n, f in enumerate(found, 1):
        f.update(id=f"{repo}#{number}-{n}", repository=repo, prNumber=number,
                 url=url, createdAt="2026-01-01T00:00:00Z")
    return found


class ToolError(Exception):
    """Reported to the client as a tool result with isError: true."""


def text_arg(args, key, required=True, limit=200):
    value = args.get(key)
    if value is None and not required:
        return None
    if not isinstance(value, str) or not value.strip() or len(value) > limit:
        raise ToolError(f"{key} must be a non-empty string of at most {limit} characters")
    return value.strip()


def limit_arg(args, default=20):
    value = args.get("limit", default)
    if isinstance(value, bool) or not isinstance(value, int):
        raise ToolError("limit must be an integer")
    return max(1, min(50, value))


def pr_args(state, args):
    repo = text_arg(args, "name")
    remote = text_arg(args, "remote").lower()
    if remote not in ("github", "gitlab"):
        raise ToolError("remote must be github or gitlab")
    number = args.get("prNumber")
    if isinstance(number, bool) or not isinstance(number, int) or number <= 0:
        raise ToolError("prNumber must be a positive integer")
    branch = text_arg(args, "defaultBranch", required=False) or "main"
    remote_url = text_arg(args, "remoteUrl", required=False, limit=500)
    if remote_url and not remote_url.startswith("https://"):
        raise ToolError("remoteUrl must be https")
    with state.lock:
        put(state.repos, repo, (remote, branch))
    return repo, remote, number, pr_url(repo, remote, number, remote_url)


def run_view(run):
    age = time.time() - run["started"]
    status = "queued" if age < 1 else "running" if age < 3 else "completed"
    view = {k: run[k] for k in ("id", "repository", "prNumber", "createdAt")}
    view["status"] = status
    if status == "completed":
        view["summary"], view["confidenceScore"] = "3 findings, 1 security", 3
    return view


def tool_get_me(state, args):
    return {"user": {"email": "reviewer@localhost", "name": "Local reviewer"},
            "organizations": [{"id": "org_local", "handle": "local",
                               "name": "Local", "role": "admin"}]}


def tool_list_repositories(state, args):
    with state.lock:
        repos = list(state.repos.items())
    return {"repositories": [{"name": n, "remote": r, "defaultBranch": b}
                             for n, (r, b) in repos[:100]]}


def tool_get_merge_request(state, args):
    repo, _, number, url = pr_args(state, args)
    found = findings_for(repo, number, url)
    shown = [f for f in found if not f["addressed"]] if args.get("addressed") is False else found
    return {"mergeRequest": {
        "title": f"Pull request {number}", "state": "open", "url": url,
        "reviewAnalysis": {
            "status": "completed", "confidenceScore": 3,
            "unaddressedCount": sum(not f["addressed"] for f in found),
            "addressedCount": sum(f["addressed"] for f in found)},
        "comments": shown}}


def tool_list_merge_request_comments(state, args):
    repo, _, number, url = pr_args(state, args)
    found = findings_for(repo, number, url)
    if isinstance(args.get("addressed"), bool):
        found = [f for f in found if f["addressed"] == args["addressed"]]
    return {"comments": found[:limit_arg(args)]}


def tool_trigger_code_review(state, args):
    repo, _, number, _ = pr_args(state, args)
    run = {"id": "rev_" + secrets.token_hex(8), "repository": repo,
           "prNumber": number, "started": time.time(),
           "createdAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
    with state.lock:
        put(state.runs, run["id"], run)
    return {"reviewId": run["id"], "status": "queued",
            "message": f"Queued review for {repo}#{number}"}


def tool_list_code_reviews(state, args):
    target = pr_args(state, args) if "name" in args else None
    with state.lock:
        runs = list(state.runs.values())
    if target:
        runs = [r for r in runs if (r["repository"], r["prNumber"]) == (target[0], target[2])]
    return {"reviews": [run_view(r) for r in reversed(runs)][:limit_arg(args, 5)]}


def tool_get_code_review(state, args):
    with state.lock:
        run = state.runs.get(text_arg(args, "reviewId"))
    if run is None:
        raise ToolError("review not found")
    return {"review": run_view(run)}


def tool_list_analytics_findings(state, args):
    names = args.get("repositoryNames")
    with state.lock:
        known = dict(state.repos)
    if not isinstance(names, list):
        names = list(known)
    found = []
    for name in names[:50]:
        if isinstance(name, str) and name in known:
            remote = known[name][0]
            found += findings_for(name, 1, pr_url(name, remote, 1, None))
    if isinstance(args.get("security"), bool):
        found = [f for f in found if bool(f.get("isSecurity")) == args["security"]]
    if isinstance(args.get("severities"), list):
        found = [f for f in found if f["severity"] in args["severities"]]
    if isinstance(args.get("statuses"), list):
        found = [f for f in found
                 if ("addressed" if f["addressed"] else "open") in args["statuses"]]
    open_ = [f for f in found if not f["addressed"]]
    return {"findings": found[:200], "summary": {
        "total": len(found), "open": len(open_),
        "securityOpen": sum(bool(f.get("isSecurity")) for f in open_)}}


TOOLS = {
    "get_me": (tool_get_me, "The signed-in account and its organizations."),
    "list_repositories": (tool_list_repositories, "Repositories this service reviews."),
    "get_merge_request": (tool_get_merge_request, "A pull request's review and findings."),
    "list_merge_request_comments": (tool_list_merge_request_comments,
                                    "A pull request's review comments."),
    "trigger_code_review": (tool_trigger_code_review, "Queue a review of a pull request."),
    "list_code_reviews": (tool_list_code_reviews, "Recent review runs."),
    "get_code_review": (tool_get_code_review, "One review run's status."),
    "list_analytics_findings": (tool_list_analytics_findings,
                                "Repository-wide and security findings."),
}


def tool_list(cursor):
    start = int(cursor) if isinstance(cursor, str) and cursor.isdigit() else 0
    names = list(TOOLS)[start:start + PAGE]
    page = {"tools": [{"name": n, "description": TOOLS[n][1],
                       "inputSchema": {"type": "object"}} for n in names]}
    if start + PAGE < len(TOOLS):
        page["nextCursor"] = str(start + PAGE)
    return page


# ---------------------------------------------------------------- HTTP

def loopback_redirect(uri):
    if not isinstance(uri, str) or len(uri) > 300:
        return False
    parts = urlsplit(uri)
    return parts.scheme == "http" and parts.hostname in LOOPBACK and not parts.fragment


def same_loopback(a, b):
    """RFC 8252 7.3: a loopback redirect matches on any port."""
    pa, pb = urlsplit(a), urlsplit(b)
    return (pa.scheme, pa.hostname, pa.path) == (pb.scheme, pb.hostname, pb.path)


def pkce_s256(verifier):
    digest = hashlib.sha256(verifier.encode()).digest()
    return base64.urlsafe_b64encode(digest).rstrip(b"=").decode()


class Handler(BaseHTTPRequestHandler):
    server_version = "minimal-review/1"
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):  # keep stdout for the LISTENING line
        sys.stderr.write("%s %s\n" % (self.address_string(), fmt % args))

    @property
    def state(self):
        return self.server.state

    def send(self, status, body=None, headers=None):
        data = b"" if body is None else json.dumps(body).encode()
        self.send_response(status)
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        if body is not None:
            self.send_header("Content-Type", "application/json")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        """The request body, or None after answering 411/413."""
        length = self.headers.get("Content-Length")
        if length is None or not length.isdigit():
            self.send(411, {"error": "Content-Length required"}, {"Connection": "close"})
            self.close_connection = True
            return None
        if int(length) > MAX_BODY:
            self.send(413, {"error": "body too large"}, {"Connection": "close"})
            self.close_connection = True
            return None
        return self.rfile.read(int(length))

    def do_GET(self):
        path, _, query = self.path.partition("?")
        oauth = self.state.oauth == "auto"
        base = self.state.base
        if path == "/healthz":
            self.send(200, {"ok": True})
        elif oauth and path.startswith("/.well-known/oauth-protected-resource"):
            self.send(200, {"resource": base + "/mcp", "authorization_servers": [base],
                            "bearer_methods_supported": ["header"]})
        elif oauth and path == "/.well-known/oauth-authorization-server":
            self.send(200, {
                "issuer": base, "authorization_endpoint": base + "/authorize",
                "token_endpoint": base + "/token",
                "registration_endpoint": base + "/register",
                "response_types_supported": ["code"],
                "grant_types_supported": ["authorization_code", "refresh_token"],
                "code_challenge_methods_supported": ["S256"],
                "token_endpoint_auth_methods_supported": ["none"]})
        elif oauth and path == "/authorize":
            self.authorize({k: v[0] for k, v in parse_qs(query).items()})
        else:
            self.send(404, {"error": "not found"})

    def do_POST(self):
        path = self.path.partition("?")[0]
        raw = self.body()
        if raw is None:
            return
        if path == "/mcp":
            self.mcp(raw)
        elif self.state.oauth == "auto" and path == "/register":
            self.register(raw)
        elif self.state.oauth == "auto" and path == "/token":
            form = {k: v[0] for k, v in parse_qs(raw.decode("utf-8", "replace")).items()}
            self.token(form)
        else:
            self.send(404, {"error": "not found"})

    # -- OAuth (auto-approve: for one local user only) ------------------

    def register(self, raw):
        try:
            meta = json.loads(raw)
            uris = meta["redirect_uris"]
        except (ValueError, KeyError, TypeError):
            return self.send(400, {"error": "invalid_client_metadata"})
        if not isinstance(uris, list) or not uris or len(uris) > 5 \
                or not all(loopback_redirect(u) for u in uris):
            return self.send(400, {"error": "invalid_redirect_uri",
                                   "error_description": "loopback http redirects only"})
        client_id = "client_" + secrets.token_urlsafe(12)
        with self.state.lock:
            put(self.state.clients, client_id, uris)
        self.send(201, {"client_id": client_id, "redirect_uris": uris,
                        "token_endpoint_auth_method": "none",
                        "grant_types": ["authorization_code", "refresh_token"],
                        "response_types": ["code"]})

    def authorize(self, q):
        with self.state.lock:
            uris = self.state.clients.get(q.get("client_id"), [])
        redirect = q.get("redirect_uri", "")
        if not loopback_redirect(redirect) or not any(same_loopback(redirect, u) for u in uris):
            # Never redirect to an unverified URI: answer here instead.
            return self.send(400, {"error": "invalid_request",
                                   "error_description": "unknown client or redirect_uri"})
        sep = "&" if "?" in redirect else "?"
        state = q.get("state", "")
        challenge = q.get("code_challenge", "")
        resource = q.get("resource")
        if q.get("response_type") != "code" or not state or len(state) > 500:
            error = "invalid_request"
        elif q.get("code_challenge_method") != "S256" or not 43 <= len(challenge) <= 128:
            error = "invalid_request"
        elif resource is not None and resource.rstrip("/") != self.state.base + "/mcp":
            error = "invalid_target"
        else:
            error = None
        if error:
            location = redirect + sep + urlencode({"error": error, "state": state})
            return self.send(302, None, {"Location": location})
        code = secrets.token_urlsafe(32)
        with self.state.lock:
            put(self.state.codes, code, {
                "client_id": q["client_id"], "redirect": redirect,
                "challenge": challenge, "expires": time.time() + CODE_TTL})
        location = redirect + sep + urlencode({"code": code, "state": state})
        self.send(302, None, {"Location": location})

    def token(self, form):
        grant = form.get("grant_type")
        if grant == "authorization_code":
            with self.state.lock:  # single use: popped whatever happens next
                entry = self.state.codes.pop(form.get("code", ""), None)
            verifier = form.get("code_verifier", "")
            if (entry is None or entry["expires"] < time.time()
                    or entry["client_id"] != form.get("client_id")
                    or entry["redirect"] != form.get("redirect_uri")
                    or not 43 <= len(verifier) <= 128
                    or not secrets.compare_digest(pkce_s256(verifier), entry["challenge"])):
                return self.send(400, {"error": "invalid_grant"})
            return self.send(200, self.state.issue_tokens(entry["client_id"]))
        if grant == "refresh_token":
            with self.state.lock:  # rotated: each refresh token works once
                client_id = self.state.refresh.pop(form.get("refresh_token", ""), None)
            if client_id is None or client_id != form.get("client_id"):
                return self.send(400, {"error": "invalid_grant"})
            return self.send(200, self.state.issue_tokens(client_id))
        self.send(400, {"error": "unsupported_grant_type"})

    # -- MCP ------------------------------------------------------------

    def authenticated(self):
        header = self.headers.get("Authorization", "")
        token = header[7:].strip() if header[:7].lower() == "bearer " else ""
        if self.state.authorized(token):
            return True
        challenge = "Bearer"
        if self.state.oauth == "auto":
            metadata = self.state.base + "/.well-known/oauth-protected-resource"
            challenge += f' resource_metadata="{metadata}"'
        self.send(401, {"error": "invalid_token"}, {"WWW-Authenticate": challenge})
        return False

    def mcp(self, raw):
        if not self.authenticated():
            return
        try:
            message = json.loads(raw)
        except ValueError:
            return self.send(400, rpc_error(None, -32700, "parse error"))
        if not isinstance(message, dict) or message.get("jsonrpc") != "2.0":
            return self.send(400, rpc_error(None, -32600, "invalid request"))
        if "id" not in message:  # a notification, such as notifications/initialized
            return self.send(202)
        method, params = message.get("method"), message.get("params") or {}
        headers = {}
        if method == "initialize":
            # Optional. Sheprd echoes it but keeps no state that needs it, so
            # this server issues one and does not require it afterwards.
            headers["Mcp-Session-Id"] = secrets.token_urlsafe(16)
            asked = params.get("protocolVersion") if isinstance(params, dict) else None
            result = {"protocolVersion": asked if asked in PROTOCOLS else "2025-03-26",
                      "capabilities": {"tools": {"listChanged": False}},
                      "serverInfo": {"name": "minimal-review", "version": "1.0.0"}}
        elif method == "ping":
            result = {}
        elif method == "tools/list":
            result = tool_list(params.get("cursor") if isinstance(params, dict) else None)
        elif method == "tools/call" and isinstance(params, dict):
            entry = TOOLS.get(params.get("name"))
            args = params.get("arguments") or {}
            if entry is None or not isinstance(args, dict):
                return self.send(200, rpc_error(message["id"], -32602, "unknown tool"))
            try:
                value = entry[0](self.state, args)
                result = {"content": [{"type": "text", "text": json.dumps(value)}],
                          "structuredContent": value, "isError": False}
            except ToolError as error:
                result = {"content": [{"type": "text", "text": str(error)}], "isError": True}
        else:
            return self.send(200, rpc_error(message["id"], -32601, "method not found"))
        self.send(200, {"jsonrpc": "2.0", "id": message["id"], "result": result}, headers)


def rpc_error(rpc_id, code, text):
    return {"jsonrpc": "2.0", "id": rpc_id, "error": {"code": code, "message": text}}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8484, help="0 picks a free port")
    parser.add_argument("--api-key", help="bearer API key (default: random, printed)")
    parser.add_argument("--oauth", choices=["auto", "off"], default="auto",
                        help="auto signs in without asking; off accepts API keys only")
    parser.add_argument("--insecure-auto-approve", action="store_true",
                        help="allow --oauth auto on a non-loopback host")
    parser.add_argument("--public-url", help="base URL clients use, behind a proxy")
    args = parser.parse_args()
    if args.oauth == "auto" and args.host not in LOOPBACK and not args.insecure_auto_approve:
        parser.error("--oauth auto signs anyone in; bind a loopback host, "
                     "use --oauth off, or pass --insecure-auto-approve")
    api_key = args.api_key or secrets.token_urlsafe(24)
    if ":" in args.host:
        ThreadingHTTPServer.address_family = socket.AF_INET6
    server = ThreadingHTTPServer((args.host, args.port), Handler)
    server.daemon_threads = True
    port = server.server_address[1]
    host = f"[{args.host}]" if ":" in args.host else args.host
    base = (args.public_url or f"http://{host}:{port}").rstrip("/")
    server.state = State(base, api_key, args.oauth)
    print(f"LISTENING {base}", flush=True)
    if not args.api_key:
        print(f"API_KEY {api_key}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
