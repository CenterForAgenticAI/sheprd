// Scenarios + Component Catalog for Sheprd's flexible multi-source Right Sidebar
// Producers: Built-in (GitHub PR/branch, TODO, Shells, Changed) + Studio Mods (Greptile) + ACP Agent (MCP)

window.RAIL_SCENARIOS = {
  full: {
    id: "full",
    name: "GitHub + Greptile + Agent",
    agent: "Antigravity",
    status: "Working 10s",
    busy: true,
    tabTitle: "feat(rail): flexible right sidebar",
    messages: [
      {
        role: "user",
        text: "Get PR #1862 to Greptile 5/5, fix the 2 unresolved GitHub comments, and track our release QA checklist in the right pane."
      },
      {
        role: "agent",
        text: [
          "I'm working through the Greptile P1 finding and the two open review threads on <b>#1862</b>. GitHub commit/comment counts and Greptile's <b>4/5</b> score stay live in the right sidebar alongside my interactive QA checklist.",
          "Click <b>↻ Simulate update</b> to watch Greptile move to <code>5/5</code>, GitHub commits increment, and CI checks turn green in place."
        ],
        toolNote: "3 sources active · GitHub (core) · Greptile (studio mod) · QA checklist (agent MCP)"
      }
    ],
    github: {
      pr: {
        number: 1862,
        title: "feat(rail): flexible multi-source sidebar",
        state: "Open",
        stateTone: "success",
        branch: "feat/rail-panels",
        base: "main",
        commits: 14,
        commentsTotal: 9,
        commentsUnresolved: 2,
        ciPassed: 11,
        ciTotal: 12,
        ciRunning: 1,
        additions: 312,
        deletions: 88,
        approvals: 1,
        mergeable: "Clean",
        url: "https://github.com/sheprd/sheprd/pull/1862",
        unresolvedThreads: [
          { author: "@alex", path: "rail.rs:214", summary: "Keep toggle visible when rail is empty", draft: "Address @alex's comment at rail.rs:214: keep toggle visible when rail is empty." },
          { author: "@mira", path: "protocol.rs:88", summary: "Default new Change variant for older iOS", draft: "Address @mira's comment at protocol.rs:88: ensure serde default on new Change variant." }
        ]
      }
    },
    mods: [
      {
        id: "greptile",
        source: "mod",
        sourceLabel: "Studio mod",
        title: "Greptile",
        icon: "greptile",
        badge: { text: "4/5", tone: "warning" },
        body: [
          {
            type: "score",
            id: "grep-score",
            label: "Confidence · head a657393",
            value: 4,
            max: 5,
            tone: "warning",
            hint: "1 P1 · 1 P2 open"
          },
          {
            type: "list",
            items: [
              { title: "UI thread file read on icon cache miss", subtitle: "rail.rs:312 · P1 · open", dot: "danger", badge: { text: "P1", tone: "danger" }, draft: "Fix Greptile P1 at rail.rs:312: move icon cache read off the UI thread." },
              { title: "Guard panel patch against stale seq", subtitle: "change.rs:142 · P2 · open", dot: "warning", badge: { text: "P2", tone: "warning" }, draft: "Fix Greptile P2 at change.rs:142: guard panel patch against stale sequence numbers." }
            ]
          },
          {
            type: "actions",
            buttons: [
              { label: "Fix to 5/5", tone: "primary", draft: "Address both open Greptile findings on #1862, resolve the threads, and re-trigger Greptile for 5/5." },
              { label: "Re-run review", tone: "secondary", draft: "Comment @greptileai on PR #1862 to re-run review on the latest commit." }
            ]
          }
        ]
      }
    ],
    panels: [
      {
        id: "release-qa",
        source: "agent",
        sourceLabel: "Agent",
        title: "QA & Verification",
        icon: "rocket",
        pinned: true,
        badge: { text: "3/5", tone: "warning", autoChecklist: "full-qa" },
        belowHeader: {
          type: "progress",
          id: "full-qa-prog",
          value: 3,
          max: 5,
          tone: "success",
          thin: true,
          bindChecklist: "full-qa"
        },
        body: [
          {
            type: "checklist",
            id: "full-qa",
            items: [
              { id: "fq1", label: "cargo test -p sheprd-chat-protocol", checked: true, readonly: true, badge: { text: "auto", tone: "muted" } },
              { id: "fq2", label: "Luau chat-rail & classic rail parity", checked: true, readonly: true, badge: { text: "auto", tone: "muted" } },
              { id: "fq3", label: "Sidebar toggle works on empty chat", checked: true, readonly: true, badge: { text: "auto", tone: "muted" } },
              { id: "fq4", label: "Manual: resize rail 240px–380px in light mode", detail: "Click to mark done after checking", checked: false, interactive: true, badge: { text: "you", tone: "accent" } },
              { id: "fq5", label: "Manual: check Greptile + GitHub fold state", checked: false, interactive: true, badge: { text: "you", tone: "accent" } }
            ]
          }
        ]
      }
    ],
    builtin: {
      plan: [
        { content: "Keep [◫] toggle visible even when empty", status: "completed" },
        { content: "Fix Greptile P1 & GitHub review threads", status: "in_progress" },
        { content: "Re-run CI & confirm Greptile 5/5", status: "pending" }
      ],
      shells: [
        { label: "cargo nextest run -p sheprd-gpui rail", state: "running", elapsed: "10s", detail: "14/18 tests" },
        { label: "ls -la docs/ crates/", state: "finished", elapsed: "done" }
      ],
      changed: [
        { path: "crates/sheprd-gpui/src/chat/view/rail.rs", add: 118, del: 24 },
        { path: "crates/sheprd-chat-protocol/src/rail.rs", add: 194, del: 0 }
      ]
    }
  },

  empty: {
    id: "empty",
    name: "Empty / Fresh chat",
    agent: "Antigravity",
    status: "Idle",
    busy: false,
    tabTitle: "worktree-brave-valley-1638",
    messages: [
      {
        role: "user",
        text: "Just opened a fresh chat tab — I still want to open the right sidebar whenever I want, even before any shell or PR exists."
      }
    ],
    emptyMode: "branch", // toggleable live between "branch" and "bare"
    github: {
      branchOnly: {
        branch: "worktree-brave-valley-1638",
        base: "main",
        ahead: 2,
        behind: 0,
        dirtyFiles: 3,
        prNone: true
      }
    },
    mods: [],
    panels: [],
    builtin: {
      plan: [],
      shells: [],
      changed: []
    }
  },

  benchmark: {
    id: "benchmark",
    name: "Perf benchmark",
    agent: "Codex",
    status: "Idle · 1m 18s",
    busy: false,
    tabTitle: "Terminal paint perf",
    messages: [
      {
        role: "user",
        text: "Profile the terminal damage painter before and after our batching patch and keep the key metrics + crate timings visible in the right pane."
      },
      {
        role: "agent",
        text: [
          "Benchmarks finished across 4 crates. Frame p95 dropped from <b>31.2 ms → 18.1 ms (−42%)</b> and per-frame allocations fell by <b>61%</b>.",
          "Use the filter in the right pane to inspect slow cases; click any benchmark row to drill into its flamegraph."
        ],
        toolNote: "MCP · rail_upsert(id=\"perf-dash\", grid + segmented progress + filterable list)"
      }
    ],
    github: {
      pr: {
        number: 1479,
        title: "perf(terminal): coalesce contiguous cell runs",
        state: "Approved",
        stateTone: "success",
        branch: "perf/paint-runs",
        base: "main",
        commits: 6,
        commentsTotal: 4,
        commentsUnresolved: 0,
        ciPassed: 12,
        ciTotal: 12,
        ciRunning: 0,
        additions: 176,
        deletions: 87,
        approvals: 2,
        mergeable: "Ready",
        url: "https://github.com/sheprd/sheprd/pull/1479",
        unresolvedThreads: []
      }
    },
    mods: [
      {
        id: "greptile-perf",
        source: "mod",
        sourceLabel: "Studio mod",
        title: "Greptile",
        icon: "greptile",
        badge: { text: "5/5", tone: "success" },
        body: [
          {
            type: "score",
            label: "Confidence · head 7f2b91c",
            value: 5,
            max: 5,
            tone: "success",
            hint: "0 open findings"
          }
        ]
      }
    ],
    panels: [
      {
        id: "perf-dash",
        source: "agent",
        sourceLabel: "Agent",
        title: "Paint Benchmark",
        icon: "gauge",
        pinned: true,
        badge: { text: "−42% p95", tone: "success" },
        body: [
          {
            type: "grid",
            cols: 2,
            items: [
              { type: "metric", label: "Frame p95", value: "18.1ms", delta: "−42%", tone: "success" },
              { type: "metric", label: "Alloc / frame", value: "1.2k", delta: "−61%", tone: "success" },
              { type: "metric", label: "Throughput", value: "148 MB/s", delta: "+34%", tone: "accent" },
              { type: "metric", label: "Regressions", value: "1", delta: "wide CJK", tone: "warning" }
            ]
          },
          {
            type: "progress",
            label: "Suite results (46 benches)",
            segments: [
              { label: "Faster 38", value: 38, color: "var(--green)" },
              { label: "Same 7", value: 7, color: "var(--muted)" },
              { label: "Slower 1", value: 1, color: "var(--amber)" }
            ]
          },
          {
            type: "choice",
            id: "bench-filter",
            options: ["All (5)", "Faster", "Slower"],
            value: "All (5)",
            filtersList: "bench-list"
          },
          {
            type: "list",
            id: "bench-list",
            items: [
              { title: "scroll_10k_ascii", subtitle: "sheprd-terminal", value: "4.2ms", badge: { text: "−51%", tone: "success" }, dot: "success", tag: "Faster", spark: 86, draft: "Show the diff responsible for the −51% speedup in scroll_10k_ascii." },
              { title: "vim_truecolor_split", subtitle: "sheprd-gpui", value: "11.4ms", badge: { text: "−39%", tone: "success" }, dot: "success", tag: "Faster", spark: 72, draft: "Explain how vim_truecolor_split improved by 39%." },
              { title: "cjk_wide_glyph_wrap", subtitle: "sheprd-gpui", value: "19.8ms", badge: { text: "+6%", tone: "warning" }, dot: "warning", tag: "Slower", spark: 45, draft: "Investigate the +6% regression in cjk_wide_glyph_wrap." },
              { title: "ansi_256_log_burst", subtitle: "sheprd-terminal", value: "6.1ms", badge: { text: "−44%", tone: "success" }, dot: "success", tag: "Faster", spark: 78, draft: "Inspect ansi_256_log_burst timings." },
              { title: "selection_overlay", subtitle: "sheprd-gpui", value: "1.9ms", badge: { text: "−2%", tone: "muted" }, dot: "muted", tag: "All", spark: 30, draft: "Inspect selection_overlay benchmark." }
            ]
          }
        ]
      }
    ],
    builtin: {
      plan: [],
      shells: [
        { label: "cargo bench --bench paint_runs", state: "finished", elapsed: "done" }
      ],
      changed: [
        { path: "crates/sheprd-terminal/src/damage.rs", add: 114, del: 49 },
        { path: "crates/sheprd-gpui/src/terminal/paint.rs", add: 62, del: 38 }
      ]
    }
  },

  pipeline: {
    id: "pipeline",
    name: "Live migration",
    agent: "Claude",
    status: "Working · 2m 04s",
    busy: true,
    tabTitle: "Migrate 12 crates",
    messages: [
      {
        role: "user",
        text: "Migrate all 12 crates to the new error macro and stream live progress + test tail in the right pane."
      },
      {
        role: "agent",
        text: [
          "Migrating crates in dependency order. Click <b>↻ Simulate update</b> to watch live <code>rail_patch</code> updates without adding noise to this conversation."
        ],
        toolNote: "MCP · rail_patch(id=\"migration\", progress=7/12 · 1 running)"
      }
    ],
    github: {
      pr: {
        number: 1904,
        title: "refactor: unify typed error macros across crates",
        state: "Draft",
        stateTone: "muted",
        branch: "refactor/error-macros",
        base: "main",
        commits: 9,
        commentsTotal: 3,
        commentsUnresolved: 0,
        ciPassed: 8,
        ciTotal: 12,
        ciRunning: 4,
        additions: 410,
        deletions: 582,
        approvals: 0,
        mergeable: "Clean",
        url: "https://github.com/sheprd/sheprd/pull/1904",
        unresolvedThreads: []
      }
    },
    mods: [],
    panels: [
      {
        id: "migration",
        source: "agent",
        sourceLabel: "Agent",
        title: "Crate Migration",
        icon: "layers",
        pinned: true,
        badge: { text: "7/12", tone: "accent" },
        belowHeader: {
          type: "progress",
          id: "mig-prog",
          value: 7,
          max: 12,
          tone: "accent",
          thin: true
        },
        body: [
          { type: "progress", label: "Current: sheprd-remote", indeterminate: true },
          {
            type: "table",
            columns: ["Crate", "Tests", "State"],
            rows: [
              ["sheprd-protocol", "84/84", { badge: "done", tone: "success" }],
              ["sheprd-client", "61/61", { badge: "done", tone: "success" }],
              ["sheprd-remote", "18/24", { badge: "running", tone: "accent" }],
              ["sheprd-gpui", "—", { badge: "queued", tone: "muted" }]
            ]
          },
          {
            type: "log",
            lines: [
              { text: "PASS sheprd-remote::ssh::connect (41ms)", cls: "ok" },
              { text: "PASS sheprd-remote::teleport::plan (19ms)", cls: "ok" },
              { text: "RUN  sheprd-remote::cloud::poll_status ...", cls: "" }
            ]
          }
        ]
      }
    ],
    builtin: {
      plan: [
        { content: "Update protocol & backend crates", status: "completed" },
        { content: "Update client & daemon crates", status: "in_progress" },
        { content: "Run full workspace test pass", status: "pending" }
      ],
      shells: [
        { label: "cargo nextest run -p sheprd-remote", state: "running", elapsed: "14s", detail: "18/24 tests" }
      ],
      changed: [
        { path: "crates/sheprd-protocol/src/error.rs", add: 24, del: 41 },
        { path: "crates/sheprd-client/src/error.rs", add: 19, del: 33 }
      ]
    }
  }
};

