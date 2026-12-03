// Interactive controls + sample data + Sheprd result handoff for iOS GitHub Issues mockups.

const ICONS = {
  sort: `<path d="M5 11L8 14L11 11M8 14V2M13 5L16 2L19 5M16 2V14" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" fill="none"/>`,
  filter: `<circle cx="12" cy="12" r="9.5" stroke="currentColor" stroke-width="1.6" fill="none"/><path d="M7.5 9h9M9 12h6M10.5 15h3" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>`,
  search: `<circle cx="10.5" cy="10.5" r="6.5" stroke="currentColor" stroke-width="1.9" fill="none"/><path d="M15.5 15.5L20 20" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>`,
  home: `<path d="M3 10.5L12 3l9 7.5V20a1 1 0 0 1-1 1h-5.5v-6h-5v6H4a1 1 0 0 1-1-1v-9.5z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" fill="none"/>`,
  workspaces: `<path d="M12 3L3 8l9 5 9-5-9-5zM3 12.5l9 5 9-5M3 17l9 5 9-5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" fill="none"/>`,
  github: `<path fill="currentColor" fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.475 2 2 6.59 2 12.253c0 4.53 2.865 8.373 6.839 9.729.5.092.683-.222.683-.494 0-.243-.009-.888-.014-1.744-2.782.619-3.369-1.375-3.369-1.375-.455-1.184-1.11-1.5-1.11-1.5-.908-.636.069-.623.069-.623 1.004.072 1.532 1.057 1.532 1.057.892 1.566 2.341 1.114 2.91.852.091-.663.349-1.114.635-1.37-2.221-.259-4.555-1.139-4.555-5.068 0-1.12.39-2.035 1.029-2.752-.103-.259-.446-1.302.098-2.714 0 0 .84-.276 2.75 1.051A9.38 9.38 0 0 1 12 6.844a9.4 9.4 0 0 1 2.504.345c1.909-1.327 2.748-1.051 2.748-1.051.545 1.412.202 2.455.1 2.714.64.717 1.028 1.632 1.028 2.752 0 3.939-2.338 4.806-4.566 5.06.359.317.679.942.679 1.899 0 1.371-.013 2.477-.013 2.813 0 .275.18.591.688.491C19.138 20.623 22 16.78 22 12.253 22 6.59 17.523 2 12 2Z"/>`,
  settings: `<circle cx="12" cy="12" r="3" stroke="currentColor" stroke-width="1.7" fill="none"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" stroke="currentColor" stroke-width="1.5" fill="none"/>`,
  pr: `<circle cx="6" cy="6" r="2.3" stroke="currentColor" stroke-width="1.8" fill="none"/><circle cx="6" cy="18" r="2.3" stroke="currentColor" stroke-width="1.8" fill="none"/><circle cx="18" cy="18" r="2.3" stroke="currentColor" stroke-width="1.8" fill="none"/><path d="M6 8.5v7M18 15.5V9a3 3 0 0 0-3-3h-3.5M14 4l-2.5 2L14 8" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" fill="none"/>`,
  issue: `<circle cx="12" cy="12" r="8.5" stroke="currentColor" stroke-width="1.9" fill="none"/><circle cx="12" cy="12" r="2.6" fill="currentColor"/>`,
  branch: `<circle cx="7" cy="5.5" r="2.2" stroke="currentColor" stroke-width="1.8" fill="none"/><circle cx="7" cy="18.5" r="2.2" stroke="currentColor" stroke-width="1.8" fill="none"/><circle cx="17" cy="10" r="2.2" stroke="currentColor" stroke-width="1.8" fill="none"/><path d="M7 8v8M17 12.5c0 3-2.5 4-10 4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" fill="none"/>`,
  laptop: `<rect x="4" y="5" width="16" height="11" rx="1.8" stroke="currentColor" stroke-width="1.7" fill="none"/><path d="M2 18.5h20" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>`,
  server: `<rect x="4" y="4" width="16" height="6" rx="1.5" stroke="currentColor" stroke-width="1.7" fill="none"/><rect x="4" y="14" width="16" height="6" rx="1.5" stroke="currentColor" stroke-width="1.7" fill="none"/><circle cx="7.5" cy="7" r="1" fill="currentColor"/><circle cx="7.5" cy="17" r="1" fill="currentColor"/>`,
  cloud: `<path d="M7 18h10a4 4 0 0 0 .8-7.92A5.5 5.5 0 0 0 7.2 8.7 3.8 3.8 0 0 0 7 18Z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" fill="none"/>`,
  comment: `<path d="M5 6.5A2.5 2.5 0 0 1 7.5 4h9A2.5 2.5 0 0 1 19 6.5v6A2.5 2.5 0 0 1 16.5 15H11l-4 3.5V15H7.5A2.5 2.5 0 0 1 5 12.5v-6Z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" fill="none"/>`,
  devices: `<rect x="2.5" y="5" width="13" height="9.5" rx="1.5" stroke="currentColor" stroke-width="1.7" fill="none"/><path d="M1.5 17h12" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/><rect x="16" y="9" width="5.5" height="10" rx="1.3" stroke="currentColor" stroke-width="1.7" fill="none"/>`,
  safari: `<circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.7" fill="none"/><polygon points="15.5,8.5 13.5,13.5 8.5,15.5 10.5,10.5" fill="currentColor"/>`,
};

