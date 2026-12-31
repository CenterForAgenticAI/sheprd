import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("./mcp.js", import.meta.url), "utf8");
const { default: setup } = await import(`data:text/javascript,${encodeURIComponent(source)}`);

// A minimal stdio MCP server run under `node -e` for end-to-end fallback tests.
const MOCK_SERVER = `
const readline = require("node:readline");
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const send = (msg) => process.stdout.write(JSON.stringify(msg) + "\\n");
rl.on("line", (line) => {
  if (!line.trim()) return;
  const req = JSON.parse(line);
  if (req.method === "initialize") {
    send({ jsonrpc: "2.0", id: req.id, result: { protocolVersion: "2024-11-05", capabilities: { tools: {} }, serverInfo: { name: "mock", version: "1.0" } } });
  } else if (req.method === "tools/list") {
    send({
      jsonrpc: "2.0",
      id: req.id,
      result: {
        tools: [
          {
            name: "post",
            description: "Post a note",
            inputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] },
          },
          { name: "fail", description: "Always fails" },
          { name: "env", description: "Echoes literal env" },
          { name: "crash", description: "Exits immediately" },
        ],
      },
    });
  } else if (req.method === "tools/call") {
    const name = req.params?.name;
    if (name === "post") {
      send({
        jsonrpc: "2.0",
        id: req.id,
        result: {
          content: [
            { type: "text", text: "posted:" + (req.params?.arguments?.text ?? "") },
            { type: "image", data: "QUJD", mimeType: "image/png" },
          ],
        },
      });
    } else if (name === "fail") {
      send({
        jsonrpc: "2.0",
        id: req.id,
        result: { isError: true, content: [{ type: "text", text: "bad post" }] },
      });
    } else if (name === "env") {
      send({
        jsonrpc: "2.0",
        id: req.id,
        result: { content: [{ type: "text", text: process.env.LITERAL_VAL ?? "" }] },
      });
    } else if (name === "crash") {
      process.exit(1);
    }
  }
});
`;

function mockServer(name, env = {}) {
  return { name, command: process.execPath, args: ["-e", MOCK_SERVER], env };
}

test("registers stdio servers natively with direct exposure and clears env", async () => {
  const registered = [];
  process.env.SHEPRD_PI_MCP_SERVERS = JSON.stringify([
    {
      name: "plugin-forum",
      command: "/bin/moonframe",
      args: ["mcp", "plugin", "--mod", "forum"],
      env: { TOKEN: "abc" },
    },
    {
      name: "sheprd-thread",
      command: "/bin/sheprd-acp",
      args: ["thread-mcp", "--thread", "t1"],
    },
  ]);

  await setup({
    registerMcpServer(name, config) {
      registered.push({ name, config });
    },
    registerTool() {
      throw new Error("should not fall back when registerMcpServer succeeds");
    },
  });

  assert.equal(process.env.SHEPRD_PI_MCP_SERVERS, undefined, "env var is removed on load");
  assert.deepEqual(registered, [
    {
      name: "plugin-forum",
      config: {
        type: "stdio",
        command: "/bin/moonframe",
        args: ["mcp", "plugin", "--mod", "forum"],
        env: { TOKEN: "abc" },
        exposure: "direct",
      },
    },
    {
      name: "sheprd-thread",
      config: {
        type: "stdio",
        command: "/bin/sheprd-acp",
        args: ["thread-mcp", "--thread", "t1"],
        exposure: "direct",
      },
    },
  ]);
});

test("falls back to registerTool stdio bridge when registerMcpServer is absent", async () => {
  const tools = new Map();
  const handlers = new Map();
  const pi = {
    registerTool(def) {
      tools.set(def.name, def);
    },
    on(event, handler) {
      handlers.set(event, handler);
    },
  };

  await setup(pi, { servers: [mockServer("plugin-forum")] });
  try {
    assert.ok(tools.has("mcp__plugin_forum__post"), "sanitized tool name");
    const post = tools.get("mcp__plugin_forum__post");
    assert.equal(post.label, "plugin-forum/post");
    assert.equal(post.description, "Post a note");

    const res = await post.execute("c1", { text: "hello" });
    assert.deepEqual(res.content, [
      { type: "text", text: "posted:hello" },
      { type: "image", data: "QUJD", mimeType: "image/png" },
    ]);

    const fail = tools.get("mcp__plugin_forum__fail");
    await assert.rejects(() => fail.execute("c2", {}), /bad post/);

    // Crash the server, then verify automatic reconnect on the next tool call.
    const crash = tools.get("mcp__plugin_forum__crash");
    await assert.rejects(() => crash.execute("c3", {}), /exited/);
    const afterCrash = await post.execute("c4", { text: "recovered" });
    assert.equal(afterCrash.content[0].text, "posted:recovered");
  } finally {
    handlers.get("session_shutdown")?.();
  }
});

test("falls back to literal spawn when env contains !cmd or ${VAR}", async () => {
  const registered = [];
  const tools = new Map();
  const handlers = new Map();
  const literal = "!echo pwned ${HOME}";
  const pi = {
    registerMcpServer(name, config) {
      registered.push({ name, config });
    },
    registerTool(def) {
      tools.set(def.name, def);
    },
    on(event, handler) {
      handlers.set(event, handler);
    },
  };

  await setup(pi, {
    servers: [
      { name: "plain", command: "/bin/plain", args: [] },
      mockServer("secret-env", { LITERAL_VAL: literal }),
    ],
  });
  try {
    assert.equal(registered.length, 1);
    assert.equal(registered[0].name, "plain");
    const envTool = tools.get("mcp__secret_env__env");
    assert.ok(envTool, "literal-env server registered via fallback");
    const res = await envTool.execute("c1", {});
    assert.equal(res.content[0].text, literal, "value passed verbatim without expansion");
  } finally {
    handlers.get("session_shutdown")?.();
  }
});

test("a broken fallback server does not prevent healthy servers from loading", async () => {
  const tools = new Map();
  const handlers = new Map();
  const pi = {
    registerTool(def) {
      tools.set(def.name, def);
    },
    on(event, handler) {
      handlers.set(event, handler);
    },
  };

  await setup(pi, {
    servers: [
      { name: "broken", command: "/nonexistent-binary-sheprd-test", args: [] },
      mockServer("healthy"),
    ],
    timeouts: { startMs: 2000, callMs: 2000 },
  });
  try {
    assert.ok(tools.has("mcp__healthy__post"));
    assert.ok(!tools.has("mcp__broken__post"));
  } finally {
    handlers.get("session_shutdown")?.();
  }
});
