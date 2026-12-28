// Checks how the share viewer's tool activity pane reads and gathers calls.
// The command cases match crates/sheprd-gpui/src/chat/tool_pane/command/tests.rs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const window = {};
vm.runInNewContext(
  readFileSync(new URL("../crates/sheprd-relay/src/viewer/assets/tools.js", import.meta.url), "utf8"),
  { window },
);
const { describe, groupsOf, program, splitCd, standing, tallyOf, turnsOf } = window.SheprdTools;
const plain = (value) => JSON.parse(JSON.stringify(value));

const labels = { read: "Read", execute: "Run", other: "Tool" };
let nextId = 0;
const entry = (type, kind = {}) => ({ id: (nextId += 1), kind: { type, ...kind } });
const call = (title, status = "completed", kind = "execute") => entry("tool", { title, status, kind });

test("a command is named by its program", () => {
  for (const [title, name] of [
    ["git status --short", "git"],
    ["`bun run typecheck`", "bun"],
    ["$ cargo test -p sheprd-gpui", "cargo"],
    ["/usr/bin/rg -n busy", "rg"],
    ["RUST_LOG=debug sudo cargo run", "cargo"],
    ["env A=1 B=2 ./scripts/check.sh", "check.sh"],
    ["cd /Users/me/worktrees/ms-hub && bun test shares", "bun"],
    ["cd a; cd b && git log", "git"],
    ["sudo -E -u root -- make install", "make"],
    ["env -u HOME -C /tmp A=1 cargo run", "cargo"],
    ["time -f %e bun test", "bun"],
    ["nohup sudo -u me git fetch", "git"],
    ["FOO='a b' BAR=c\\ d git log", "git"],
    ["`cargo test \\` (+1 more line)", "cargo"],
  ]) assert.equal(program(title), name, title);
});

test("an unclear program names none", () => {
  for (const title of [
    "for i in $(seq 1 45); do echo $i; done", "(cd x && make)", "", "env -S 'cargo test'",
    "sudo -u", "sudo", 'FOO="unclosed cargo test', '"my tool" --flag',
  ]) assert.equal(program(title), null, title);
});

test("a leading cd reads as the folder and what runs there", () => {
  for (const [title, folder, command] of [
    ["`cd /Users/me/feat-shares/ && for i in 1 2; do x; done`", "feat-shares", "for i in 1 2; do x; done"],
    ['cd "/tmp/my dir"; ls', "my dir", "ls"],
    ["`cd /tmp/feat && bun test` (+3 more lines)", "feat", "bun test"],
    ["cd /tmp", null, "cd /tmp"],
    ["cd /tmp || exit", null, "cd /tmp || exit"],
    ['cd "/tmp && ls', null, 'cd "/tmp && ls'],
    ["cd / && ls", null, "cd / && ls"],
  ]) assert.deepEqual(plain(splitCd(title)), [folder, command], title);
});

test("a row never repeats its label", () => {
  assert.deepEqual(plain(describe({ kind: "read", title: "Read stream.rs" }, labels)), {
    label: "Read", folder: null, title: "stream.rs",
  });
  assert.equal(describe({ kind: "new_kind", title: "x" }, labels).label, "Tool");
});

test("calls gather by turn, and only a working chat's last turn is live", () => {
  const entries = [
    entry("user"), call("git log"), entry("agent"), call("ls"), entry("agent"),
    entry("user"), entry("agent"),
    entry("user"), call("cargo test", "in_progress"),
  ];
  const working = turnsOf(entries, true);
  assert.deepEqual(plain(working.map((t) => [t.key, t.calls.length, t.end, t.live])), [
    [entries[1].id, 2, entries[4].id, false],
    [entries[8].id, 1, entries[8].id, true],
  ]);
  assert.equal(turnsOf(entries, false).some((t) => t.live), false);
});

test("groups part commands by program and keep unfinished calls in sight", () => {
  const calls = [call("git log", "in_progress"), call("ls"), call("git diff", "failed"), call("git add")];
  const groups = groupsOf(calls);
  assert.deepEqual([...groups.keys()], ["execute:git", "execute:ls"]);
  assert.equal(standing(tallyOf(groups.get("execute:git"))), "running");
  assert.equal(standing(tallyOf(calls.slice(1))), "failed");
  assert.equal(standing(tallyOf([calls[1]])), "done");
});