function iconSvg(name, cls = "") {
  const path = ICONS[name] || "";
  return `<svg viewBox="0 0 24 24" class="${cls}" aria-hidden="true">${path}</svg>`;
}

function hydrateIcons(root = document) {
  for (const svg of root.querySelectorAll("svg[data-ic]")) {
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    svg.innerHTML = ICONS[svg.dataset.ic] || "";
  }
}

const PR_SECTIONS = [
  {
    title: "Review requested",
    count: "2",
    rows: [
      {
        repo: "sheprd-labs/sheprd #1345",
        age: "12m",
        title: "Teleport: carry checkpoints across hosts",
        state: "open",
        author: { name: "hubot", init: "H", color: "indigo" },
        checks: { pending: 3, passed: 9 },
        where: { kind: "ws", text: "Workspace on build-01" },
      },
      {
        repo: "sheprd-labs/sheprd-apns #57",
        age: "2h",
        title: "Rotate the provider token before it expires",
        state: "open",
        author: { name: "monalisa", init: "M", color: "teal" },
        checks: { failing: 1, passed: 6 },
        where: { kind: "none", text: "No workspace on any computer" },
      },
    ],
  },
  {
    title: "Mine",
    count: "3",
    rows: [
      {
        repo: "sheprd-labs/sheprd #1342",
        age: "40m",
        title: "Read pull requests on the phone with a lent GitHub sign-in",
        state: "open",
        review: { text: "Changes requested", cls: "st-closed" },
        checks: { failing: 2, pending: 1, passed: 5 },
        where: { kind: "ws", text: "Workspace on MacBook Pro" },
      },
      {
        repo: "sheprd-labs/sheprd #1338",
        age: "3h",
        title: "Keep the relay's dial keys after a restart",
        state: "open",
        review: { text: "Approved", cls: "st-open" },
        checks: { passed: 14 },
        where: { kind: "ws", text: "Workspace on studio" },
      },
      {
        repo: "sheprd-labs/herdr-site #214",
        age: "1d",
        title: "Docs: GitHub on the phone",
        state: "draft",
        review: { text: "Draft", cls: "st-draft" },
        checks: { pending: 2 },
        where: { kind: "none", text: "No workspace on any computer" },
      },
    ],
  },
];

