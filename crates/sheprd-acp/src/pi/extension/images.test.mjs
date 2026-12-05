import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("./images.js", import.meta.url), "utf8");
const { default: setup } = await import(`data:text/javascript,${encodeURIComponent(source)}`);

const limits = { high: 100, low: 60 };

function loaded() {
  const handlers = new Map();
  const notes = [];
  setup({ on: (name, handler) => handlers.set(name, handler) }, limits);
  const ctx = { hasUI: true, ui: { notify: (text, kind) => notes.push([text, kind]) } };
  const request = (messages) => handlers.get("context")({ type: "context", messages }, ctx);
  return { request, notes };
}

const picture = (size) => ({ type: "image", data: "A".repeat(size), mimeType: "image/png" });
const read = (id, size) => ({
  role: "toolResult",
  toolCallId: id,
  toolName: "read",
  content: [{ type: "text", text: "Read image file [image/png]" }, picture(size)],
});
const call = (id) => ({ role: "assistant", content: [{ type: "toolCall", id, name: "read", arguments: {} }] });

/** A conversation that read a 30-byte picture per call, `count` times. */
function conversation(count) {
  const messages = [{ role: "user", content: "Record the screencast" }];
  for (let index = 1; index <= count; index += 1) messages.push(call(`c${index}`), read(`c${index}`, 30));
  messages.push({ role: "assistant", content: [{ type: "text", text: "Next" }] });
  return messages;
}

const pictures = (messages) =>
  messages.flatMap((message) =>
    Array.isArray(message.content) ? message.content.filter((block) => block.type === "image") : [],
  ).length;

test("pictures under the limit go to the model as they are", () => {
  const { request, notes } = loaded();
  assert.equal(request(conversation(3)), undefined);
  assert.deepEqual(notes, []);
});

test("past the limit the oldest pictures are left out down to the low mark", () => {
  const { request, notes } = loaded();
  const messages = conversation(4);
  const { messages: kept } = request(messages);
  // 120 bytes is past 100: c1 and c2 go, leaving 60, the low mark.
  assert.equal(pictures(kept), 2);
  assert.match(kept[2].content[1].text, /left this older picture out/);
  assert.equal(kept[2].content[0].text, "Read image file [image/png]");
  assert.equal(kept[6], messages[6], "kept messages are the same");
  assert.equal(pictures(messages), 4, "the session keeps every picture");
  assert.equal(notes.length, 1);
  assert.match(notes[0][0], /2 older pictures/);
});

test("pictures left out stay out so the prefix stays the same", () => {
  const { request, notes } = loaded();
  request(conversation(4));
  const { messages: kept } = request(conversation(5));
  // c1 and c2 stay out; c3, c4 and c5 come to 90, under the limit.
  assert.equal(pictures(kept), 3);
  assert.equal(notes.length, 1, "no new note without new pictures left out");
});

test("pictures the model has not answered yet stay", () => {
  const { request } = loaded();
  const messages = [{ role: "user", content: "Look" }, call("c1"), read("c1", 30), call("c2"), read("c2", 200)];
  const { messages: kept } = request(messages);
  assert.equal(pictures(kept), 1);
  assert.equal(kept[4], messages[4], "its call is not answered yet");
});

test("the person's pictures go after the tools' ones, and their notes say so", () => {
  const sent = (size) => ({ role: "user", timestamp: 1, content: [{ type: "text", text: "Look" }, picture(size)] });
  const later = [call("c1"), read("c1", 30), call("c2"), read("c2", 30), { role: "assistant", content: [] }];
  {
    const { request } = loaded();
    const messages = [sent(50), ...later];
    const { messages: kept } = request(messages);
    assert.equal(kept[0], messages[0], "the tools' pictures were enough");
    assert.equal(pictures(kept), 1);
  }
  const { request } = loaded();
  const { messages: kept } = request([sent(90), ...later]);
  assert.equal(pictures(kept), 0);
  assert.match(kept[0].content[1].text, /the person sent/);
  assert.equal(kept[0].content[0].text, "Look");
});

test("a second argument that is not limits keeps the defaults", () => {
  const handlers = new Map();
  setup({ on: (name, handler) => handlers.set(name, handler) }, { something: "else" });
  const result = handlers.get("context")({ type: "context", messages: conversation(4) }, { hasUI: false });
  assert.equal(result, undefined, "120 bytes is far under 16 MB");
});
