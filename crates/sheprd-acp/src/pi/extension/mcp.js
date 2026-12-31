// Sheprd's chats load this into pi (`pi --mode rpc --extension`) whenever the
// chat has stdio MCP servers (`--mcp-server`, `sheprd-thread`, `sheprd-rail`,
// `sheprd-gateway`, or app/plugin servers such as Simple's `plugin-forum`).
//
// On modern pi (`pi.registerMcpServer`), each server is registered natively
// with `exposure: "direct"` so its tools are declared to the model right away,
// matching Claude and Codex. On older pi or pi-family binaries without
// `registerMcpServer` (or when a server carries literal env/arg values that
// pi's config loader would interpret as `!cmd`, `${VAR}`, or `~`), it falls
// back to a lightweight stdio MCP client that registers each tool via
// `pi.registerTool`.

import { spawn as defaultSpawn } from "node:child_process";
import { createInterface } from "node:readline";

const ENV_VAR = "SHEPRD_PI_MCP_SERVERS";
const PROTOCOL_VERSION = "2024-11-05";
const DEFAULT_START_MS = 10_000;
const DEFAULT_CALL_MS = 10 * 60 * 1000;
const MAX_LIST_PAGES = 20;
const MAX_STDERR_CHARS = 1024;

function sanitize(text) {
  return String(text).replace(/[^a-zA-Z0-9_]/g, "_");
}

function isHomeExpanded(value) {
  return value === "~" || value.startsWith("~/") || value.startsWith("~\\");
}

/**
 * pi's built-in MCP transport runs `expandHome` on `command`/`args` and
 * `resolveConfigValueOrThrow` (`!cmd` / `${VAR}`) on `env` values. Servers
 * passed via `--mcp-server` carry literal values, so fall back to direct
 * `spawn` whenever pi's resolver would alter or execute them.
 */
function needsLiteralSpawn(server) {
  if (isHomeExpanded(server.command)) return true;
  if (server.args.some(isHomeExpanded)) return true;
  for (const value of Object.values(server.env)) {
    if (value.startsWith("!") || value.includes("${")) return true;
  }
  return false;
}

function parseServers(raw) {
  if (!Array.isArray(raw)) return [];
  const valid = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== "object") continue;
    if (typeof entry.name !== "string" || entry.name.length === 0) continue;
    if (typeof entry.command !== "string" || entry.command.length === 0) continue;
    const args = Array.isArray(entry.args)
      ? entry.args.filter((arg) => typeof arg === "string")
      : [];
    const env = {};
    if (entry.env && typeof entry.env === "object" && !Array.isArray(entry.env)) {
      for (const [key, value] of Object.entries(entry.env)) {
        if (typeof value === "string") env[key] = value;
      }
    }
    valid.push({ name: entry.name, command: entry.command, args, env });
  }
  return valid;
}

function readEnvServers() {
  const text = process.env[ENV_VAR];
  delete process.env[ENV_VAR];
  if (!text) return [];
  try {
    return parseServers(JSON.parse(text));
  } catch {
    return [];
  }
}

function mapContent(result) {
  const items = Array.isArray(result?.content) ? result.content : [];
  const content = [];
  for (const item of items) {
    if (!item || typeof item !== "object") continue;
    if (item.type === "text") {
      content.push({ type: "text", text: String(item.text ?? "") });
    } else if (item.type === "image" && typeof item.data === "string") {
      content.push({
        type: "image",
        data: item.data,
        mimeType: typeof item.mimeType === "string" ? item.mimeType : "image/png",
      });
    } else if (item.type === "resource" && typeof item.resource?.text === "string") {
      content.push({ type: "text", text: item.resource.text });
    }
  }
  if (content.length === 0) {
    content.push({ type: "text", text: "" });
  }
  return content;
}

function errorTextFrom(result, fallback) {
  const parts = mapContent(result)
    .filter((block) => block.type === "text" && block.text.length > 0)
    .map((block) => block.text);
  return parts.length > 0 ? parts.join("\n") : fallback;
}

class StdioMcpClient {
  constructor(server, spawnFn, timeouts, { onToolsChanged } = {}) {
    this.server = server;
    this.spawnFn = spawnFn;
    this.startMs = timeouts.startMs;
    this.callMs = timeouts.callMs;
    this.onToolsChanged = typeof onToolsChanged === "function" ? onToolsChanged : null;
    this.child = null;
    this.rl = null;
    this.nextId = 1;
    this.pending = new Map();
    this.stderr = "";
    this.closed = false;
    this.connecting = null;
  }

  isAlive() {
    return this.child !== null && this.child.exitCode === null && !this.child.killed;
  }