const ISSUE_ITEMS = [
  {
    bucket: "assigned",
    repo: "sheprd-labs/sheprd #1408",
    age: "25m",
    title: "Add GitHub issues tab and worktree creation on iOS",
    labels: [
      { text: "ios", cls: "blue" },
      { text: "enhancement", cls: "purple" },
    ],
    comments: 4,
    where: { kind: "ready", text: "Repo on MacBook Pro, studio" },
  },
  {
    bucket: "assigned",
    repo: "sheprd-labs/sheprd #1395",
    age: "3h",
    title: "Relay reconnect drops queued terminal resize on wake",
    labels: [
      { text: "bug", cls: "red" },
      { text: "relay", cls: "orange" },
    ],
    comments: 7,
    where: { kind: "ws", text: "Worktree on MacBook Pro" },
  },
  {
    bucket: "assigned",
    repo: "sheprd-labs/herdr-site #221",
    age: "1d",
    title: "Document private relay token rotation",
    labels: [{ text: "docs", cls: "green" }],
    comments: 1,
    where: { kind: "none", text: "No checkout on any computer" },
  },
  {
    bucket: "created",
    repo: "sheprd-labs/sheprd #1389",
    age: "2d",
    title: "Surface VM reservation owner in machine list",
    labels: [{ text: "enhancement", cls: "purple" }],
    comments: 3,
    where: { kind: "ready", text: "Repo on MacBook Pro, studio" },
  },
  {
    bucket: "repos",
    repo: "sheprd-labs/sheprd #1402",
    age: "1h",
    title: "Search field loses focus when computer reconnects",
    labels: [
      { text: "bug", cls: "red" },
      { text: "ios", cls: "blue" },
    ],
    comments: 2,
    where: { kind: "ready", text: "Unassigned · MacBook Pro, studio" },
  },
  {
    bucket: "repos",
    repo: "sheprd-labs/sheprd #1399",
    age: "6h",
    title: "Support Enterprise GitHub issue links in chat rail",
    labels: [{ text: "github", cls: "purple" }],
    comments: 5,
    where: { kind: "ready", text: "Unassigned · MacBook Pro, studio" },
  },
];

function renderChecks(c) {
  if (!c) return "";
  const parts = [];
  if (c.failing) parts.push(`<span class="chk"><span class="st-closed">✕</span>${c.failing}</span>`);
  if (c.pending) parts.push(`<span class="chk"><span class="st-warn">●</span>${c.pending}</span>`);
  if (c.passed) parts.push(`<span class="chk"><span class="st-open">✓</span>${c.passed}</span>`);
  return `<span class="checks">${parts.join("")}</span>`;
}

function renderPRList() {
  return PR_SECTIONS.map((sec) => {
    const rows = sec.rows
      .map((r) => {
        const stCls = r.state === "draft" ? "st-draft" : "st-open";
        const middle = r.author
          ? `<span class="avatar ${r.author.color}">${r.author.init}</span><span>${r.author.name}</span>`
          : `<span class="${r.review.cls}" style="font-weight:550">${r.review.text}</span>`;
        const whereCls = r.where.kind === "none" ? "row-where dim" : "row-where";
        const whereIc = r.where.kind === "none" ? "cloud" : "laptop";
        return `
          <div class="ios-row">
            <div class="row-main">
              <div class="row-top">${iconSvg("pr", stCls)}<span class="row-repo">${r.repo}</span><span class="row-age">${r.age}</span></div>
              <div class="row-title">${r.title}</div>
              <div class="row-meta">${middle}${renderChecks(r.checks)}</div>
              <div class="${whereCls}">${iconSvg(whereIc)}<span>${r.where.text}</span></div>
            </div>
            <span class="chev">›</span>
          </div>`;
      })
      .join("");
    return `<div class="ios-sec-head"><span>${sec.title}</span><span class="sec-sub">${sec.count}</span></div><div class="ios-group">${rows}</div>`;
  }).join("");
}

function renderIssueRow(item) {
  const labels = item.labels.map((l) => `<span class="gh-label ${l.cls}">${l.text}</span>`).join("");
  const whereCls = item.where.kind === "none" ? "row-where dim" : item.where.kind === "ready" ? "row-where ready" : "row-where";
  const whereIc = item.where.kind === "none" ? "cloud" : item.where.kind === "ready" ? "branch" : "laptop";
  return `
    <div class="ios-row">
      <div class="row-main">
        <div class="row-top">${iconSvg("issue", "st-open")}<span class="row-repo">${item.repo}</span><span class="row-age">${item.age}</span></div>
        <div class="row-title">${item.title}</div>
        <div class="row-meta">${labels}<span class="checks">${iconSvg("comment")} ${item.comments}</span></div>
        <div class="${whereCls}">${iconSvg(whereIc)}<span>${item.where.text}</span></div>
      </div>
      <span class="chev">›</span>
    </div>`;
}

