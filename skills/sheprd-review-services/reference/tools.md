# Review service tools

Every call is `POST <api_url>/mcp` with these headers:

| Header | Value |
| --- | --- |
| `Authorization` | `Bearer <API key or OAuth access token>` |
| `Content-Type` | `application/json` |
| `Accept` | `application/json, text/event-stream` |
| `Mcp-Session-Id` | Echoed back once the server sends one |
| `X-Greptile-Tenant` | Optional organization handle or id, when the user set one |

Reply with `Content-Type: application/json` and one JSON-RPC response, or
`text/event-stream` with the response in a `data:` frame. Sheprd follows
no redirects and reads at most 4 MiB.

HTTP status matters more than the body for errors:

| Status | Sheprd says |
| --- | --- |
| 401 | Sign in again (missing, wrong or expired token) |
| 403 | No access |
| 429 | Rate limited; `Retry-After: <seconds>` or `X-RateLimit-Reset: <epoch>` sets the retry time |
| other non-2xx | The status code |

## initialize

Sheprd sends it first on each connection:

```json
{"jsonrpc": "2.0", "id": 1, "method": "initialize",
 "params": {"protocolVersion": "2025-03-26", "capabilities": {},
            "clientInfo": {"name": "sheprd", "version": "1.2.3"}}}
```

```json
{"jsonrpc": "2.0", "id": 1, "result": {
  "protocolVersion": "2025-03-26",
  "capabilities": {"tools": {"listChanged": false}},
  "serverInfo": {"name": "my-reviewer", "version": "1.0.0"}}}
```

A `Mcp-Session-Id` header on this reply is optional; Sheprd sends it back
on later requests but does not start over when one is refused, so a server
that issues them should accept unknown or expired ones. Sheprd then
sends `{"jsonrpc": "2.0", "method": "notifications/initialized"}`, which
has no `id`: answer HTTP 202 with an empty body.

## tools/list

```json
{"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}
```

```json
{"jsonrpc": "2.0", "id": 2, "result": {
  "tools": [{"name": "get_me", "description": "The signed-in account.",
             "inputSchema": {"type": "object"}}],
  "nextCursor": "6"}}
```

Sheprd follows `nextCursor` (sent back as `params.cursor`) for up to 8
pages and keeps up to 256 names. Only `name` is read. A tier counts only
when all its tools are listed; a server that does not answer `tools/list`
is assumed to offer everything.

## tools/call

```json
{"jsonrpc": "2.0", "id": 3, "method": "tools/call",
 "params": {"name": "get_me", "arguments": {}}}
```

Return the tool's JSON in `structuredContent`, and the same JSON as text
for other MCP clients. Sheprd reads `structuredContent` first, else parses
the first text `content` entry as JSON.

```json
{"jsonrpc": "2.0", "id": 3, "result": {
  "content": [{"type": "text", "text": "{\"user\": {...}}"}],
  "structuredContent": {"user": {"email": "dev@example.com"}},
  "isError": false}}
```

A tool failure (bad arguments, unknown pull request) is a result with
`"isError": true` and the message in `content[0].text`; Sheprd shows its
first 240 characters. An unknown tool or method is a JSON-RPC `error`
(`-32602`, `-32601`). When a multi-organization account must pick one,
answer an error whose message or `data.code` is `tenant_required`, and
Sheprd asks for a tenant.

All argument names below are exact. Unknown arguments must be ignored.

## Pull request arguments

`get_merge_request`, `list_merge_request_comments`, `trigger_code_review`,
and `list_code_reviews` (when narrowed) identify a pull request with:

| Argument | Type | Meaning |
| --- | --- | --- |
| `name` | string | `owner/repo`, or `group/subgroup/repo` on GitLab |
| `remote` | string | `github` or `gitlab` |
| `defaultBranch` | string | Usually `main` |
| `prNumber` | integer | The pull or merge request number |
| `remoteUrl` | string, optional | `https://host` for GitHub Enterprise or self-managed GitLab |

## Findings

`get_merge_request`, `list_merge_request_comments`,
`search_review_comments` and `list_analytics_findings` return findings.
Each is an object; the first name listed is preferred.

| Field | Accepted names | Notes |
| --- | --- | --- |
| id | `id`, `commentId`, `findingId` | Stable; deduplicates across calls |
| title | `title`, `summary`, `headline` | Else the body's first line |
| body | `body`, `content`, `description`, `comment`, `message` | Markdown |
| severity | `severity`, `priority`, `level` | `P0`/`critical`, `P1`/`high`, `P2`/`medium`/`low`; else Info |
| security | `isSecurity: true`, `security: true`, or `category` containing `security` | Unranked security findings count as P1 |
| status | `addressed: true`, or `status`/`state` of `addressed`, `resolved`, `fixed` | Else open |
| file | `filePath`, `file_path`, `path`, `file` | |
| lines | `lineStart`/`line`/`startLine`, `lineEnd`/`endLine` | |
| rule | `cwe`, `ruleId`, `rule`, `ruleName` | Shown as a tag |
| fix | `suggestedCode`, `suggested_code`, `suggestion` | Code only, no fences |
| link | `url`, `htmlUrl`, `webUrl`, `commentUrl` | `https://` only |
| repository, pr | `repository`/`repositoryName`, `prNumber` | Defaults to the asked pull request |
| time | `createdAt` | RFC 3339 |

