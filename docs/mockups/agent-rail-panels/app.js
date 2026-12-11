// Interactive renderer for Sheprd · Flexible Multi-Source ACP Right Sidebar mockups
// Includes direct drag-and-drop reordering on section titles + per-section visibility.

(function () {
  const DEFAULT_ORDER = ["github", "mod", "agent", "plan", "shells", "changed"];

  const state = {
    theme: "light",
    variant: "A", // "A" unified sections, "B" Insights | Work tabs, "C" Cards + Session
    scenarioId: "full",
    railWidth: 312,
    railTab: "insights",
    railOpen: true,
    customizeOpen: false,
    emptyMode: "branch",
    visibleSections: {
      github: true,
      mods: true,
      agent: true,
      plan: true,
      shells: true,
      changed: true
    },
    // Ordered list of concrete section keys (e.g. "github", "mod:greptile", "agent:release-qa", "plan", "shells", "changed")
    sectionOrder: [],
    folded: {},
    checks: {},
    choices: {},
    toggles: {},
    simStep: 0,
    unseenAgentUpdate: false,
    draggingKey: null,
    dropTarget: null // { key, pos: "before" | "after" }
  };

  const ICONS = {
    rocket: "✦",
    gauge: "◈",
    shield: "⛨",
    layers: "▤",
    greptile: "◉",
    pr: "⎇",
    shell: "›_",
    file: "◫"
  };

  let toastTimer = null;
  function showToast(msg) {
    const el = document.getElementById("toast");
    if (!el) return;
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("show"), 2200);
  }

  function esc(str) {
    return String(str)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function getScenario() {
    return window.RAIL_SCENARIOS[state.scenarioId];
  }

  function isChecked(item) {
    if (Object.prototype.hasOwnProperty.call(state.checks, item.id)) {
      return state.checks[item.id];
    }
    return !!item.checked;
  }

  function getChecklistStats(scenario, checklistId) {
    let done = 0;
    let total = 0;
    const walk = (nodes) => {
      for (const n of nodes || []) {
        if (n.type === "checklist" && n.id === checklistId) {
          for (const it of n.items) {
            total++;
            if (isChecked(it)) done++;
          }
        }
        if (n.body) walk(n.body);
      }
    };
    walk(scenario.panels);
    walk(scenario.mods);
    return { done, total };
  }

  function draftPrompt(text, sourceLabel) {
    const input = document.getElementById("composer-input");
    const banner = document.getElementById("draft-banner");
    const bannerTxt = document.getElementById("draft-banner-text");
    if (input) {
      input.value = text;
      input.focus();
    }
    if (banner && bannerTxt) {
      bannerTxt.textContent = `Drafted from sidebar${sourceLabel ? " · " + sourceLabel : ""} (not sent automatically)`;
      banner.classList.add("show");
    }
    showToast("Drafted into composer — review & press Enter to send");
  }

  // ── Ordering Helpers ──────────────────────────────────────────

  function defaultRank(key) {
    if (key === "github") return 0;
    if (key.startsWith("mod:")) return 1;
    if (key.startsWith("agent:")) return 2;
    if (key === "plan") return 3;
    if (key === "shells") return 4;
    if (key === "changed") return 5;
    return 99;
  }

  function syncSectionOrder(items) {
    const keys = items.map((x) => x.key);
    for (const k of keys) {
      if (!state.sectionOrder.includes(k)) {
        // Insert according to default rank relative to existing items
        const r = defaultRank(k);
        const idx = state.sectionOrder.findIndex((existing) => defaultRank(existing) > r);
        if (idx === -1) state.sectionOrder.push(k);
        else state.sectionOrder.splice(idx, 0, k);
      }
    }
    return items.slice().sort((a, b) => state.sectionOrder.indexOf(a.key) - state.sectionOrder.indexOf(b.key));
  }

  function reorderSection(dragKey, targetKey, pos) {
    if (!dragKey || !targetKey || dragKey === targetKey) return false;
    const order = state.sectionOrder.filter((k) => k !== dragKey);
    const tIdx = order.indexOf(targetKey);
    if (tIdx === -1) return false;
    const insertAt = pos === "after" ? tIdx + 1 : tIdx;
    order.splice(insertAt, 0, dragKey);
    state.sectionOrder = order;
    return true;
  }

  // ── Component Renderer ────────────────────────────────────────

  function renderBadge(b) {
    if (!b) return "";
    return `<span class="badge ${esc(b.tone || "muted")}">${esc(b.text)}</span>`;
  }

  function renderComponent(comp, ctx) {
    switch (comp.type) {
      case "stat_strip": {
        const pills = comp.items.map((it) => `
          <span class="c-stat-pill ${esc(it.tone || "")}" ${it.toast ? `data-toast="${esc(it.toast)}" style="cursor:pointer"` : ""}>
            <span>${esc(it.icon || "")}</span>
            <span>${esc(it.label)}</span>
          </span>`).join("");
        return `<div class="c-stat-strip">${pills}</div>`;
      }

      case "score": {
        const max = comp.max || 5;
        const val = Math.max(0, Math.min(max, comp.value || 0));
        const tone = comp.tone || (val >= max ? "success" : val >= 3 ? "warning" : "danger");
        let pips = "";
        for (let i = 1; i <= max; i++) {
          pips += `<span class="c-score-pip ${i <= val ? `on ${esc(tone)}` : ""}"></span>`;
        }
        return `
          <div class="c-score-wrap">
            <div class="c-score-top">
              <span class="c-score-label">${esc(comp.label || "")}</span>
              ${comp.hint ? `<span class="c-score-hint">${esc(comp.hint)}</span>` : ""}
            </div>
            <div class="c-score-pips" style="grid-template-columns:repeat(${max},1fr)">${pips}</div>
          </div>`;
      }

      case "progress": {
        if (comp.segments) {
          const sum = comp.segments.reduce((a, s) => a + s.value, 0) || 1;
          const segs = comp.segments
            .map((s) => `<div class="c-progress-seg" style="width:${(s.value / sum) * 100}%;background:${s.color}"></div>`)
            .join("");
          const legend = comp.segments
            .map((s) => `<span class="c-legend-dot"><i style="background:${s.color}"></i>${esc(s.label)}</span>`)
            .join("");
          return `
            <div class="c-progress-wrap">
              ${comp.label ? `<div class="c-progress-meta"><span class="c-progress-label">${esc(comp.label)}</span></div>` : ""}
              <div class="c-progress-track">${segs}</div>
              <div class="c-progress-legend">${legend}</div>
            </div>`;
        }
        if (comp.indeterminate) {
          return `
            <div class="c-progress-wrap">
              ${comp.label ? `<div class="c-progress-meta"><span class="c-progress-label">${esc(comp.label)}</span><span class="c-progress-val">running</span></div>` : ""}
              <div class="c-progress-track"><div class="c-progress-indet"></div></div>
            </div>`;
        }
        let val = comp.value;
        let max = comp.max || 100;
        if (comp.bindChecklist && ctx.scenario) {
          const st = getChecklistStats(ctx.scenario, comp.bindChecklist);
          if (st.total > 0) {
            val = st.done;
            max = st.total;
          }
        }
        const pct = Math.max(0, Math.min(100, (val / max) * 100));
        const cap = comp.caption || (comp.label ? `${Math.round(pct)}%` : "");
        return `
          <div class="c-progress-wrap">
            ${comp.label ? `<div class="c-progress-meta"><span class="c-progress-label">${esc(comp.label)}</span><span class="c-progress-val">${esc(cap)}</span></div>` : ""}
            <div class="c-progress-track ${comp.thin ? "thin" : ""}">
              <div class="c-progress-fill ${esc(comp.tone || "accent")}" style="width:${pct}%"></div>
            </div>
          </div>`;
      }

      case "checklist": {
        const rows = comp.items.map((it) => {
          const checked = isChecked(it);
          const cls = [
            "c-check-item",
            checked ? "checked" : "",
            it.interactive ? "interactive" : "readonly"
          ].filter(Boolean).join(" ");
          const dataAttr = it.interactive ? `data-toggle-check="${esc(it.id)}"` : "";
          return `
            <div class="${cls}" ${dataAttr} title="${it.interactive ? "Click to toggle checkbox" : "Managed by agent"}">
              <div class="c-box">${checked ? "✓" : ""}</div>
              <div class="c-check-body">
                <div class="c-check-top">
                  <span class="c-check-label">${esc(it.label)}</span>
                  ${renderBadge(it.badge)}
                </div>
                ${it.detail ? `<div class="c-check-detail">${esc(it.detail)}</div>` : ""}
              </div>
            </div>`;
        }).join("");
        return `<div class="c-checklist">${rows}</div>`;
      }

      case "list": {
        const filterKey = comp.id ? state.choices[`filter:${comp.id}`] : null;
        const filtered = comp.items.filter((it) => {
          if (!filterKey || filterKey.startsWith("All")) return true;
          return it.tag === filterKey;
        });
        if (filtered.length === 0) {
          return `<div style="color:var(--muted);font-size:11.5px;padding:4px 0">No items match “${esc(filterKey)}”.</div>`;
        }
        const rows = filtered.map((it) => {
          const clickAttr = it.draft ? `data-draft="${esc(it.draft)}" data-draft-src="${esc(it.title)}"` : "";
          return `
            <div class="c-list-item ${it.draft ? "clickable" : ""}" ${clickAttr}>
              <span class="c-status-dot ${esc(it.dot || "muted")}"></span>
              <div class="c-list-main">
                <span class="c-list-title ${it.mono ? "mono" : ""}">${esc(it.title)}</span>
                ${it.subtitle ? `<span class="c-list-sub">${esc(it.subtitle)}</span>` : ""}
              </div>
              ${typeof it.spark === "number" ? `<span class="c-spark"><i style="width:${it.spark}%"></i></span>` : ""}
              ${it.value ? `<span class="c-list-val">${esc(it.value)}</span>` : ""}
              ${renderBadge(it.badge)}
            </div>`;
        }).join("");
        return `<div class="c-list">${rows}</div>`;
      }

      case "grid": {
        const colsClass = comp.cols === 3 ? "cols-3" : "";
        const cells = comp.items.map((it) => renderComponent(it, ctx)).join("");
        return `<div class="c-grid ${colsClass}">${cells}</div>`;
      }

      case "metric": {
        return `
          <div class="c-metric">
            <span class="c-metric-label">${esc(comp.label)}</span>
            <div class="c-metric-row">
              <span class="c-metric-val ${esc(comp.tone || "")}">${esc(comp.value)}</span>
              ${comp.delta ? `<span class="badge ${esc(comp.tone || "muted")}">${esc(comp.delta)}</span>` : ""}
            </div>
          </div>`;
      }

      case "kv": {
        const rows = comp.rows.map((r) => {
          let valHtml = "";
          if (r.badge) {
            valHtml = `<span class="c-kv-v">${esc(r.value)} ${renderBadge(r.badge)}</span>`;
          } else if (r.link) {
            valHtml = `<span class="c-kv-v link" data-toast="Opened https://${esc(r.value)}">${esc(r.value)} ↗</span>`;
          } else {
            const copyBtn = r.copy ? `<button type="button" class="c-copy-mini" data-copy="${esc(r.value)}" title="Copy">⧉</button>` : "";
            valHtml = `<span class="c-kv-v ${r.mono ? "mono" : ""}">${esc(r.value)}${copyBtn}</span>`;
          }
          return `<div class="c-kv-row"><span class="c-kv-k">${esc(r.key)}</span>${valHtml}</div>`;
        }).join("");
        return `<div class="c-kv">${rows}</div>`;
      }

      case "callout": {
        const tone = comp.tone || "info";
        const ico = { warning: "▲", danger: "✕", info: "ⓘ", success: "✓" }[tone] || "ⓘ";
        return `
          <div class="c-callout ${esc(tone)}">
            <span class="c-callout-ico">${ico}</span>
            <div>
              ${comp.title ? `<div class="c-callout-title">${esc(comp.title)}</div>` : ""}
              ${comp.text ? `<div class="c-callout-body">${esc(comp.text)}</div>` : ""}
            </div>
          </div>`;
      }

      case "choice": {
        const current = state.choices[comp.id] ?? comp.value ?? comp.options[0];
        const btns = comp.options.map((opt) => {
          const active = opt === current ? "active" : "";
          const listAttr = comp.filtersList ? `data-filter-list="${esc(comp.filtersList)}"` : "";
          return `<button type="button" class="${active}" data-choice-id="${esc(comp.id)}" data-choice-val="${esc(opt)}" ${listAttr}>${esc(opt)}</button>`;
        }).join("");
        return `<div class="c-choice">${btns}</div>`;
      }

      case "toggle": {
        const on = Object.prototype.hasOwnProperty.call(state.toggles, comp.id)
          ? state.toggles[comp.id]
          : !!comp.value;
        return `
          <div class="c-toggle-row" data-toggle-switch="${esc(comp.id)}">
            <span class="c-toggle-label">${esc(comp.label)}</span>
            <span class="c-switch ${on ? "on" : ""}"></span>
          </div>`;
      }

      case "actions": {
        const btns = comp.buttons.map((b) => `
          <button type="button" class="c-btn ${esc(b.tone || "")}" data-draft="${esc(b.draft || "")}" data-draft-src="${esc(b.label)}">
            ${esc(b.label)}
          </button>`).join("");
        return `<div class="c-actions">${btns}</div>`;
      }

      case "group": {
        const key = `grp:${comp.title}`;
        const open = Object.prototype.hasOwnProperty.call(state.folded, key) ? !state.folded[key] : comp.open !== false;
        const inner = renderComponent({ type: "checklist", items: comp.items }, ctx);
        return `
          <div class="c-group ${open ? "open" : ""}">
            <div class="c-group-head" data-fold-key="${esc(key)}">
              <span class="rail-chev" style="${open ? "transform:rotate(90deg)" : ""}">▸</span>
              <span>${esc(comp.title)}</span>
              <span class="c-spacer"></span>
              ${renderBadge(comp.badge)}
            </div>
            <div class="c-group-body">${inner}</div>
          </div>`;
      }

      case "table": {
        const ths = comp.columns.map((c, i) => `<th class="${i > 0 ? "num" : ""}">${esc(c)}</th>`).join("");
        const trs = comp.rows.map((row) => {
          const tds = row.map((cell, i) => {
            if (cell && typeof cell === "object" && cell.badge) {
              return `<td class="num">${renderBadge({ text: cell.badge, tone: cell.tone })}</td>`;
            }
            return `<td class="${i > 0 ? "num" : ""}">${esc(cell)}</td>`;
          }).join("");
          return `<tr>${tds}</tr>`;
        }).join("");
        return `<table class="c-table"><thead><tr>${ths}</tr></thead><tbody>${trs}</tbody></table>`;
      }

      case "log": {
        const lines = comp.lines.map((l) => `<span class="${esc(l.cls || "")}">${esc(l.text)}</span>`).join("\n");
        return `<div class="c-log">${lines}</div>`;
      }

      default:
        return "";
    }
  }

  // ── Section Builders (All return { key, group, label, html }) ─

  function dragAttrs(key, title) {
    return `draggable="true" data-drag-key="${esc(key)}" title="Click to fold · Drag “${esc(title)}” to reorder"`;
  }

  function buildGitHubSection(scenario, asCard) {
    if (!state.visibleSections.github || !scenario.github) return null;
    if (scenario.id === "empty" && state.emptyMode === "bare") return null;

    const foldKey = `${scenario.id}:github`;
    const open = !(state.folded[foldKey] ?? false);
    const wrap = asCard ? "rail-card" : "rail-sec";

    if (scenario.github.branchOnly) {
      const br = scenario.github.branchOnly;
      const html = `
        <div class="${wrap} rail-draggable ${open ? "open" : ""}" data-section-key="github">
          <div class="rail-sec-head" data-fold-key="${esc(foldKey)}" ${dragAttrs("github", "GitHub")}>
            <span class="rail-drag-grip" aria-hidden="true">⋮⋮</span>
            <span class="rail-chev">▸</span>
            <span class="rail-sec-title">GitHub</span>
            <div class="rail-sec-right">${renderBadge({ text: "No PR", tone: "muted" })}</div>
          </div>
          <div class="rail-sec-body">
            <div class="gh-branch-line">
              <span>⎇</span>
              <code>${esc(br.branch)}</code>
              <span>→</span>
              <span>${esc(br.base)}</span>
            </div>
            ${renderComponent({
              type: "stat_strip",
              items: [
                { icon: "↑", label: `${br.ahead} commits ahead`, tone: "accent" },
                { icon: "◫", label: `${br.dirtyFiles} dirty files`, tone: "warning" }
              ]
            }, { scenario })}
            ${renderComponent({
              type: "actions",
              buttons: [
                { label: "+ Open draft PR", tone: "secondary", draft: "Create a draft PR for this worktree branch once ready." }
              ]
            }, { scenario })}
          </div>
        </div>`;
      return { key: "github", group: "insights", label: "GitHub", html };
    }

    const pr = scenario.github.pr;
    if (!pr) return null;

    const ciTone = pr.ciRunning > 0 ? "accent" : pr.ciPassed === pr.ciTotal ? "success" : "danger";
    const commentTone = pr.commentsUnresolved > 0 ? "warning" : "muted";
    const commentLabel = pr.commentsUnresolved > 0
      ? `${pr.commentsTotal} (${pr.commentsUnresolved} open)`
      : `${pr.commentsTotal} comments`;

    const statsHtml = renderComponent({
      type: "stat_strip",
      items: [
        { icon: "●", label: `${pr.commits} commits`, toast: `Inspect ${pr.commits} commits on #${pr.number}` },
        { icon: "💬", label: commentLabel, tone: commentTone, toast: `${pr.commentsTotal} review comments · ${pr.commentsUnresolved} unresolved` },
        { icon: pr.ciRunning ? "◌" : "✓", label: `${pr.ciPassed}/${pr.ciTotal} CI`, tone: ciTone, toast: `${pr.ciPassed} passed · ${pr.ciRunning} running` },
        { icon: "±", label: `+${pr.additions} −${pr.deletions}`, tone: "muted" }
      ]
    }, { scenario });

    const threadsHtml = pr.unresolvedThreads && pr.unresolvedThreads.length
      ? renderComponent({
          type: "list",
          items: pr.unresolvedThreads.map((t) => ({
            title: `${t.author} · ${t.path}`,
            subtitle: t.summary,
            dot: "warning",
            badge: { text: "open", tone: "warning" },
            draft: t.draft
          }))
        }, { scenario })
      : "";

    const html = `
      <div class="${wrap} rail-draggable ${open ? "open" : ""}" data-section-key="github" data-panel-id="github-pr">
        <div class="rail-sec-head" data-fold-key="${esc(foldKey)}" ${dragAttrs("github", "GitHub")}>
          <span class="rail-drag-grip" aria-hidden="true">⋮⋮</span>
          <span class="rail-chev">▸</span>
          <span class="rail-sec-title">GitHub</span>
          <div class="rail-sec-right">
            ${renderBadge({ text: `#${pr.number} · ${pr.state}`, tone: pr.stateTone })}
          </div>
        </div>
        <div class="rail-sec-body">
          <div class="gh-pr-title" data-toast="Opened ${esc(pr.url)}">
            <span style="color:var(--green)">⎇</span>
            <span class="txt">${esc(pr.title)}</span>
            <span style="color:var(--muted);font-size:10px">↗</span>
          </div>
          <div class="gh-branch-line">
            <code>${esc(pr.branch)}</code>
            <span>→ ${esc(pr.base)}</span>
            <span style="margin-left:auto;color:var(--green)">✓ ${esc(pr.mergeable)}</span>
          </div>
          ${statsHtml}
          ${threadsHtml}
        </div>
      </div>`;
    return { key: "github", group: "insights", label: "GitHub", html };
  }

  function buildPanelSection(panel, scenario, asCard) {
    const secKey = `${panel.source}:${panel.id}`;
    const foldKey = `${scenario.id}:panel:${panel.id}`;
    const open = !(state.folded[foldKey] ?? false);
    let badge = panel.badge ? { ...panel.badge } : null;
    if (badge && badge.autoChecklist) {
      const st = getChecklistStats(scenario, badge.autoChecklist);
      badge.text = `${st.done}/${st.total}`;
      badge.tone = st.done === st.total ? "success" : "warning";
    }
    const below = panel.belowHeader ? renderComponent(panel.belowHeader, { scenario }) : "";
    const body = panel.body.map((c) => renderComponent(c, { scenario })).join("");
    const icon = ICONS[panel.icon] || "✦";
    const wrapperCls = asCard ? "rail-card" : "rail-sec";
    const srcTag = panel.source === "mod"
      ? `<span class="src-tag mod">mod</span>`
      : panel.source === "agent"
        ? `<span class="src-tag agent">agent</span>`
        : "";

    const html = `
      <div class="${wrapperCls} rail-draggable ${open ? "open" : ""}" data-section-key="${esc(secKey)}" data-panel-id="${esc(panel.id)}">
        <div class="rail-sec-head" data-fold-key="${esc(foldKey)}" ${dragAttrs(secKey, panel.title)}>
          <span class="rail-drag-grip" aria-hidden="true">⋮⋮</span>
          <span class="rail-chev">▸</span>
          <span class="agent-spark" style="${panel.source === "mod" ? "color:var(--cyan)" : ""}" title="${esc(panel.sourceLabel || "")}">${icon}</span>
          <span class="rail-sec-title agent-title">${esc(panel.title)}</span>
          ${srcTag}
          <div class="rail-sec-right">${renderBadge(badge)}</div>
        </div>
        ${below}
        <div class="rail-sec-body">${body}</div>
      </div>`;
    return { key: secKey, group: "insights", label: panel.title, html };
  }

  function buildSessionSections(scenario) {
    const out = [];
    const b = scenario.builtin || {};

    if (state.visibleSections.plan && b.plan && b.plan.length) {
      const foldKey = `${scenario.id}:plan`;
      const open = !(state.folded[foldKey] ?? true);
      const done = b.plan.filter((p) => p.status === "completed").length;
      const active = b.plan.find((p) => p.status === "in_progress");
      const pct = (done / b.plan.length) * 100;
      const rows = b.plan.map((p) => {
        const ico = p.status === "completed" ? "●" : p.status === "in_progress" ? "◉" : "○";
        const col = p.status === "completed" ? "var(--green)" : p.status === "in_progress" ? "var(--amber)" : "var(--muted)";
        const cls = p.status === "completed" ? "done" : p.status === "in_progress" ? "active" : "";
        return `
          <div class="builtin-row">
            <span class="ico" style="color:${col}">${ico}</span>
            <span class="txt ${cls}">${esc(p.content)}</span>
          </div>`;
      }).join("");
      out.push({
        key: "plan",
        group: "work",
        label: "TODO",
        html: `
          <div class="rail-sec rail-draggable ${open ? "open" : ""}" data-section-key="plan">
            <div class="rail-sec-head" data-fold-key="${esc(foldKey)}" ${dragAttrs("plan", "TODO")}>
              <span class="rail-drag-grip" aria-hidden="true">⋮⋮</span>
              <span class="rail-chev">▸</span>
              <span class="rail-sec-title">TODO</span>
              <div class="rail-sec-right">
                ${!open && active ? `<span class="rail-sec-step">${esc(active.content)}</span>` : ""}
                ${renderBadge({ text: `${done}/${b.plan.length}`, tone: done === b.plan.length ? "success" : "muted" })}
              </div>
            </div>
            <div class="c-progress-track thin"><div class="c-progress-fill success" style="width:${pct}%"></div></div>
            <div class="rail-sec-body">${rows}</div>
          </div>`
      });
    }

    if (state.visibleSections.shells && b.shells && b.shells.length) {
      const foldKey = `${scenario.id}:shells`;
      const open = !(state.folded[foldKey] ?? false);
      const running = b.shells.filter((s) => s.state === "running").length;
      const rows = b.shells.map((s) => `
        <div class="builtin-row" data-toast="Inspect tool call: ${esc(s.label)}">
          <span class="ico" style="color:var(--muted)">›_</span>
          <span class="txt mono">${esc(s.label)}</span>
          ${renderBadge({ text: s.state === "running" ? s.elapsed : "done", tone: s.state === "running" ? "accent" : "success" })}
          ${s.state === "running" ? `<button type="button" class="stop-mini" data-toast="Stopped background shell" title="Stop">■</button>` : ""}
        </div>`).join("");
      out.push({
        key: "shells",
        group: "work",
        label: "Shells",
        html: `
          <div class="rail-sec rail-draggable ${open ? "open" : ""}" data-section-key="shells">
            <div class="rail-sec-head" data-fold-key="${esc(foldKey)}" ${dragAttrs("shells", "Shells")}>
              <span class="rail-drag-grip" aria-hidden="true">⋮⋮</span>
              <span class="rail-chev">▸</span>
              <span class="rail-sec-title">Shells</span>
              <div class="rail-sec-right">${renderBadge({ text: running ? `${running} running` : `${b.shells.length} ended`, tone: running ? "accent" : "muted" })}</div>
            </div>
            <div class="rail-sec-body">${rows}</div>
          </div>`
      });
    }

    if (state.visibleSections.changed && b.changed && b.changed.length) {
      const foldKey = `${scenario.id}:changed`;
      const open = !(state.folded[foldKey] ?? false);
      const rows = b.changed.map((f) => `
        <div class="builtin-row" data-toast="Inspect diff: ${esc(f.path)}">
          <span class="ico" style="color:var(--muted)">◫</span>
          <span class="txt">${esc(f.path.split("/").slice(-2).join("/"))}</span>
          <span class="badge success">+${f.add}</span>
          <span class="badge danger">−${f.del}</span>
        </div>`).join("");
      out.push({
        key: "changed",
        group: "work",
        label: "Changed",
        html: `
          <div class="rail-sec rail-draggable ${open ? "open" : ""}" data-section-key="changed">
            <div class="rail-sec-head" data-fold-key="${esc(foldKey)}" ${dragAttrs("changed", "Changed")}>
              <span class="rail-drag-grip" aria-hidden="true">⋮⋮</span>
              <span class="rail-chev">▸</span>
              <span class="rail-sec-title">Changed</span>
              <div class="rail-sec-right">${renderBadge({ text: `${b.changed.length} files`, tone: "muted" })}</div>
            </div>
            <div class="rail-sec-body">${rows}</div>
          </div>`
      });
    }

    return out;
  }

  function renderEmptyState() {
    const isBare = state.emptyMode === "bare";
    return `
      <div class="rail-empty">
        <div class="rail-empty-ico">◫</div>
        <h4>${isBare ? "Sidebar is open" : "Waiting for activity"}</h4>
        <p>You can show or hide this sidebar anytime with <code>◫</code>, and drag section titles to customize their order.</p>
        <div class="rail-empty-chips">
          <span class="badge muted">GitHub PR</span>
          <span class="badge muted">Greptile</span>
          <span class="badge muted">Agent panels</span>
          <span class="badge muted">Shells</span>
        </div>
        <button type="button" class="rail-empty-toggle" id="toggle-empty-mode">
          ${isBare ? "Preview with worktree branch context" : "Preview completely empty chat (no repo)"}
        </button>
      </div>`;
  }

  function renderCustomizePopover() {
    const defs = [
      ["github", "GitHub PR & branch", "core"],
      ["mods", "Greptile & Studio mods", "mod"],
      ["agent", "Agent MCP panels", "agent"],
      ["plan", "TODO / Plan", "core"],
      ["shells", "Shells & Subagents", "core"],
      ["changed", "Changed files", "core"]
    ];
    const rows = defs.map(([k, label, src]) => {
      const on = !!state.visibleSections[k];
      return `
        <div class="rail-pop-row" data-vis-section="${k}">
          <div>
            <div>${esc(label)}</div>
            <div class="rail-pop-src">${src}</div>
          </div>
          <span class="c-switch ${on ? "on" : ""}"></span>
        </div>`;
    }).join("");
    return `
      <div class="rail-popover ${state.customizeOpen ? "open" : ""}" id="rail-popover">
        <div class="rail-pop-head">Sidebar sections</div>
        ${rows}
        <div class="rail-pop-foot">
          <span>Drag titles to reorder</span>
          <button type="button" class="rail-reset-btn" id="reset-order-btn">Reset order</button>
        </div>
      </div>`;
  }

  // ── Full Window Render ────────────────────────────────────────

  function renderWindow() {
    const scenario = getScenario();

    document.getElementById("win-tab-title").textContent = scenario.tabTitle;
    const dot = document.getElementById("win-live-dot");
    dot.className = "dot-live" + (scenario.busy ? "" : " idle");
    document.getElementById("chat-agent-name").textContent = scenario.agent;
    document.getElementById("chat-status-text").textContent = scenario.status;

    const toggleBtn = document.getElementById("toggle-rail-btn");
    if (toggleBtn) {
      toggleBtn.classList.toggle("active", state.railOpen);
      toggleBtn.title = state.railOpen ? "Hide right sidebar (always available)" : "Show right sidebar (always available)";
    }

    // Messages
    const stream = document.getElementById("chat-stream");
    stream.innerHTML = scenario.messages.map((m) => {
      if (m.role === "user") return `<div class="msg-user">${esc(m.text)}</div>`;
      const paras = m.text.map((p) => `<p>${p}</p>`).join("");
      const note = m.toolNote
        ? `<div class="msg-tool-note"><span class="pill-mini">RAIL</span><span>${esc(m.toolNote)}</span></div>`
        : "";
      return `<div class="msg-agent">${paras}${note}</div>`;
    }).join("");

    // Right rail
    const rail = document.getElementById("chat-rail");
    const grip = document.getElementById("rail-grip");
    rail.style.setProperty("--rail-width", `${state.railWidth}px`);
    rail.style.display = state.railOpen ? "flex" : "none";
    grip.style.display = state.railOpen ? "block" : "none";

    // Build all active sections and apply user's drag-and-drop order
    const asCard = state.variant === "C";
    const rawSections = [];
    const gh = buildGitHubSection(scenario, asCard);
    if (gh) rawSections.push(gh);
    if (state.visibleSections.mods) {
      for (const m of scenario.mods || []) rawSections.push(buildPanelSection(m, scenario, asCard));
    }
    if (state.visibleSections.agent) {
      for (const p of scenario.panels || []) rawSections.push(buildPanelSection(p, scenario, asCard));
    }
    rawSections.push(...buildSessionSections(scenario));

    const ordered = syncSectionOrder(rawSections);

    const topbar = document.getElementById("rail-topbar");
    topbar.innerHTML = `
      <span class="rail-topbar-title">Context <span class="badge muted">${ordered.length}</span></span>
      <div class="rail-topbar-actions">
        <button type="button" class="rail-icon-btn ${state.customizeOpen ? "open" : ""}" id="rail-customize-btn" title="Show/hide sections or reset order">⚙ Sections</button>
        <button type="button" class="rail-icon-btn" id="rail-close-btn" title="Hide sidebar">✕</button>
      </div>
      ${renderCustomizePopover()}`;

    const tabsBar = document.getElementById("rail-tabs-bar");
    const scroll = document.getElementById("rail-scroll");

    if (ordered.length === 0) {
      tabsBar.style.display = "none";
      scroll.innerHTML = renderEmptyState();
    } else if (state.variant === "B") {
      tabsBar.style.display = "flex";
      const insights = ordered.filter((s) => s.group === "insights");
      const work = ordered.filter((s) => s.group === "work");
      const activeTab = state.railTab === "work" ? "work" : "insights";
      tabsBar.innerHTML = `
        <div class="rail-tabs-seg">
          <button type="button" class="${activeTab === "insights" ? "active" : ""}" data-rail-tab="insights">
            <span>✦ Insights</span>
            <span class="badge ${state.unseenAgentUpdate ? "accent" : "purple"}">${insights.length}</span>
          </button>
          <button type="button" class="${activeTab === "work" ? "active" : ""}" data-rail-tab="work">
            <span>Work</span>
            <span class="badge muted">${work.length}</span>
          </button>
        </div>`;
      const list = activeTab === "insights" ? insights : work;
      if (activeTab === "insights") state.unseenAgentUpdate = false;
      scroll.innerHTML = list.length ? list.map((s) => s.html).join(`<div class="rail-divider"></div>`) : renderEmptyState();
    } else if (state.variant === "C") {
      tabsBar.style.display = "none";
      // Preserve user's full cross-section drag order even when cards + flat sections mix
      scroll.innerHTML = ordered.map((s) => s.html).join("") + (scenario.id === "empty" ? renderEmptyState() : "");
    } else {
      // Variant A: Unified calm sections in user's exact drag-and-drop order
      tabsBar.style.display = "none";
      let html = ordered.map((s) => s.html).join(`<div class="rail-divider"></div>`);
      if (scenario.id === "empty") html += renderEmptyState();
      scroll.innerHTML = html;
    }

    document.querySelectorAll("[data-variant-pick]").forEach((el) => {
      el.classList.toggle("active", el.getAttribute("data-variant-pick") === state.variant);
    });
    document.querySelectorAll("[data-scenario-pick]").forEach((el) => {
      el.classList.toggle("active", el.getAttribute("data-scenario-pick") === state.scenarioId);
    });
  }

  // ── Drag-and-Drop Handlers on Section Titles ──────────────────

  function clearDropIndicators() {
    document.querySelectorAll(".rail-draggable.drop-before, .rail-draggable.drop-after").forEach((el) => {
      el.classList.remove("drop-before", "drop-after");
    });
  }

  document.addEventListener("dragstart", (e) => {
    const head = e.target.closest("[data-drag-key]");
    if (!head) return;
    const key = head.getAttribute("data-drag-key");
    state.draggingKey = key;
    state.dropTarget = null;
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", key);
    const sec = head.closest(".rail-draggable");
    if (sec) {
      requestAnimationFrame(() => sec.classList.add("is-dragging"));
    }
  });

  document.addEventListener("dragover", (e) => {
    if (!state.draggingKey) return;
    const targetSec = e.target.closest(".rail-draggable[data-section-key]");
    if (!targetSec) return;
    const targetKey = targetSec.getAttribute("data-section-key");
    if (targetKey === state.draggingKey) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    const rect = targetSec.getBoundingClientRect();
    const pos = e.clientY < rect.top + rect.height / 2 ? "before" : "after";
    clearDropIndicators();
    targetSec.classList.add(pos === "before" ? "drop-before" : "drop-after");
    state.dropTarget = { key: targetKey, pos };
  });

  document.addEventListener("drop", (e) => {
    if (!state.draggingKey || !state.dropTarget) return;
    e.preventDefault();
    const { key: targetKey, pos } = state.dropTarget;
    const moved = reorderSection(state.draggingKey, targetKey, pos);
    const movedKey = state.draggingKey;
    state.draggingKey = null;
    state.dropTarget = null;
    clearDropIndicators();
    if (moved) {
      renderWindow();
      const el = document.querySelector(`.rail-draggable[data-section-key="${CSS.escape(movedKey)}"]`);
      if (el) {
        el.classList.add("flash");
        setTimeout(() => el.classList.remove("flash"), 500);
      }
      showToast("Section order updated (saved to sidebar config)");
    }
  });

  document.addEventListener("dragend", () => {
    state.draggingKey = null;
    state.dropTarget = null;
    clearDropIndicators();
    document.querySelectorAll(".rail-draggable.is-dragging").forEach((el) => {
      el.classList.remove("is-dragging");
    });
  });

  // ── Component Catalog Render ──────────────────────────────────

  function renderCatalog() {
    const grid = document.getElementById("catalog-grid");
    if (!grid) return;
    grid.innerHTML = window.COMPONENT_CATALOG.map((cat, idx) => {
      const inner = cat.preview.map((c) => renderComponent(c, { scenario: null })).join("");
      const jsonStr = JSON.stringify(cat.json, null, 2);
      return `
        <article class="cat-card" data-cat-idx="${idx}">
          <div class="cat-head">
            <span class="cat-name">${esc(cat.name)}</span>
            <span class="cat-type">${esc(cat.type)}</span>
          </div>
          <div class="cat-stage">
            <div class="c-stack">${inner}</div>
          </div>
          <div class="cat-foot">
            <span>${esc(cat.note)}</span>
            <button type="button" class="cat-json-btn" data-toggle-json="${idx}">{ } JSON</button>
          </div>
          <pre class="cat-json">${esc(jsonStr)}</pre>
        </article>`;
    }).join("");
  }

  // ── Live Multi-Source Update Simulation ───────────────────────

  function simulateUpdate() {
    state.simStep++;
    const sc = getScenario();

    if (sc.id === "full") {
      const pr = sc.github.pr;
      const grep = sc.mods[0];
      if (state.simStep % 2 === 1) {
        pr.commits = 15;
        pr.commentsUnresolved = 0;
        pr.ciPassed = 12;
        pr.ciRunning = 0;
        pr.unresolvedThreads = [];
        grep.badge = { text: "5/5", tone: "success" };
        grep.body[0].value = 5;
        grep.body[0].tone = "success";
        grep.body[0].hint = "0 open findings · head c41e82a";
        grep.body[1].items = [
          { title: "All previous findings resolved", subtitle: "Greptile approved head c41e82a", dot: "success", badge: { text: "5/5", tone: "success" } }
        ];
        showToast("Live update: PR #1862 → 15 commits, 0 open comments, 12/12 CI · Greptile 5/5!");
      } else {
        pr.commits = 14;
        pr.commentsUnresolved = 2;
        pr.ciPassed = 11;
        pr.ciRunning = 1;
        pr.unresolvedThreads = [
          { author: "@alex", path: "rail.rs:214", summary: "Keep toggle visible when rail is empty", draft: "Address @alex's comment at rail.rs:214." },
          { author: "@mira", path: "protocol.rs:88", summary: "Default new Change variant for older iOS", draft: "Address @mira's comment at protocol.rs:88." }
        ];
        grep.badge = { text: "4/5", tone: "warning" };
        grep.body[0].value = 4;
        grep.body[0].tone = "warning";
        grep.body[0].hint = "1 P1 · 1 P2 open";
        grep.body[1].items = [
          { title: "UI thread file read on icon cache miss", subtitle: "rail.rs:312 · P1 · open", dot: "danger", badge: { text: "P1", tone: "danger" }, draft: "Fix Greptile P1 at rail.rs:312." },
          { title: "Guard panel patch against stale seq", subtitle: "change.rs:142 · P2 · open", dot: "warning", badge: { text: "P2", tone: "warning" }, draft: "Fix Greptile P2 at change.rs:142." }
        ];
        showToast("Reset to 4/5 + 2 open comments to replay");
      }
    } else if (sc.id === "empty") {
      state.emptyMode = state.emptyMode === "branch" ? "bare" : "branch";
      showToast(state.emptyMode === "bare" ? "Showing bare empty chat (toggle still works!)" : "Showing branch-only context before any PR or shell");
    } else if (sc.id === "pipeline") {
      const panel = sc.panels[0];
      const prog = panel.belowHeader;
      prog.value = prog.value < prog.max ? prog.value + 1 : 7;
      panel.badge.textContent = `${prog.value}/${prog.max}`;
      panel.badge.tone = prog.value === prog.max ? "success" : "accent";
      const log = panel.body.find((c) => c.type === "log");
      if (log) {
        log.lines.push({ text: `PASS sheprd-remote::step_${state.simStep} (${12 + (state.simStep * 7) % 35}ms)`, cls: "ok" });
        if (log.lines.length > 4) log.lines.shift();
      }
      showToast(`Agent called rail_patch("migration") → ${prog.value}/${prog.max}`);
    } else {
      const m = sc.panels[0].body[0].items[0];
      m.value = state.simStep % 2 ? "17.4ms" : "18.1ms";
      m.delta = state.simStep % 2 ? "−44%" : "−42%";
      showToast(`Agent called rail_patch("perf-dash") → Frame p95 ${m.value}`);
    }

    if (state.variant === "B" && state.railTab === "work") {
      state.unseenAgentUpdate = true;
    }

    renderWindow();
    document.querySelectorAll("[data-panel-id]").forEach((el) => {
      el.classList.add("flash");
      setTimeout(() => el.classList.remove("flash"), 650);
    });
  }

  // ── Click Event Delegation ────────────────────────────────────

  document.addEventListener("click", (e) => {
    if (e.target.closest("#rail-customize-btn")) {
      state.customizeOpen = !state.customizeOpen;
      renderWindow();
      return;
    }
    if (e.target.closest("#rail-close-btn")) {
      state.railOpen = false;
      state.customizeOpen = false;
      renderWindow();
      showToast("Sidebar hidden — click ◫ in header anytime to reopen");
      return;
    }
    if (e.target.closest("#reset-order-btn")) {
      state.sectionOrder = [];
      state.customizeOpen = false;
      renderWindow();
      showToast("Restored default section order");
      return;
    }
    const vis = e.target.closest("[data-vis-section]");
    if (vis) {
      const k = vis.getAttribute("data-vis-section");
      state.visibleSections[k] = !state.visibleSections[k];
      renderWindow();
      return;
    }
    if (state.customizeOpen && !e.target.closest("#rail-popover")) {
      state.customizeOpen = false;
      renderWindow();
    }

    if (e.target.closest("#toggle-empty-mode")) {
      state.emptyMode = state.emptyMode === "branch" ? "bare" : "branch";
      renderWindow();
      return;
    }

    const fold = e.target.closest("[data-fold-key]");
    if (fold) {
      const k = fold.getAttribute("data-fold-key");
      const currentlyOpen = fold.parentElement.classList.contains("open");
      state.folded[k] = currentlyOpen;
      renderWindow();
      return;
    }

    const chk = e.target.closest("[data-toggle-check]");
    if (chk) {
      const id = chk.getAttribute("data-toggle-check");
      state.checks[id] = !chk.classList.contains("checked");
      renderWindow();
      renderCatalog();
      return;
    }

    const ch = e.target.closest("[data-choice-id]");
    if (ch) {
      const id = ch.getAttribute("data-choice-id");
      const val = ch.getAttribute("data-choice-val");
      const listId = ch.getAttribute("data-filter-list");
      state.choices[id] = val;
      if (listId) state.choices[`filter:${listId}`] = val;
      renderWindow();
      renderCatalog();
      return;
    }

    const sw = e.target.closest("[data-toggle-switch]");
    if (sw) {
      const id = sw.getAttribute("data-toggle-switch");
      state.toggles[id] = !sw.querySelector(".c-switch").classList.contains("on");
      renderWindow();
      renderCatalog();
      return;
    }

    const draft = e.target.closest("[data-draft]");
    if (draft) {
      const txt = draft.getAttribute("data-draft");
      if (txt) draftPrompt(txt, draft.getAttribute("data-draft-src"));
      return;
    }

    const cp = e.target.closest("[data-copy]");
    if (cp) {
      const val = cp.getAttribute("data-copy");
      navigator.clipboard?.writeText(val).catch(() => {});
      showToast(`Copied “${val}”`);
      return;
    }

    const tst = e.target.closest("[data-toast]");
    if (tst) {
      showToast(tst.getAttribute("data-toast"));
      return;
    }

    const tab = e.target.closest("[data-rail-tab]");
    if (tab) {
      state.railTab = tab.getAttribute("data-rail-tab");
      renderWindow();
      return;
    }

    const vPick = e.target.closest("[data-variant-pick]");
    if (vPick) {
      state.variant = vPick.getAttribute("data-variant-pick");
      renderWindow();
      return;
    }

    const sPick = e.target.closest("[data-scenario-pick]");
    if (sPick) {
      state.scenarioId = sPick.getAttribute("data-scenario-pick");
      document.getElementById("draft-banner")?.classList.remove("show");
      const inp = document.getElementById("composer-input");
      if (inp) inp.value = "";
      renderWindow();
      return;
    }

    const jBtn = e.target.closest("[data-toggle-json]");
    if (jBtn) {
      jBtn.closest(".cat-card")?.classList.toggle("show-json");
      return;
    }
  });

  document.getElementById("theme-toggle")?.addEventListener("click", () => {
    state.theme = state.theme === "dark" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", state.theme);
  });

  document.getElementById("rail-width")?.addEventListener("input", (e) => {
    state.railWidth = Number(e.target.value);
    document.getElementById("rail-width-val").textContent = `${state.railWidth}px`;
    renderWindow();
  });

  document.getElementById("toggle-rail-btn")?.addEventListener("click", () => {
    state.railOpen = !state.railOpen;
    state.customizeOpen = false;
    renderWindow();
    showToast(state.railOpen ? "Right sidebar shown" : "Right sidebar hidden");
  });

  document.getElementById("sim-tick-btn")?.addEventListener("click", simulateUpdate);

  document.getElementById("draft-clear")?.addEventListener("click", () => {
    document.getElementById("composer-input").value = "";
    document.getElementById("draft-banner").classList.remove("show");
  });

  document.documentElement.setAttribute("data-theme", state.theme);
  renderWindow();
  renderCatalog();
})();
