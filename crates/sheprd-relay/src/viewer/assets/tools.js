// The shared page's tool activity pane: a turn's calls in one card that
// counts them, says where they stand, and lists them as a timeline or by
// tool, as Sheprd's desktop chat does
// (crates/sheprd-gpui/src/chat/tool_pane.rs and view/tool_pane.rs).
// Titles are the shared agent's data: only read, and drawn as text.
(() => {
  // Words that run the program after them, with their options that take a
  // value as the next word. Kept as chat/tool_pane/command.rs has them.
  const WRAPPERS = new Map([
    ["command", []],
    ["env", ["-u", "-C", "--unset", "--chdir"]],
    ["exec", ["-a"]],
    ["nohup", []],
    ["sudo", [
      "-u", "-g", "-h", "-p", "-C", "-D", "-r", "-t", "-U", "-T", "--user", "--group", "--host",
      "--prompt", "--close-from", "--chdir", "--role", "--type", "--other-user", "--command-timeout"
    ]],
    ["time", ["-f", "-o", "--format", "--output"]]
  ]);
  // Wrapper options whose value is itself a command line.
  const COMMAND_OPTIONS = ["-S", "--split-string"];
  const SHELL_WORDS = ["case", "for", "function", "if", "select", "until", "while"];

  // The title without the backticks or `$ ` prompt agents put around a command.
  function bare(title) {
    let text = title.trim();
    if (text.startsWith("`")) {
      text = text.slice(1);
      const end = text.lastIndexOf("`");
      if (end !== -1) text = text.slice(0, end);
      text = text.trim();
    }
    return (text.startsWith("$ ") ? text.slice(2) : text).trimStart();
  }

  // The next shell word, quotes included, and what follows it; null once
  // nothing is left or a quote is never closed.
  function shellWord(source) {
    const line = source.trimStart();
    let quote = "";
    for (let at = 0; at < line.length; at += 1) {
      const c = line[at];
      if (quote) {
        if (c === quote) quote = "";
        else if (quote === '"' && c === "\\") at += 1;
      } else if (c === "'" || c === '"') {
        quote = c;
      } else if (c === "\\") {
        at += 1;
      } else if (/[\s;&|]/.test(c)) {
        return at > 0 ? [line.slice(0, at), line.slice(at)] : null;
      }
    }
    return !quote && line ? [line, ""] : null;
  }

  // The folder a command moves into first and what it runs there.
  function splitCd(title) {
    const command = bare(title);
    const word = command.startsWith("cd ") ? shellWord(command.slice(3)) : null;
    const after = word && word[1].trimStart().match(/^(?:&&|;)\s*([\s\S]+)$/);
    if (!after) return [null, command];
    const dir = word[0].replace(/^["']([\s\S]*)["']$/, "$1");
    const folder = dir.replace(/\/+$/, "").split("/").pop();
    return folder ? [folder, after[1]] : [null, command];
  }

  // The program a command runs, or null when it is not plainly one.
  function program(title) {
    let command = bare(title);
    for (let split = splitCd(command); split[0]; split = splitCd(command)) command = split[1];
    let options = null;
    for (;;) {
      const next = shellWord(command);
      if (!next) return null;
      const word = next[0];
      command = next[1];
      if (options && word === "--") {
        options = null;
      } else if (options && word.startsWith("-")) {
        if (COMMAND_OPTIONS.includes(word)) return null;
        if (options.includes(word)) {
          const value = shellWord(command);
          if (!value) return null;
          command = value[1];
        }
      } else if (/^[A-Za-z_][A-Za-z0-9_]*=/.test(word)) {
        continue;
      } else if (WRAPPERS.has(word)) {
        options = WRAPPERS.get(word);
      } else {
        const name = word.split("/").pop();
        return /^[A-Za-z0-9._+][A-Za-z0-9._+-]{0,31}$/.test(name) && !SHELL_WORDS.includes(name)
          ? name
          : null;
      }
    }
  }

  const STATES = {
    completed: "done",
    failed: "failed",
    in_progress: "running",
    unfollowed: "unfollowed"
  };
  const STATE_WORDS = { unfollowed: "no longer followed" };
  const stateOf = kind => STATES[kind.status] || "pending";

  function tallyOf(calls) {
    const tally = { running: 0, pending: 0, failed: 0, unfollowed: 0, done: 0 };
    for (const call of calls) tally[stateOf(call.kind)] += 1;
    return tally;
  }

  // Work still going first, then what went wrong, so a newer success never
  // hides either.
  const standing = tally => Object.keys(tally).find(state => tally[state] > 0) || "done";

  // What a row says about a call.
  function describe(kind, labels) {
    const fallback = labels[kind.kind] || labels.other;
    const title = kind.title || "Tool call";
    if (kind.kind === "execute") {
      const [folder, command] = splitCd(title);
      return { label: program(title) || fallback, folder, title: command };
    }
    // Agents often start a title with the word the label already says.
    const repeated = title.toLowerCase().startsWith(`${fallback.toLowerCase()} `);
    return {
      label: fallback,
      folder: null,
      title: repeated ? title.slice(fallback.length + 1).trimStart() : title
    };
  }

  // Calls of one kind, with commands apart by the program they run.
  function groupsOf(calls) {
    const groups = new Map();
    for (const call of calls) {
      const { kind } = call;
      const name = kind.kind === "execute" ? program(kind.title || "") : null;
      const key = `${kind.kind}:${name || ""}`;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(call);
    }
    return groups;
  }

  // Each turn's tool calls, oldest first, named by the first of them. `end`
  // is the turn's last entry; only the last turn can still be `live`.
  function turnsOf(entries, working) {
    const turns = [];
    let calls = [];
    let last = null;
    const close = live => {
      if (calls.length) turns.push({ key: calls[0].id, calls, end: last.id, live });
      calls = [];
    };
    for (const entry of entries) {
      if (entry.kind.type === "user") close(false);
      else if (entry.kind.type === "tool") calls.push(entry);
      last = entry;
    }
    close(working);
    return turns;
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function button(className, onClick) {
    const node = el("button", className);
    node.type = "button";
    node.addEventListener("click", onClick);
    return node;
  }

  const SHAPES = {
    done: "m3.5 8.5 3 3 6-7",
    failed: "m4.5 4.5 7 7M11.5 4.5l-7 7",
    chevron: "m6 4 4 4-4 4"
  };

  // `host.icon` draws a path; `running`, `pending`, and `unfollowed` are
  // dots the stylesheet draws.
  function mark(state, host) {
    const node = el("span", "tools-mark");
    node.dataset.state = state;
    node.setAttribute("aria-hidden", "true");
    if (SHAPES[state]) node.append(host.icon(SHAPES[state]));
    return node;
  }

  function chevron(host) {
    const node = el("span", "tools-chevron");
    node.append(host.icon(SHAPES.chevron));
    return node;
  }

  // One turn's pane. `host` gives the page's `icon` (a path's SVG),
  // `kindIcon`, and `labels`, and is told what the reader does: `inspect`
  // a call, or `toggle` the list.
  function createPane(host) {
    const node = el("section", "tools-pane");
    node.setAttribute("aria-label", "Tool calls");
    const bar = el("div", "tools-bar");
    const fold = button("tools-fold", () => {
      open = !open;
      draw();
      host.toggle(open);
    });
    const count = el("span");
    fold.append(count, chevron(host));
    const summary = el("div", "tools-summary");
    const latest = button("tools-latest", () => {
      following = true;
      place();
    });
    latest.textContent = "Latest";
    const modes = el("div", "tools-switch");
    modes.setAttribute("role", "group");
    modes.setAttribute("aria-label", "Tool call view");
    const options = [["Timeline", true], ["By tool", false]].map(([label, value]) => {
      const option = button("tools-option", () => {
        timeline = value;
        following = value;
        top = 0;
        draw();
      });
      option.textContent = label;
      modes.append(option);
      return [option, value];
    });
    bar.append(fold, summary, latest, modes);
    const list = el("div", "tools-list thin-scroll");
    node.append(bar, list);

    let calls = [];
    let selected = null;
    let open = false;
    let timeline = true;
    let group = null;
    // Follow new calls until the reader scrolls up to earlier ones.
    let following = true;
    let top = 0;
    let rows = new Map();

    list.addEventListener("scroll", () => {
      top = list.scrollTop;
      following = timeline && list.scrollHeight - top - list.clientHeight < 8;
      latest.hidden = !timeline || following;
    }, { passive: true });

    // Puts the list where the reader left it, as after it was detached.
    function place() {
      if (open) list.scrollTop = following ? list.scrollHeight : top;
      latest.hidden = !open || !timeline || following;
    }

    function row(call, members, key) {
      const said = describe(call.kind, host.labels);
      const tally = tallyOf(members || [call]);
      const state = standing(tally);
      const node = button("tools-row", () => {
        if (!members) {
          host.inspect(call.id);
          return;
        }
        group = group === key ? null : key;
        draw();
      });
      node.dataset.state = state;
      const words = members
        ? Object.keys(tally).filter(s => tally[s] > 0 && (s !== "done" || state === "done"))
        : [state];
      const spoken = words.map(s => STATE_WORDS[s] || s).join(", ");
      node.setAttribute(
        "aria-label",
        [said.label, members && `${members.length} calls`, said.folder, said.title, spoken].filter(Boolean).join(" ")
      );
      node.title = said.title;
      if (members) {
        node.setAttribute("aria-expanded", String(group === key));
        node.append(chevron(host));
      } else {
        node.setAttribute("aria-pressed", String(selected === call.id));
        if (!timeline) node.dataset.nested = "true";
      }
      const glyph = el("span", "tools-glyph");
      glyph.dataset.kind = call.kind.kind;
      glyph.append(host.kindIcon(call.kind.kind));
      node.append(glyph, el("span", "tools-label", said.label));
      if (members) node.append(el("span", "tools-count", String(members.length)));
      if (said.folder) node.append(el("span", "tools-folder", said.folder));
      node.append(el("span", "tools-title", said.title));
      // A group keeps its failures in sight beside work still going.
      if (members && tally.failed) {
        const failed = el("span", "tools-failed");
        failed.append(mark("failed", host), String(tally.failed));
        node.append(failed);
      }
      if (!members || state !== "failed") node.append(mark(state, host));
      return node;
    }

    function draw() {
      const n = calls.length;
      count.textContent = n === 1 ? "1 tool call" : `${n} tool calls`;
      fold.setAttribute("aria-expanded", String(open));
      const tally = tallyOf(calls);
      summary.replaceChildren(
        ...[["running", " running"], ["pending", " waiting"], ["failed", " failed"], ["unfollowed", " not followed"], ["done", ""]]
          .filter(([state]) => tally[state] > 0)
          .map(([state, word]) => {
            const item = el("span", "tools-tally");
            item.dataset.state = state;
            item.append(mark(state, host), `${tally[state]}${word}`);
            if (state === "done") item.title = "Done";
            if (state === "unfollowed") {
              item.title = "Left the live view before finishing; follow the latest messages for the result";
            }
            return item;
          })
      );
      for (const [option, value] of options) {
        option.setAttribute("aria-pressed", String(timeline === value));
      }
      node.dataset.open = String(open);
      modes.hidden = list.hidden = !open;
      if (!open) {
        rows = new Map();
        list.replaceChildren();
        place();
        return;
      }

      const wanted = [];
      if (timeline) {
        for (const call of calls) wanted.push([`call:${call.id}`, call]);
      } else {
        for (const [key, members] of groupsOf(calls)) {
          wanted.push([`group:${key}`, members[members.length - 1], members, key]);
          if (group === key) for (const call of members) wanted.push([`call:${call.id}`, call]);
        }
      }
      // Rows that say the same stay, so an update never takes the
      // reader's focus or hover.
      const next = new Map();
      let focus = null;
      for (const [id, call, members, key] of wanted) {
        const { kind } = call;
        const signature = JSON.stringify([
          kind.kind, kind.title, kind.status, timeline,
          members ? [members.length, tallyOf(members), group === key] : selected === call.id
        ]);
        const old = rows.get(id);
        const kept = old && old.signature === signature;
        const item = kept ? old : { signature, el: row(call, members, key) };
        if (old && !kept && document.activeElement === old.el) focus = item.el;
        next.set(id, item);
      }
      rows = next;
      let at = 0;
      for (const item of next.values()) {
        if (list.children[at] !== item.el) list.insertBefore(item.el, list.children[at] || null);
        at += 1;
      }
      while (list.children.length > at) list.lastElementChild.remove();
      focus?.focus({ preventScroll: true });
      place();
    }

    return {
      el: node,
      place,
      setOpen(value) {
        open = value;
      },
      update(nextCalls, nextSelected) {
        calls = nextCalls;
        selected = nextSelected;
        draw();
      }
    };
  }

  window.SheprdTools = { createPane, describe, groupsOf, program, splitCd, standing, tallyOf, turnsOf };
})();
