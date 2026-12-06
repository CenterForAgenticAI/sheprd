// Sheprd's chats load this into pi (`pi --mode rpc --extension`). It keeps
// old pictures, such as screenshots a tool read long ago, out of the model's
// requests once they add up to more than a provider takes in one request
// body (Anthropic refuses 32 MB with `413 request_too_large`). pi's
// compaction counts tokens, and a picture of a few hundred kilobytes counts
// as a thousand or so, so the body can outgrow the provider long before the
// context window fills.
//
// Only requests change: the session keeps every picture. Once the pictures
// pass `high` bytes, the oldest are left out until they are under `low`, and
// stay out, so requests keep the same prefix, and the provider's cache, until
// the pictures pass `high` again. Pictures tools returned go first, then
// those the person sent. Pictures the model has not answered yet are never
// left out.

const MB = 1024 * 1024;
const LIMITS = { high: 16 * MB, low: 8 * MB };

const LEFT_OUT = {
  toolResult:
    "[Sheprd left this older picture out of the request to stay under the model provider's request size limit. Run the tool again if you need to see it.]",
  user: "[Sheprd left this older picture the person sent out of the request to stay under the model provider's request size limit. Ask them to send it again if you need to see it.]",
};

/** What names a picture across requests, or `undefined` for one never left out. */
function key(message, index) {
  if (message.role === "toolResult" && message.toolCallId) return `tool:${message.toolCallId}#${index}`;
  if (message.role === "user" && message.timestamp !== undefined) return `user:${message.timestamp}#${index}`;
  return undefined;
}

const pictureAt = (message, index) => {
  const block = message.content[index];
  return block?.type === "image" && typeof block.data === "string";
};

export default function sheprdImages(pi, options) {
  const limits = typeof options?.high === "number" && typeof options?.low === "number" ? options : LIMITS;
  // The pictures left out, by `key`.
  const left = new Set();
  pi.on("context", (event, ctx) => {
    const messages = event.messages;
    let answered = -1;
    messages.forEach((message, index) => {
      if (message?.role === "assistant") answered = index;
    });
    const candidates = { toolResult: [], user: [] };
    let total = 0;
    messages.forEach((message, at) => {
      if (!Array.isArray(message?.content)) return;
      message.content.forEach((block, index) => {
        if (!pictureAt(message, index)) return;
        const name = key(message, index);
        if (name !== undefined && left.has(name)) return;
        total += block.data.length;
        if (name !== undefined && at < answered) candidates[message.role].push({ name, size: block.data.length });
      });
    });
    let added = 0;
    if (total > limits.high) {
      for (const candidate of [...candidates.toolResult, ...candidates.user]) {
        if (total <= limits.low) break;
        left.add(candidate.name);
        total -= candidate.size;
        added += 1;
      }
    }
    let changed = false;
    const kept = messages.map((message) => {
      if (!Array.isArray(message?.content)) return message;
      const out = (index) => pictureAt(message, index) && left.has(key(message, index));
      if (!message.content.some((_, index) => out(index))) return message;
      changed = true;
      const text = LEFT_OUT[message.role];
      return { ...message, content: message.content.map((block, index) => (out(index) ? { type: "text", text } : block)) };
    });
    if (added > 0 && ctx?.hasUI) {
      const pictures = added === 1 ? "an older picture" : `${added} older pictures`;
      try {
        ctx.ui.notify(`Sheprd left ${pictures} out of the model's requests to stay under the provider's size limit.`, "info");
      } catch {
        // A note the client cannot show changes nothing.
      }
    }
    return changed ? { messages: kept } : undefined;
  });
}