window.COMPONENT_CATALOG = [
  {
    name: "Stat Strip (GitHub / PR)",
    type: "stat_strip",
    note: "Dense scannable counters: commits, comments, CI, diff stats.",
    preview: [
      {
        type: "stat_strip",
        items: [
          { icon: "●", label: "14 commits", tone: "normal" },
          { icon: "💬", label: "9 (2 open)", tone: "warning" },
          { icon: "✓", label: "11/12 CI", tone: "accent" },
          { icon: "±", label: "+312 −88", tone: "success" }
        ]
      }
    ],
    json: {
      type: "stat_strip",
      items: [
        { icon: "commit", label: "14 commits" },
        { icon: "comment", label: "9 (2 open)", tone: "warning" },
        { icon: "check", label: "11/12 CI", tone: "accent" }
      ]
    }
  },
  {
    name: "Score / Confidence Meter",
    type: "score",
    note: "5-segment rating bar for Greptile scores, quality gates, or health.",
    preview: [
      { type: "score", label: "Greptile · head a657393", value: 4, max: 5, tone: "warning", hint: "1 P1 · 1 P2 open" },
      { type: "score", label: "Greptile · head 7f2b91c", value: 5, max: 5, tone: "success", hint: "Ready to merge" }
    ],
    json: {
      type: "score",
      label: "Greptile · head a657393",
      value: 4,
      max: 5,
      tone: "warning",
      hint: "1 P1 · 1 P2 open"
    }
  },
  {
    name: "Progress Bars",
    type: "progress",
    note: "Determinate, segmented multi-state, and indeterminate.",
    preview: [
      { type: "progress", label: "Indexing repository", value: 74, max: 100, caption: "74%", tone: "accent" },
      {
        type: "progress",
        label: "Test suite (48 total)",
        segments: [
          { label: "Pass 41", value: 41, color: "var(--green)" },
          { label: "Skip 5", value: 5, color: "var(--muted)" },
          { label: "Fail 2", value: 2, color: "var(--red)" }
        ]
      },
      { type: "progress", label: "Waiting on GitHub CI…", indeterminate: true }
    ],
    json: {
      type: "progress",
      label: "Indexing repository",
      value: 74,
      max: 100,
      tone: "accent"
    }
  },
  {
    name: "Checklists & Checkboxes",
    type: "checklist",
    note: "Supports read-only agent steps + user-clickable boxes.",
    preview: [
      {
        type: "checklist",
        id: "cat-checks",
        items: [
          { id: "cc1", label: "Build & unit tests pass", checked: true, readonly: true, badge: { text: "auto", tone: "muted" } },
          { id: "cc2", label: "Review diff in light theme", detail: "Interactive — click to toggle", checked: false, interactive: true, badge: { text: "you", tone: "accent" } },
          { id: "cc3", label: "Confirm staging rollout", checked: false, interactive: true }
        ]
      }
    ],
    json: {
      type: "checklist",
      id: "qa",
      items: [
        { id: "tests", label: "Unit tests", checked: true, readonly: true },
        { id: "smoke", label: "Smoke check", checked: false, interactive: true }
      ]
    }
  },
  {
    name: "Item Lists",
    type: "list",
    note: "Status dot, title/subtitle, trailing value, sparkbar, click action.",
    preview: [
      {
        type: "list",
        items: [
          { title: "api-gateway", subtitle: "us-west-2 · healthy", value: "12ms", dot: "success", badge: { text: "v2.4", tone: "success" }, draft: "Inspect api-gateway logs" },
          { title: "worker-queue", subtitle: "draining 14 jobs", value: "84%", dot: "running", spark: 84, draft: "Check worker-queue status" },
          { title: "billing-sync", subtitle: "retry 2/3 · timeout", dot: "danger", badge: { text: "err", tone: "danger" }, draft: "Debug billing-sync timeout" }
        ]
      }
    ],
    json: {
      type: "list",
      items: [
        { title: "api-gateway", subtitle: "healthy", dot: "success", badge: { text: "v2.4", tone: "success" } }
      ]
    }
  },
  {
    name: "Metric Grid",
    type: "grid + metric",
    note: "2-up or 3-up responsive KPI tiles with tabular numbers.",
    preview: [
      {
        type: "grid",
        cols: 2,
        items: [
          { type: "metric", label: "Latency p95", value: "18.1ms", delta: "−42%", tone: "success" },
          { type: "metric", label: "Error rate", value: "0.02%", delta: "0", tone: "muted" },
          { type: "metric", label: "Memory RSS", value: "142 MB", delta: "+4%", tone: "warning" },
          { type: "metric", label: "Cache hit", value: "96.4%", delta: "+8%", tone: "accent" }
        ]
      }
    ],
    json: {
      type: "grid",
      cols: 2,
      items: [
        { type: "metric", label: "Latency p95", value: "18.1ms", delta: "−42%", tone: "success" }
      ]
    }
  },
  {
    name: "Key–Value Metadata",
    type: "kv",
    note: "Compact aligned pairs with one-click copy or https:// link.",
    preview: [
      {
        type: "kv",
        rows: [
          { key: "Branch", value: "feat/rail-panels", mono: true, copy: true },
          { key: "Target", value: "staging-eu", badge: { text: "ready", tone: "success" } },
          { key: "Preview", value: "pr-1862.sheprd.dev", link: true },
          { key: "Est. cost", value: "$0.14 · 38k tok", mono: true }
        ]
      }
    ],
    json: {
      type: "kv",
      rows: [
        { key: "Branch", value: "feat/rail-panels", mono: true, copy: true },
        { key: "Preview", value: "https://pr-1862.sheprd.dev", link: true }
      ]
    }
  },
  {
    name: "Controls: Choice, Toggle, Actions",
    type: "choice · toggle · actions",
    note: "Data-only safety: edits stay local or draft/send a chat prompt.",
    preview: [
      { type: "choice", id: "cat-env", options: ["Local", "Staging", "Prod"], value: "Staging" },
      { type: "toggle", id: "cat-dry", label: "Dry-run migrations first", value: true },
      {
        type: "actions",
        buttons: [
          { label: "Run deploy", tone: "primary", draft: "Run deploy with the current rail panel settings." },
          { label: "Cancel", tone: "danger", draft: "Cancel the deployment." }
        ]
      }
    ],
    json: {
      type: "actions",
      buttons: [
        { label: "Run deploy", tone: "primary", mode: "draft", prompt: "Run deploy..." }
      ]
    }
  },
  {
    name: "Callouts, Groups, Table & Log",
    type: "callout · group · table · log",
    note: "Tinted notices, collapsible subgroups, mini tables, and log tails.",
    preview: [
      { type: "callout", tone: "info", title: "Waiting on webhook", text: "Listening on localhost:8787 for test events." },
      {
        type: "table",
        columns: ["Target", "Size", "Status"],
        rows: [
          ["macos-arm64", "18.4 MB", { badge: "ok", tone: "success" }],
          ["linux-x64", "16.1 MB", { badge: "ok", tone: "success" }]
        ]
      },
      {
        type: "log",
        lines: [
          { text: "[13:14:02] built sheprd-gpui (release)", cls: "ok" },
          { text: "[13:14:09] signing notarization bundle…", cls: "warn" }
        ]
      }
    ],
    json: {
      type: "table",
      columns: ["Target", "Size", "Status"],
      rows: [["macos-arm64", "18.4 MB", { badge: "ok", tone: "success" }]]
    }
  }
];