function renderIssueList(scope = "all") {
  let sections = [];
  if (scope === "assigned") {
    sections = [{ title: "Assigned to me", items: ISSUE_ITEMS.filter((i) => i.bucket === "assigned") }];
  } else if (scope === "created") {
    sections = [{ title: "Created by me", items: ISSUE_ITEMS.filter((i) => i.bucket === "created") }];
  } else if (scope === "repos") {
    sections = [{ title: "sheprd-labs/sheprd", items: ISSUE_ITEMS.filter((i) => i.repo.startsWith("sheprd-labs/sheprd")) }];
  } else {
    sections = [
      { title: "Assigned to me", items: ISSUE_ITEMS.filter((i) => i.bucket === "assigned") },
      { title: "Created by me", items: ISSUE_ITEMS.filter((i) => i.bucket === "created") },
    ];
  }
  return sections
    .map(
      (s) =>
        `<div class="ios-sec-head"><span>${s.title}</span><span class="sec-sub">${s.items.length}</span></div>` +
        `<div class="ios-group">${s.items.map(renderIssueRow).join("")}</div>`
    )
    .join("");
}

// Section 1 interactive switchers
const switcherState = {
  s1a: { tab: "issues", scope: "all" },
  s1b: { tab: "issues", scope: "all" },
  s1c: { tab: "issues", scope: "all" },
};

function renderSwitcher(id) {
  const st = switcherState[id];
  const listEl = document.querySelector(`[data-list="${id}"]`);
  const promptEl = document.querySelector(`[data-search-prompt="${id}"]`);
  const scopeBar = document.querySelector(`[data-scope="${id}"]`);
  if (!listEl) return;
  if (st.tab === "prs") {
    listEl.innerHTML = renderPRList();
    if (promptEl) promptEl.textContent = "Title, repository, author, branch";
    if (scopeBar) scopeBar.style.display = "none";
  } else {
    listEl.innerHTML = renderIssueList(st.scope);
    if (promptEl) promptEl.textContent = "Title, repository, author, label";
    if (scopeBar) scopeBar.style.display = "flex";
  }
}

for (const seg of document.querySelectorAll(".seg[data-seg]")) {
  const id = seg.dataset.seg;
  for (const btn of seg.querySelectorAll("button[data-tab]")) {
    btn.addEventListener("click", () => {
      seg.querySelectorAll("button").forEach((b) => b.classList.remove("on"));
      btn.classList.add("on");
      switcherState[id].tab = btn.dataset.tab;
      renderSwitcher(id);
    });
  }
  renderSwitcher(id);
}

for (const strip of document.querySelectorAll(".scope-strip[data-scope]")) {
  const id = strip.dataset.scope;
  for (const pill of strip.querySelectorAll("button[data-scope-val]")) {
    pill.addEventListener("click", () => {
      strip.querySelectorAll(".scope-pill").forEach((p) => p.classList.remove("on"));
      pill.classList.add("on");
      switcherState[id].scope = pill.dataset.scopeVal;
      renderSwitcher(id);
    });
  }
}

// Section 4A interactive Create Worktree sheet
let selectedComputer = "MacBook Pro";
const compGroup = document.querySelector('[data-comp-group="s4a"]');
const createCta = document.querySelector('[data-create-cta="s4a"]');

if (compGroup) {
  for (const row of compGroup.querySelectorAll(".comp-row[data-comp]")) {
    row.addEventListener("click", () => {
      selectedComputer = row.dataset.comp;
      for (const chk of compGroup.querySelectorAll("[data-comp-chk]")) {
        chk.style.visibility = chk.dataset.compChk === selectedComputer ? "visible" : "hidden";
      }
      if (createCta) createCta.innerHTML = `${iconSvg("branch")} Create on ${selectedComputer}`;
    });
  }
}

const opensSeg = document.querySelector('[data-opens="s4a"]');
const chatOpts = document.querySelector('[data-chat-opts="s4a"]');
if (opensSeg && chatOpts) {
  for (const btn of opensSeg.querySelectorAll("button[data-open-val]")) {
    btn.addEventListener("click", () => {
      opensSeg.querySelectorAll("button").forEach((b) => b.classList.remove("on"));
      btn.classList.add("on");
      chatOpts.style.display = btn.dataset.openVal === "chat" ? "block" : "none";
    });
  }
}