  async connect() {
    if (this.closed) throw new Error(`MCP server "${this.server.name}" is closed`);
    if (this.isAlive() && !this.connecting) return;
    if (this.connecting) return this.connecting;

    this.connecting = this.#open();
    try {
      await this.connecting;
    } finally {
      this.connecting = null;
    }
  }

  async #open() {
    this.#cleanupChild();
    this.stderr = "";
    const env = { ...process.env, ...this.server.env };
    const child = this.spawnFn(this.server.command, this.server.args, {
      env,
      stdio: ["pipe", "pipe", "pipe"],
    });
    this.child = child;

    if (child.stderr) {
      child.stderr.setEncoding("utf8");
      child.stderr.on("data", (chunk) => {
        this.stderr = (this.stderr + chunk).slice(-MAX_STDERR_CHARS);
      });
    }

    const onEnd = (reason) => {
      if (this.child !== child) return;
      this.child = null;
      if (this.rl) {
        this.rl.close();
        this.rl = null;
      }
      const tail = this.stderr.trim();
      const message = tail ? `${reason}: ${tail}` : reason;
      this.#rejectAll(new Error(message));
    };

    child.once("error", (err) => onEnd(`MCP server "${this.server.name}" failed: ${err.message}`));
    child.once("exit", (code, signal) => {
      const how = signal ? `signal ${signal}` : `code ${code ?? "unknown"}`;
      onEnd(`MCP server "${this.server.name}" exited (${how})`);
    });

    if (child.stdin) {
      child.stdin.on("error", () => {
        // Handled by exit/error listeners on the child.
      });
    }

    this.rl = createInterface({ input: child.stdout, crlfDelay: Infinity });
    this.rl.on("line", (line) => this.#onLine(line));

    await this.request(
      "initialize",
      {
        protocolVersion: PROTOCOL_VERSION,
        capabilities: {},
        clientInfo: { name: "sheprd-pi-mcp", version: "1.0.0" },
      },
      { timeoutMs: this.startMs },
    );
    this.notify("notifications/initialized", {});
  }

  #onLine(line) {
    const trimmed = line.trim();
    if (!trimmed) return;
    let msg;
    try {
      msg = JSON.parse(trimmed);
    } catch {
      return;
    }
    if (msg === null || typeof msg !== "object") return;
    if (msg.id === undefined) {
      if (msg.method === "notifications/tools/list_changed") {
        this.onToolsChanged?.();
      }
      return;
    }
    const waiting = this.pending.get(msg.id);
    if (!waiting) return;
    this.pending.delete(msg.id);
    waiting.done();
    if (msg.error) {
      const detail = typeof msg.error.message === "string" ? msg.error.message : JSON.stringify(msg.error);
      waiting.reject(new Error(detail));
    } else {
      waiting.resolve(msg.result);
    }
  }

  #rejectAll(error) {
    for (const waiting of this.pending.values()) {
      waiting.done();
      waiting.reject(error);
    }
    this.pending.clear();
  }

  notify(method, params) {
    if (!this.child?.stdin?.writable) return;
    const payload = JSON.stringify({ jsonrpc: "2.0", method, params }) + "\n";
    try {
      this.child.stdin.write(payload);
    } catch {
      // Ignore broken-pipe writes during shutdown or crash.
    }
  }

  #cancelRequest(id, method, reason) {
    // MCP 2024-11-05 forbids cancelling the initialize request.
    if (method === "initialize") return;
    this.notify("notifications/cancelled", { requestId: id, reason });
  }

  request(method, params, { timeoutMs, signal } = {}) {
    if (!this.child?.stdin?.writable) {
      return Promise.reject(new Error(`MCP server "${this.server.name}" is not running`));
    }
    if (signal?.aborted) {
      return Promise.reject(new Error("aborted"));
    }
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      let timer = null;
      const onAbort = () => {
        if (!this.pending.delete(id)) return;
        done();
        const reason =
          typeof signal.reason === "string" && signal.reason.length > 0
            ? signal.reason
            : signal.reason instanceof Error && signal.reason.message.length > 0
              ? signal.reason.message
              : "cancelled";
        this.#cancelRequest(id, method, reason);
        reject(new Error("aborted"));
      };
      const done = () => {
        if (timer) clearTimeout(timer);
        if (signal) signal.removeEventListener("abort", onAbort);
      };
      if (timeoutMs > 0) {
        timer = setTimeout(() => {
          if (!this.pending.delete(id)) return;
          done();
          this.#cancelRequest(id, method, "timed out");
          reject(new Error(`MCP request "${method}" on "${this.server.name}" timed out`));
        }, timeoutMs);
        timer.unref?.();
      }
      if (signal) signal.addEventListener("abort", onAbort, { once: true });
      this.pending.set(id, { resolve, reject, done });
      const payload = JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n";
      this.child.stdin.write(payload, (err) => {
        if (!err) return;
        const waiting = this.pending.get(id);
        if (!waiting) return;
        this.pending.delete(id);
        waiting.done();
        waiting.reject(err);
      });
    });
  }

  async listTools() {
    await this.connect();
    const tools = [];
    let cursor;
    for (let page = 0; page < MAX_LIST_PAGES; page += 1) {
      const params = cursor ? { cursor } : {};
      const result = await this.request("tools/list", params, { timeoutMs: this.startMs });
      if (Array.isArray(result?.tools)) {
        for (const tool of result.tools) {
          if (tool && typeof tool.name === "string" && tool.name.length > 0) {
            tools.push(tool);
          }
        }
      }
      if (typeof result?.nextCursor !== "string" || result.nextCursor.length === 0) break;
      cursor = result.nextCursor;
    }
    return tools;
  }

  async callTool(toolName, args, signal) {
    if (!this.isAlive()) {
      await this.connect();
    }
    return this.request(
      "tools/call",
      { name: toolName, arguments: args && typeof args === "object" ? args : {} },
      { timeoutMs: this.callMs, signal },
    );
  }

  #cleanupChild() {
    const child = this.child;
    this.child = null;
    if (this.rl) {
      this.rl.close();
      this.rl = null;
    }
    if (!child) return;
    try {
      child.stdin?.end();
    } catch {
      // Ignore already-closed pipes.
    }
    if (child.exitCode === null && !child.killed) {
      try {
        child.kill("SIGTERM");
      } catch {
        // Ignore already-exited processes.
      }
      const killTimer = setTimeout(() => {
        if (child.exitCode === null) {
          try {
            child.kill("SIGKILL");
          } catch {
            // Ignore.
          }
        }
      }, 1000);
      killTimer.unref?.();
    }
  }

  close() {
    this.closed = true;
    this.#rejectAll(new Error(`MCP server "${this.server.name}" closed`));
    this.#cleanupChild();
  }
}

