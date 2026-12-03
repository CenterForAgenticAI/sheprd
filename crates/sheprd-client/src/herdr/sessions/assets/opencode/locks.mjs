import { spawnSync } from "node:child_process";
import { isAbsolute } from "node:path";

function resolveBinary(env) {
  const override = env.SHEPRD_BINARY;
  return override && isAbsolute(override) ? override : "sheprd";
}

function insideSheprd(env) {
  return Boolean(env.HERDR_PANE_ID || env.HC_TERMINAL_ID);
}

// OpenCode V2 plugin for automatic Sheprd file locks and turn-end release.
export default async function SheprdFileLocks({ directory } = {}) {
  return {
    "tool.execute.before": async (input, output) => {
      const env = process.env;
      if (!insideSheprd(env)) return;
      const toolName = input?.tool ?? input?.name ?? "";
      const payload = JSON.stringify({
        tool_name: toolName,
        tool_input: output?.args ?? input?.args ?? {},
        cwd: directory ?? process.cwd(),
      });
      const result = spawnSync(resolveBinary(env), ["lock", "hook", "pre-tool-use"], {
        env,
        input: payload,
        encoding: "utf8",
        windowsHide: true,
      });
      if (result.error) return; // fail-open if sheprd is not on PATH
      if (result.status === 2) {
        const message = (result.stderr || result.stdout || "").trim();
        // Fail-open if an older `sheprd` binary on PATH predates `sheprd lock`.
        if (!message || message.startsWith("Unknown option:") || message.startsWith("Usage:")) {
          return;
        }
        throw new Error(message);
      }
    },
    event: async ({ event }) => {
      const env = process.env;
      if (!insideSheprd(env)) return;
      if (event?.type === "session.idle" || event?.type === "session.deleted") {
        spawnSync(resolveBinary(env), ["lock", "hook", "release-turn"], {
          env,
          stdio: "ignore",
          windowsHide: true,
        });
      }
    },
  };
}