const agentGroup = document.querySelector('[data-agent-group="s4a"]');
if (agentGroup) {
  for (const tile of agentGroup.querySelectorAll(".agent-tile")) {
    tile.addEventListener("click", () => {
      agentGroup.querySelectorAll(".agent-tile").forEach((t) => t.classList.remove("on"));
      tile.classList.add("on");
    });
  }
}

const seedToggle = document.querySelector('[data-seed-toggle="s4a"]');
const seedPreview = document.querySelector('[data-seed-preview="s4a"]');
if (seedToggle && seedPreview) {
  seedToggle.addEventListener("click", () => {
    const on = seedToggle.classList.toggle("on");
    seedPreview.style.display = on ? "block" : "none";
  });
}

// Pick buttons & Sheprd handoff
const defaultPicks = { switcher: "A", list: "A", detail: "A", worktree: "A" };
const picks = { ...defaultPicks };
const summaryEl = document.getElementById("picksSummary");
const toastEl = document.getElementById("sendToast");

const groupLabels = {
  switcher: "1. Switcher",
  list: "2. Issue list",
  detail: "3. Issue detail",
  worktree: "4. Create worktree",
};

function updateSummary() {
  const parts = Object.entries(picks).map(([k, v]) => `<span>${groupLabels[k]}: <b>${v}</b></span>`);
  summaryEl.innerHTML = "Selected: " + parts.join(" &nbsp;·&nbsp; ");
}

for (const row of document.querySelectorAll(".row[data-group]")) {
  const group = row.dataset.group;
  for (const fig of row.querySelectorAll("figure[data-variant]")) {
    const variant = fig.dataset.variant;
    if (picks[group] === variant) fig.classList.add("picked");
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "hk-button pick-btn";
    btn.textContent = picks[group] === variant ? `✓ Picked ${variant}` : `Pick ${variant}`;
    btn.addEventListener("click", () => {
      for (const other of row.querySelectorAll("figure[data-variant]")) {
        other.classList.remove("picked");
        const b = other.querySelector(".pick-btn");
        if (b) b.textContent = `Pick ${other.dataset.variant}`;
      }
      fig.classList.add("picked");
      btn.textContent = `✓ Picked ${variant}`;
      picks[group] = variant;
      toastEl.textContent = "";
      updateSummary();
    });
    fig.appendChild(btn);
  }
}

document.getElementById("sendPicks").addEventListener("click", () => {
  const text = Object.entries(picks)
    .map(([k, v]) => `${groupLabels[k]} ${v}`)
    .join(", ");
  const summary = `iOS GitHub Issues mockup picks: ${text}`;
  if (window.herdr && window.herdr.send(summary, picks)) {
    toastEl.textContent = "Queued in notes — press Send to agent in the toolbar.";
    return;
  }
  navigator.clipboard?.writeText(`${summary} ${JSON.stringify(picks)}`);
  toastEl.textContent = "Copied picks to clipboard.";
});

document.getElementById("themeBtn").addEventListener("click", () => {
  document.documentElement.classList.toggle("light");
});

document.getElementById("resetBtn").addEventListener("click", () => {
  for (const id of Object.keys(switcherState)) {
    switcherState[id] = { tab: "issues", scope: "all" };
    const seg = document.querySelector(`.seg[data-seg="${id}"]`);
    seg?.querySelectorAll("button").forEach((b) => b.classList.toggle("on", b.dataset.tab === "issues"));
    const strip = document.querySelector(`.scope-strip[data-scope="${id}"]`);
    strip?.querySelectorAll(".scope-pill").forEach((p) => p.classList.toggle("on", p.dataset.scopeVal === "all"));
    renderSwitcher(id);
  }
  if (seedToggle && seedPreview) {
    seedToggle.classList.add("on");
    seedPreview.style.display = "block";
  }
  if (opensSeg && chatOpts) {
    opensSeg.querySelectorAll("button").forEach((b) => b.classList.toggle("on", b.dataset.openVal === "chat"));
    chatOpts.style.display = "block";
  }
  toastEl.textContent = "";
});

hydrateIcons();
updateSummary();