Text is stripped of control and bidirectional-override characters; titles
are cut at 240 characters, bodies and code at 2,048. A finding with
`isGreptileComment: false` is dropped.

```json
{"id": "acme/app#7-1", "severity": "P0", "isSecurity": true, "cwe": "CWE-89",
 "title": "SQL built from request input",
 "body": "`name` is interpolated into the query. Use a bound parameter.",
 "filePath": "src/db.rs", "lineStart": 42, "lineEnd": 44,
 "suggestedCode": "query(\"SELECT * FROM users WHERE name = ?\", [name])",
 "addressed": false, "repository": "acme/app", "prNumber": 7,
 "url": "https://github.com/acme/app/pull/7", "createdAt": "2026-01-01T00:00:00Z"}
```

## Tier 0: get_me

Arguments: none. Sheprd validates a token with it and shows the account.

```json
{"user": {"email": "dev@example.com", "name": "Dev"},
 "organizations": [{"id": "org_1", "handle": "acme", "name": "Acme", "role": "admin"}]}
```

`user` may be `principal` or the top level; `name` may be `login` or
`username`; `organizations` may be `orgs`.

## Tier 1: get_merge_request

Arguments: the pull request arguments, plus `greptileGenerated: true`
(only the reviewer's own comments) and `addressed: false` when Sheprd wants
open findings only.

```json
{"mergeRequest": {
  "title": "Add user search", "state": "open",
  "url": "https://github.com/acme/app/pull/7",
  "reviewAnalysis": {"status": "completed", "confidenceScore": 3,
                     "unaddressedCount": 2, "addressedCount": 1},
  "comments": [ /* findings */ ]}}
```

`mergeRequest` may be `pullRequest` or the top level. `reviewAnalysis` may
sit beside it. `confidenceScore` is 0 to 5 (5 is ready to merge). When
`comments` is empty but `unaddressedCount` is not, Sheprd calls
`list_merge_request_comments`. Unknown pull request: `isError`.

## Tier 1: list_merge_request_comments

Arguments: the pull request arguments, `limit` (1 to 50), and optional
`addressed` (boolean filter).

```json
{"comments": [ /* findings */ ]}
```

`comments` may be `items`, `results`, or a bare array.

## Tier 2: trigger_code_review

Arguments: the pull request arguments. Queue the review and return at
once; never review inside the call.

```json
{"reviewId": "rev_9f2c", "status": "queued", "message": "Queued review for acme/app#7"}
```

`reviewId` (or `review_id`, `id`) is required for Sheprd to follow the run.
The fields may sit under `review` or `data`.

## Tier 2: list_code_reviews

Arguments: `limit` (1 to 50), and the pull request arguments when narrowed
to one pull request.

```json
{"reviews": [{"id": "rev_9f2c", "repository": "acme/app", "prNumber": 7,
              "status": "completed", "summary": "3 findings, 1 security",
              "confidenceScore": 3, "createdAt": "2026-01-01T00:00:00Z"}]}
```

`reviews` may be `codeReviews`, `data`, or a bare array. Newest first.
Use the statuses `queued`, `running`, `completed`, `failed`.

## Tier 2: get_code_review

Arguments: `reviewId` (string).

```json
{"review": {"id": "rev_9f2c", "status": "running", "repository": "acme/app", "prNumber": 7}}
```

`review` may be `codeReview`, `data`, or the top level; `id` is required.
Unknown id: `isError`.

## Tier 3: list_analytics_findings

All arguments optional; Sheprd omits empty arrays and sends the two times
only together.

| Argument | Type |
| --- | --- |
| `security` | boolean: only security findings, or only others |
| `statuses` | `["open"]`, `["addressed"]` |
| `severities` | `["P0", "P1", "P2"]` |
| `repositoryNames` | `["acme/app"]` |
| `authorLogins` | `["octocat"]` |
| `search` | string |
| `startTime`, `endTime` | RFC 3339 |

```json
{"findings": [ /* findings */ ],
 "summary": {"total": 3, "open": 2, "securityOpen": 1}}
```

`findings` may be `items`, `results`, or a bare array; `summary` may be
`totals`. When Sheprd asks with `security: true`, every finding returned is
shown as a security finding.

## Optional tools

- `list_repositories`, no arguments: `{"repositories": [{"name": "acme/app",
  "remote": "github", "defaultBranch": "main"}]}` (or `items`, or an array).
- `search_review_comments` (or Greptile's `search_greptile_comments`):
  `query` (string), `includeAddressed` (boolean), `limit` (1 to 50);
  returns `{"comments": [ /* findings */ ]}`.