function uniqueToolName(used, serverName, toolName) {
  const base = `mcp__${sanitize(serverName)}__${sanitize(toolName)}`;
  if (!used.has(base)) {
    used.add(base);
    return base;
  }
  for (let suffix = 2; ; suffix += 1) {
    const candidate = `${base}_${suffix}`;
    if (!used.has(candidate)) {
      used.add(candidate);
      return candidate;
    }
  }
}

export default async function sheprdMcp(pi, options) {
  const servers =
    options && Array.isArray(options.servers)
      ? parseServers(options.servers)
      : readEnvServers();
  if (servers.length === 0) return;

  const hasNative = typeof pi?.registerMcpServer === "function";
  const fallback = [];

  for (const server of servers) {
    if (hasNative && !needsLiteralSpawn(server)) {
      const config = {
        type: "stdio",
        command: server.command,
        args: server.args,
        exposure: "direct",
      };
      if (Object.keys(server.env).length > 0) {
        config.env = server.env;
      }
      try {
        pi.registerMcpServer(server.name, config);
        continue;
      } catch {
        // Fall through to stdio registerTool bridge.
      }
    }
    fallback.push(server);
  }

  if (fallback.length === 0 || typeof pi?.registerTool !== "function") return;

  const spawnFn = typeof options?.spawn === "function" ? options.spawn : defaultSpawn;
  const timeouts = {
    startMs: typeof options?.timeouts?.startMs === "number" ? options.timeouts.startMs : DEFAULT_START_MS,
    callMs: typeof options?.timeouts?.callMs === "number" ? options.timeouts.callMs : DEFAULT_CALL_MS,
  };

  const clients = [];
  const usedNames = new Set();
  const pendingNotices = [];
  let sessionCtx = null;

  const notifyUi = (message) => {
    if (!sessionCtx?.hasUI || typeof sessionCtx.ui?.notify !== "function") {
      if (pendingNotices.length < 20) pendingNotices.push(message);
      return;
    }
    try {
      sessionCtx.ui.notify(message, "warning");
    } catch {
      // A note the client cannot show changes nothing.
    }
  };

  const reportError = (serverName, error) => {
    const detail = error instanceof Error ? error.message : String(error);
    const message = `MCP server "${serverName}" failed: ${detail}`;
    if (typeof options?.onError === "function") {
      options.onError(serverName, detail);
    } else {
      try {
        process.stderr.write(`[sheprd-mcp] ${message}\n`);
      } catch {
        // Ignore broken stderr pipe.
      }
    }
    notifyUi(message);
  };

  const closeAll = () => {
    sessionCtx = null;
    pendingNotices.length = 0;
    for (const client of clients) {
      client.close();
    }
    clients.length = 0;
  };

  const onExit = () => closeAll();
  process.once("exit", onExit);
  if (typeof pi.on === "function") {
    pi.on("session_start", (_event, ctx) => {
      sessionCtx = ctx ?? null;
      if (!sessionCtx?.hasUI || typeof sessionCtx.ui?.notify !== "function") return;
      for (const note of pendingNotices.splice(0)) {
        try {
          sessionCtx.ui.notify(note, "warning");
        } catch {
          // Ignore UI notification failure.
        }
      }
    });
    pi.on("session_shutdown", () => {
      process.removeListener("exit", onExit);
      closeAll();
    });
  }

  const syncServerTools = (state, tools, syncActive) => {
    const nextActive = new Set();
    const nextAvailable = new Set();
    const added = [];

    for (const tool of tools) {
      nextAvailable.add(tool.name);
      let name = state.registeredNames.get(tool.name);
      if (!name) {
        name = uniqueToolName(usedNames, state.server.name, tool.name);
        state.registeredNames.set(tool.name, name);
      }
      nextActive.add(name);
      if (!state.activeNames.has(name)) {
        added.push(name);
      }
      const parameters =
        tool.inputSchema && typeof tool.inputSchema === "object"
          ? tool.inputSchema
          : { type: "object", properties: {} };
      pi.registerTool({
        name,
        label: `${state.server.name}/${tool.name}`,
        description: typeof tool.description === "string" ? tool.description : "",
        parameters,
        async execute(_toolCallId, params, signal) {
          if (!state.availableTools.has(tool.name)) {
            throw new Error(`Tool "${state.server.name}/${tool.name}" is no longer available`);
          }
          const result = await state.client.callTool(tool.name, params, signal);
          if (result?.isError) {
            throw new Error(errorTextFrom(result, `${state.server.name}/${tool.name} failed`));
          }
          return {
            content: mapContent(result),
            details: undefined,
          };
        },
      });
    }

    const removed = new Set();
    for (const previous of state.activeNames) {
      if (!nextActive.has(previous)) {
        removed.add(previous);
      }
    }
    state.activeNames = nextActive;
    state.availableTools = nextAvailable;

    if (
      syncActive &&
      (added.length > 0 || removed.size > 0) &&
      typeof pi.getActiveTools === "function" &&
      typeof pi.setActiveTools === "function"
    ) {
      try {
        const current = pi.getActiveTools();
        if (Array.isArray(current)) {
          const next = current.filter((name) => !removed.has(name));
          for (const name of added) {
            if (!next.includes(name)) next.push(name);
          }
          pi.setActiveTools(next);
        }
      } catch (error) {
        reportError(state.server.name, error);
      }
    }
  };

  const scheduleRefresh = async (state) => {
    if (state.client.closed) return;
    if (!state.initialized || state.refreshing) {
      state.pendingRefresh = true;
      return;
    }
    state.refreshing = true;
    try {
      while (!state.client.closed) {
        state.pendingRefresh = false;
        try {
          const tools = await state.client.listTools();
          if (state.client.closed) return;
          syncServerTools(state, tools, true);
        } catch (error) {
          if (!state.client.closed) {
            reportError(state.server.name, error);
          }
        }
        if (!state.pendingRefresh) break;
      }
    } finally {
      state.refreshing = false;
    }
  };

  const results = await Promise.allSettled(
    fallback.map(async (server) => {
      const state = {
        server,
        client: null,
        registeredNames: new Map(),
        activeNames: new Set(),
        availableTools: new Set(),
        refreshing: false,
        pendingRefresh: false,
        initialized: false,
      };
      const client = new StdioMcpClient(server, spawnFn, timeouts, {
        onToolsChanged: () => {
          void scheduleRefresh(state);
        },
      });
      state.client = client;
      clients.push(client);
      try {
        const tools = await client.listTools();
        return { state, tools };
      } catch (error) {
        client.close();
        throw error;
      }
    }),
  );

  for (let index = 0; index < results.length; index += 1) {
    const outcome = results[index];
    if (outcome.status !== "fulfilled") {
      reportError(fallback[index].name, outcome.reason);
      continue;
    }
    const { state, tools } = outcome.value;
    syncServerTools(state, tools, false);
    state.initialized = true;
    if (state.pendingRefresh) {
      void scheduleRefresh(state);
    }
  }
}
