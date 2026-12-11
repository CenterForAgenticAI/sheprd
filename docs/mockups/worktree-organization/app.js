(() => {
  const DATA = window.MOCKUP_DATA;
  const clone = (v) => JSON.parse(JSON.stringify(v));

  const state = {
    scenario: "default", // default | collapsed | narrow | exclude-android | auto-cluster | flat
    sidebarWidth: 278,
    elideDup: true,
    showTagBar: true,
    tags: clone(DATA.initialTags),
    folders: clone(DATA.initialFolders),
    worktrees: clone(DATA.initialWorktrees),
    selectedWtId: "wt-android-session",
    filterInclude: new Set(),
    filterExclude: new Set(),
    autoDiscover: true,
    simIndex: 0,
    dragWtId: null,
    toast: null,
    recentGroupedIds: new Set(),
    // Final 3 confirmation decisions
    decisions: {
      shrink_folder: "keep_until_empty",
      manual_override: "pin_placement",
      filter_bar_placement: "toggle_strip",
    },
    logs: [
      {
        title: "Auto-grouped 6 worktrees → 📁 android (F1)",
        time: "just now",
        cmd: "sheprd worktree folder set android --match 'android/**'",
        reason: "Cluster reached min=3 (6 matching android/** worktrees). Redundant 'android' pill hidden inside folder.",
      },
      {
        title: "Attached T1 pills across framework / sheprd",
        time: "2m ago",
        cmd: "sheprd labels add android fleet --worktree",
        reason: "Pinned tags (android, ios, macos, linux) prioritized; auto-discovered ui/chat/fleet/memory; filtered out 'wip'.",
      },
    ],
  };

  const $ = (id) => document.getElementById(id);
  const esc = (s) =>
    String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

  function tagById(id) {
    return state.tags.find((t) => t.id === id);
  }

  function activeTags() {
    // Pinned (user) tags sort ahead of auto-discovered tags for T1 inline priority
    return state.tags
      .filter((t) => !t.blocked && (t.origin === "user" || state.autoDiscover))
      .sort((a, b) => (a.origin === b.origin ? 0 : a.origin === "user" ? -1 : 1));
  }

  function visibleTagsForWorktree(wt, insideFolderId) {
    const allowed = new Map(activeTags().map((t, i) => [t.id, i]));
    return wt.tags
      .filter((id) => {
        if (!allowed.has(id)) return false;
        if (state.elideDup && insideFolderId && id === insideFolderId) return false;
        return true;
      })
      .sort((a, b) => allowed.get(a) - allowed.get(b));
  }

  function matchesFilter(wt) {
    const wtTags = new Set(visibleTagsForWorktree(wt, null));
    for (const ex of state.filterExclude) {
      if (wtTags.has(ex)) return false;
    }
    if (state.filterInclude.size === 0) return true;
    for (const inc of state.filterInclude) {
      if (wtTags.has(inc)) return true;
    }
    return false;
  }

  function renderPill(tagId, compactDot = false) {
    const t = tagById(tagId);
    if (!t) return "";
    if (compactDot) {
      return `<span class="tag-dot dot-${t.color}" title="Tag: ${esc(t.label)}"></span>`;
    }
    return `<span class="tag-pill micro hue-${t.color}">${esc(t.label)}</span>`;
  }

  function renderDots(kind) {
    return kind === "busy"
      ? `<span class="wt-dots busy" title="Agent active">::</span>`
      : `<span class="wt-dots" title="Idle">··</span>`;
  }

  // ── Apply quick scenarios ─────────────────────────────────────
  function applyScenario(name) {
    state.scenario = name;
    state.folders = clone(DATA.initialFolders);
    state.worktrees = clone(DATA.initialWorktrees);
    state.filterInclude.clear();
    state.filterExclude.clear();
    state.toast = null;
    state.recentGroupedIds.clear();
    state.sidebarWidth = 278;

    if (name === "collapsed") {
      state.folders[0].collapsed = true;
    } else if (name === "narrow") {
      state.sidebarWidth = 225;
    } else if (name === "exclude-android") {
      state.showTagBar = true;
      state.filterExclude.add("android");
      state.toast = { text: "Filter active: hiding all 'android' worktrees (6 hidden)", undoSnapshot: null };
    } else if (name === "auto-cluster") {
      const undoSnapshot = { folders: clone(state.folders), worktrees: clone(state.worktrees) };
      ensureFolder("chat", true);
      const chatIds = ["wt-chat-html", "wt-text-shortcuts", "wt-bottom-input"];
      for (const id of chatIds) {
        const w = state.worktrees.find((x) => x.id === id);
        if (w) w.folder = "chat";
      }
      state.recentGroupedIds = new Set(chatIds);
      groupingToast('✦ Auto-grouped 3 worktrees into "chat" (min=3)', undoSnapshot);
      pushLog(
        '3rd chat worktree triggered auto-folder → 📁 chat',
        "sheprd worktree organize --auto --min-cluster 3",
        "chat html, text shortcuts, and bottom message text input reached min=3."
      );
    }

    syncScenarioUI();
    renderPlayground();
  }

  function syncScenarioUI() {
    document.querySelectorAll("#scenario-strip [data-scen]").forEach((b) => {
      b.classList.toggle("active", b.dataset.scen === state.scenario);
    });
    document.querySelectorAll("#pg-width-seg [data-width]").forEach((b) => {
      b.classList.toggle("active", Number(b.dataset.width) === state.sidebarWidth);
    });
    const frame = $("sheprd-frame");
    frame.style.setProperty("--sb-width", `${state.sidebarWidth}px`);
    frame.classList.toggle("is-narrow", state.sidebarWidth <= 230);
    syncFilterToggle();
  }

  // The header button follows the chosen filter placement: a # strip toggle,
  // a 🔍 search popover opener, or disabled when the strip is always shown.
  function syncFilterToggle() {
    const btn = $("sb-filter-toggle");
    const placement = state.decisions.filter_bar_placement;
    const always = placement === "always_visible";
    btn.textContent = placement === "search_popover" ? "🔍" : "#";
    btn.title = always
      ? "Tag filters are always visible while ≥2 tags are in use"
      : placement === "search_popover"
        ? "Search · tag filters"
        : "Toggle tag filter strip";
    btn.disabled = always;
    btn.classList.toggle("active", !always && state.showTagBar);
  }

  // ── Section 01: Tag Filter Bar ────────────────────────────────
  function renderTagBar() {
    const bar = $("pg-tag-bar");
    const placement = state.decisions.filter_bar_placement;
    const hasActiveFilter = state.filterInclude.size > 0 || state.filterExclude.size > 0;
    const tags = activeTags();
    const counts = {};
    for (const wt of state.worktrees) {
      for (const tid of wt.tags) counts[tid] = (counts[tid] || 0) + 1;
    }
    const tagsInUse = tags.filter((t) => counts[t.id] > 0).length;

    let visible;
    if (placement === "always_visible") visible = tagsInUse >= 2 || hasActiveFilter;
    else if (placement === "search_popover") visible = state.showTagBar || hasActiveFilter;
    else visible = state.showTagBar;
    const show = state.scenario !== "flat" && visible;
    syncFilterToggle();
    bar.classList.toggle("as-popover", placement === "search_popover");
    bar.classList.toggle("hidden", !show);
    if (!show) return;

    const pillsHtml = tags
      .map((t) => {
        const inc = state.filterInclude.has(t.id);
        const exc = state.filterExclude.has(t.id);
        const cls = inc ? "included" : exc ? "excluded" : "";
        const prefix = exc ? "−" : "";
        const c = counts[t.id] || 0;
        return `<button type="button" class="filter-pill ${cls}" data-tag-filter="${esc(t.id)}" title="Click to include · Right-click or Shift+click to exclude">
          <span class="dot dot-${t.color}"></span>
          <span>${prefix}${esc(t.label)}</span>
          <span class="cnt">${c}</span>
        </button>`;
      })
      .join("");

    const hasFilter = state.filterInclude.size > 0 || state.filterExclude.size > 0;
    const clearHtml = hasFilter ? `<button type="button" class="filter-clear" id="clear-tag-filters">Clear</button>` : "";
    bar.innerHTML = pillsHtml + clearHtml;

    bar.querySelectorAll("[data-tag-filter]").forEach((btn) => {
      const tid = btn.dataset.tagFilter;
      btn.addEventListener("click", (e) => {
        if (e.shiftKey) toggleExclude(tid);
        else toggleInclude(tid);
      });
      btn.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        toggleExclude(tid);
      });
    });

    const clearBtn = $("clear-tag-filters");
    if (clearBtn) {
      clearBtn.addEventListener("click", () => {
        state.filterInclude.clear();
        state.filterExclude.clear();
        renderPlayground();
      });
    }
  }

  function toggleInclude(tid) {
    state.filterExclude.delete(tid);
    if (state.filterInclude.has(tid)) state.filterInclude.delete(tid);
    else state.filterInclude.add(tid);
    renderPlayground();
  }

  function toggleExclude(tid) {
    state.filterInclude.delete(tid);
    if (state.filterExclude.has(tid)) state.filterExclude.delete(tid);
    else state.filterExclude.add(tid);
    renderPlayground();
  }

  // ── Section 01: Sidebar Tree (F1 + T1) ────────────────────────
  function renderWorktreeRow(wt, insideFolderId) {
    const isFlat = state.scenario === "flat";
    const visTags = isFlat ? [] : visibleTagsForWorktree(wt, insideFolderId);
    const selected = wt.id === state.selectedWtId ? "selected" : "";
    const pulse = state.recentGroupedIds.has(wt.id) ? "just-grouped" : "";
    const isNarrow = state.sidebarWidth <= 230;

    let inlinePills = "";
    if (visTags.length > 0) {
      // Narrow fallback: when both narrow sidebar & PR badge exist, compress pill to crisp dot so PR never clips
      if (isNarrow && wt.pr) {
        inlinePills = visTags.slice(0, 2).map((id) => renderPill(id, true)).join("");
      } else {
        const cap = wt.pr ? 1 : isNarrow ? 1 : 2;
        inlinePills = visTags.slice(0, cap).map((id) => renderPill(id, false)).join("");
        if (visTags.length > cap) {
          inlinePills += `<span class="tag-pill micro hue-slate">+${visTags.length - cap}</span>`;
        }
      }
    }

    const pinHtml = wt.manualPin ? `<span class="wt-pin-badge" title="Manually placed (pinned against auto-regroup)">📌</span>` : "";
    const prHtml = wt.pr ? `<span class="wt-pr ${wt.prTone || "blue"}">${esc(wt.pr)}</span>` : "";
    const portsHtml = wt.ports.length ? `<div class="wt-sub"><span>⊕ ${esc(wt.ports.join(" "))}</span></div>` : "";

    return `
      <div class="wt-wrap">
        <div class="wt-row ${selected} ${pulse}" draggable="true" data-wt-id="${esc(wt.id)}">
          <div class="wt-main">
            ${renderDots(wt.dots)}
            <span class="wt-name" title="${esc(wt.name)}">${esc(wt.name)}</span>
            <span class="wt-right">
              ${pinHtml}
              ${inlinePills}
              ${prHtml}
              <button type="button" class="wt-more-btn" data-wt-menu="${esc(wt.id)}" title="Move folder or edit tags">⋯</button>
            </span>
          </div>
          ${portsHtml}
        </div>
      </div>`;
  }

  function renderTree() {
    const tree = $("pg-tree");
    const isFlat = state.scenario === "flat";
    const filtered = state.worktrees.filter(matchesFilter);

    const localHtml = `
      <div class="host-row">
        <span>▾</span><span>▭ Local</span>
        <span class="host-stats">41% · 71% <span class="online-dot"></span></span>
      </div>
      ${DATA.localSpaces
        .slice(0, 3)
        .map(
          (s) => `<div class="static-row">
            <span class="static-dot">·</span>
            ${s.avatar ? `<span class="mini-ava ${s.avatar}">●</span>` : ""}
            <span>${esc(s.name)}</span>
          </div>`
        )
        .join("")}`;

    let sheprdChildrenHtml = "";
    if (isFlat) {
      sheprdChildrenHtml = filtered.map((wt) => renderWorktreeRow(wt, null)).join("");
    } else {
      const hasActiveFilter = state.filterInclude.size > 0 || state.filterExclude.size > 0;
      const folderBlocks = state.folders
        .map((folder) => {
          const members = filtered.filter((w) => w.folder === folder.id);
          if (hasActiveFilter && members.length === 0) return "";
          const busyCount = members.filter((w) => w.dots === "busy").length;
          const prCount = members.filter((w) => w.pr).length;
          const chev = folder.collapsed ? "▸" : "▾";
          const summaryBits = [];
          if (folder.collapsed && busyCount > 0) {
            summaryBits.push(`<span class="attn-dot" title="${busyCount} active agents"></span>`);
            summaryBits.push(`<span class="wt-dots busy" style="width:auto">::${busyCount}</span>`);
          }
          if (folder.collapsed && prCount > 0) summaryBits.push(`<span>${prCount} PR</span>`);
          summaryBits.push(`<span class="vfolder-count">${members.length}</span>`);

          return `
            <div class="vfolder-block">
              <div class="vfolder-row" data-folder-toggle="${esc(folder.id)}" data-drop-folder="${esc(folder.id)}">
                <span class="vfolder-chev">${chev}</span>
                <span class="vfolder-icon">📁</span>
                <span class="vfolder-name">${esc(folder.name)}</span>
                ${folder.auto ? `<span class="vfolder-auto" title="Auto-grouped by agent">✦</span>` : ""}
                <span class="vfolder-summary">${summaryBits.join("")}</span>
              </div>
              <div class="vfolder-children ${folder.collapsed ? "collapsed" : ""}">
                ${
                  members.length
                    ? members.map((wt) => renderWorktreeRow(wt, folder.id)).join("")
                    : `<div class="static-row" style="padding-left:10px;opacity:0.65;">Drop worktrees here</div>`
                }
              </div>
            </div>`;
        })
        .join("");

      const ungrouped = filtered.filter((w) => !w.folder);
      const ungroupedHtml = ungrouped.map((wt) => renderWorktreeRow(wt, null)).join("");
      const dropUngroup = `<div class="ungroup-drop" data-drop-ungroup="1">Drop here to ungroup &amp; pin at root</div>`;
      sheprdChildrenHtml = folderBlocks + ungroupedHtml + dropUngroup;
    }

    if (!filtered.length) {
      sheprdChildrenHtml = `<div class="static-row" style="padding:10px;color:var(--sb-muted);">No worktrees match active tag filters.</div>`;
    }

    const otherReposHtml = DATA.otherFrameworkRepos
      .map(
        (r) => `<div class="static-row">
          <span class="static-dot">··</span>
          <span class="mini-ava ${r.avatar}">●</span>
          <span>${esc(r.name)}</span>
        </div>`
      )
      .join("");

    tree.innerHTML = `
      ${localHtml}
      <div class="host-row" style="margin-top:6px;">
        <span>▾</span><span>⁘ framework</span>
        <span class="host-stats">2% · 19% <span class="online-dot"></span></span>
      </div>
      <div class="repo-row" data-drop-ungroup="1">
        <span class="wt-dots">··</span>
        <span class="mini-ava sheprd">🐾</span>
        <span>sheprd</span>
        <span class="repo-meta">
          ${isFlat ? "" : `<button type="button" class="repo-organize-btn" id="inline-organize-btn" title="Auto-group worktrees with agent">✦ Organize</button>`}
          <span>↓7 ▾</span>
        </span>
      </div>
      <div class="repo-children">${sheprdChildrenHtml}</div>
      <div style="margin-top:4px;">${otherReposHtml}</div>
    `;

    bindTreeEvents();
  }

  function bindTreeEvents() {
    const tree = $("pg-tree");
    const sb = $("pg-sidebar");

    const orgBtn = $("inline-organize-btn");
    if (orgBtn) {
      orgBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        runAgentAutoGroup();
      });
    }

    tree.querySelectorAll("[data-folder-toggle]").forEach((el) => {
      el.addEventListener("click", () => {
        const f = state.folders.find((x) => x.id === el.dataset.folderToggle);
        if (f) {
          f.collapsed = !f.collapsed;
          renderTree();
          renderInspector();
        }
      });
    });

    tree.querySelectorAll("[data-wt-id]").forEach((el) => {
      const wtId = el.dataset.wtId;
      el.addEventListener("click", () => {
        state.selectedWtId = wtId;
        renderTree();
        renderInspector();
      });
      el.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        openRowPopover(wtId, e.clientX, e.clientY);
      });

      el.addEventListener("dragstart", (e) => {
        state.dragWtId = wtId;
        sb.classList.add("is-dragging");
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", wtId);
      });
      el.addEventListener("dragend", () => {
        state.dragWtId = null;
        sb.classList.remove("is-dragging");
        tree.querySelectorAll(".drag-over").forEach((n) => n.classList.remove("drag-over"));
      });

      el.addEventListener("dragover", (e) => {
        if (!state.dragWtId || state.dragWtId === wtId) return;
        e.preventDefault();
        el.classList.add("drag-over");
      });
      el.addEventListener("dragleave", () => el.classList.remove("drag-over"));
      el.addEventListener("drop", (e) => {
        e.preventDefault();
        el.classList.remove("drag-over");
        const src = state.worktrees.find((w) => w.id === state.dragWtId);
        const dst = state.worktrees.find((w) => w.id === wtId);
        if (!src || !dst || src.id === dst.id) return;
        if (dst.folder) {
          moveWorktreeToFolder(src.id, dst.folder, "manual");
        } else {
          const shared = src.tags.find((t) => dst.tags.includes(t)) || "custom";
          ensureFolder(shared, false);
          moveWorktreeToFolder(dst.id, shared, "manual");
          moveWorktreeToFolder(src.id, shared, "manual");
        }
      });
    });

    tree.querySelectorAll("[data-drop-folder]").forEach((el) => {
      const fid = el.dataset.dropFolder;
      el.addEventListener("dragover", (e) => {
        if (!state.dragWtId) return;
        e.preventDefault();
        el.classList.add("drag-over");
      });
      el.addEventListener("dragleave", () => el.classList.remove("drag-over"));
      el.addEventListener("drop", (e) => {
        e.preventDefault();
        el.classList.remove("drag-over");
        if (state.dragWtId) moveWorktreeToFolder(state.dragWtId, fid, "manual");
      });
    });

    tree.querySelectorAll("[data-drop-ungroup]").forEach((el) => {
      el.addEventListener("dragover", (e) => {
        if (!state.dragWtId) return;
        e.preventDefault();
        el.classList.add("drag-over");
      });
      el.addEventListener("dragleave", () => el.classList.remove("drag-over"));
      el.addEventListener("drop", (e) => {
        e.preventDefault();
        el.classList.remove("drag-over");
        if (state.dragWtId) moveWorktreeToFolder(state.dragWtId, null, "manual");
      });
    });

    tree.querySelectorAll("[data-wt-menu]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        const rect = btn.getBoundingClientRect();
        openRowPopover(btn.dataset.wtMenu, rect.right + 4, rect.top);
      });
    });
  }

  function ensureFolder(name, auto = false) {
    const id = name.toLowerCase().trim();
    let f = state.folders.find((x) => x.id === id);
    if (!f) {
      const t = tagById(id);
      f = { id, name: id, color: t ? t.color : "blue", auto, collapsed: false };
      state.folders.push(f);
    }
    return f;
  }

  function moveWorktreeToFolder(wtId, folderId, source) {
    const wt = state.worktrees.find((w) => w.id === wtId);
    if (!wt) return;
    if (state.scenario === "flat") {
      state.scenario = "default";
      syncScenarioUI();
    }
    const prevFolder = wt.folder;
    wt.folder = folderId;
    // manualPlaced: the user put it here, so automatic passes never move it.
    // manualPin: it also survives ✦ Organize (the "pin placement" choice).
    wt.manualPlaced = source === "manual";
    wt.manualPin = wt.manualPlaced && state.decisions.manual_override === "pin_placement";
    state.recentGroupedIds = new Set([wtId]);

    if (folderId) {
      const f = state.folders.find((x) => x.id === folderId);
      if (f) f.collapsed = false;
    }

    // Handle shrink rule if previous folder emptied or <= 1
    if (prevFolder && prevFolder !== folderId) {
      const rem = state.worktrees.filter((w) => w.folder === prevFolder);
      if (rem.length === 0) {
        state.folders = state.folders.filter((f) => f.id !== prevFolder);
      } else if (rem.length === 1 && state.decisions.shrink_folder === "dissolve_at_one") {
        rem[0].folder = null;
        state.folders = state.folders.filter((f) => f.id !== prevFolder);
      }
    }

    pushLog(
      folderId ? `Moved "${wt.name}" → 📁 ${folderId}` : `Ungrouped "${wt.name}"${wt.manualPin ? " (pinned)" : ""}`,
      folderId
        ? `sheprd worktree folder set ${folderId} --worktree "${wt.name}"`
        : `sheprd worktree folder clear --worktree "${wt.name}"${wt.manualPin ? " --pin" : ""}`,
      source === "manual"
        ? wt.manualPin
          ? "Manual placement pinned — auto-grouping won't move it back."
          : "Manual placement (re-groupable via ✦ Organize)."
        : "Automatic agent organization."
    );
    renderPlayground();
  }

  // Folder membership and tags, ignoring view-only state such as collapse.
  function layoutSig() {
    return JSON.stringify({
      folders: state.folders.map((f) => [f.id, f.name, f.color, f.auto]),
      worktrees: state.worktrees.map((w) => [w.id, w.name, w.folder, w.manualPin, w.manualPlaced, w.tags]),
    });
  }

  // Undo for a grouping restores `undoSnapshot`; it is only offered while the
  // layout still matches what the grouping produced, so it never drops later edits.
  function groupingToast(text, undoSnapshot) {
    state.toast = { text, undoSnapshot, afterSig: layoutSig() };
  }

  function renderToast() {
    const slot = $("pg-toast");
    if (state.toast && state.toast.undoSnapshot && state.toast.afterSig !== layoutSig()) {
      state.toast = null;
    }
    if (!state.toast) {
      slot.innerHTML = "";
      return;
    }
    slot.innerHTML = `
      <div class="sb-toast">
        <span class="sb-toast-text">${esc(state.toast.text)}</span>
        ${state.toast.undoSnapshot ? `<button type="button" class="sb-toast-btn" id="toast-undo">Undo</button>` : ""}
        <button type="button" class="sb-toast-btn" id="toast-close">✕</button>
      </div>`;

    const undo = $("toast-undo");
    if (undo) {
      undo.addEventListener("click", () => {
        const snap = state.toast.undoSnapshot;
        state.folders = snap.folders;
        state.worktrees = snap.worktrees;
        state.toast = null;
        renderPlayground();
      });
    }
    $("toast-close").addEventListener("click", () => {
      state.toast = null;
      renderToast();
    });
  }

  function pushLog(title, cmd, reason) {
    state.logs.unshift({ title, time: "just now", cmd, reason });
    if (state.logs.length > 8) state.logs.pop();
  }

  function runAgentAutoGroup() {
    const undoSnapshot = { folders: clone(state.folders), worktrees: clone(state.worktrees) };
    if (state.scenario === "flat") {
      state.scenario = "default";
      syncScenarioUI();
    }

    const respectPin = state.decisions.manual_override === "pin_placement";
    const groups = {};
    for (const w of state.worktrees) {
      if (w.folder) continue;
      if (respectPin && w.manualPin) continue;
      if (w.suggestedFolder) {
        (groups[w.suggestedFolder] = groups[w.suggestedFolder] || []).push(w);
      }
    }

    const moved = [];
    const createdNames = [];
    for (const [gName, items] of Object.entries(groups)) {
      const existing = state.folders.find((f) => f.id === gName);
      if (existing || items.length >= 3) {
        ensureFolder(gName, true);
        createdNames.push(`${gName} (${items.length})`);
        for (const w of items) {
          w.folder = gName;
          w.manualPin = false;
          w.manualPlaced = false;
          moved.push(w.id);
        }
      }
    }

    if (moved.length > 0) {
      groupingToast(`✦ Grouped ${createdNames.join(", ")}`, undoSnapshot);
      pushLog(
        `Agent organized ${moved.length} worktrees`,
        "sheprd worktree organize --auto --min-cluster 3",
        `Grouped ${createdNames.join(", ")}. Clusters <3 (like platform: 2) and pinned rows stay untouched.`
      );
    } else {
      state.toast = { text: "✦ Everything meeting min=3 is already grouped.", undoSnapshot: null };
    }

    state.recentGroupedIds = new Set(moved);
    renderPlayground();
  }

  function simulateAgentWorktree() {
    const tpl = DATA.agentQueue[state.simIndex % DATA.agentQueue.length];
    state.simIndex += 1;
    const newWt = clone(tpl);
    newWt.id = `${tpl.id}-${state.simIndex}`;
    if (state.simIndex > DATA.agentQueue.length) newWt.name = `${tpl.name} #${state.simIndex}`;
    // Like ✦ Organize, a worktree whose folder already exists joins it directly.
    if (!newWt.folder && newWt.suggestedFolder && state.folders.some((f) => f.id === newWt.suggestedFolder)) {
      newWt.folder = newWt.suggestedFolder;
    }
    if (newWt.folder) ensureFolder(newWt.folder, true);

    state.worktrees.unshift(newWt);
    state.selectedWtId = newWt.id;
    state.recentGroupedIds = new Set([newWt.id]);
    pushLog(`Agent spawned "${newWt.name}"`, tpl.cli, tpl.reason);

    // A root worktree that completes a min=3 cluster forms its folder at once;
    // Undo keeps the new worktree and reverts only the grouping.
    const cluster = newWt.folder || !newWt.suggestedFolder
      ? []
      : state.worktrees.filter(
          (w) => !w.folder && !w.manualPlaced && w.suggestedFolder === newWt.suggestedFolder
        );
    if (cluster.length >= 3) {
      const undoSnapshot = { folders: clone(state.folders), worktrees: clone(state.worktrees) };
      const folder = ensureFolder(newWt.suggestedFolder, true);
      for (const w of cluster) {
        w.folder = folder.id;
        w.manualPin = false;
        w.manualPlaced = false;
      }
      state.recentGroupedIds = new Set(cluster.map((w) => w.id));
      groupingToast(`✦ Agent created "${newWt.name}" → auto-grouped ${cluster.length} into 📁 ${folder.id} (min=3)`, undoSnapshot);
      pushLog(
        `${folder.id} cluster reached min=3 → auto-folder 📁 ${folder.id}`,
        `sheprd worktree folder set ${folder.id} --match-suggested`,
        `${cluster.length} worktrees suggested for ${folder.id} reached min=3.`
      );
    } else {
      const place = newWt.folder
        ? `into 📁 ${newWt.folder}`
        : `at root (${cluster.length} of min=3)`;
      state.toast = { text: `✦ Agent created "${newWt.name}" ${place}`, undoSnapshot: null };
    }
    renderPlayground();
  }

  // ── Inspector Pane ────────────────────────────────────────────
  function renderInspector() {
    const wt = state.worktrees.find((w) => w.id === state.selectedWtId) || state.worktrees[0];
    const folderCount = state.folders.length;
    const groupedCount = state.worktrees.filter((w) => w.folder).length;
    const visibleRows = state.folders.reduce((acc, f) => {
      const m = state.worktrees.filter((w) => w.folder === f.id).length;
      return acc + 1 + (f.collapsed ? 0 : m);
    }, state.worktrees.filter((w) => !w.folder).length);

    $("insp-counts").textContent = `${state.worktrees.length} worktrees · ${folderCount} folder${folderCount === 1 ? "" : "s"} · ${groupedCount} grouped · ${visibleRows} visible rows`;

    const card = $("insp-selected-card");
    if (wt) {
      const folderChips = [
        `<button type="button" class="chip-toggle ${!wt.folder ? "on" : ""}" data-insp-folder="">None (root)</button>`,
        ...state.folders.map(
          (f) => `<button type="button" class="chip-toggle ${wt.folder === f.id ? "on" : ""}" data-insp-folder="${esc(f.id)}">📁 ${esc(f.name)}</button>`
        ),
      ].join("");

      const tagChips = activeTags()
        .map((t) => {
          const on = wt.tags.includes(t.id);
          return `<button type="button" class="chip-toggle ${on ? "on" : ""}" data-insp-tag="${esc(t.id)}">${on ? "✓ " : "+ "}${esc(t.label)}</button>`;
        })
        .join("");

      card.innerHTML = `
        <div class="insp-card-head">
          <h4>Selected: <code>${esc(wt.name)}</code>${wt.manualPin ? " 📌" : ""}</h4>
          ${wt.pr ? `<span class="wt-pr ${wt.prTone || "blue"}">${esc(wt.pr)}</span>` : ""}
        </div>
        <div class="insp-field-row">
          <span class="insp-field-label">Folder</span>
          <div class="chip-toggle-row">${folderChips}</div>
        </div>
        <div class="insp-field-row">
          <span class="insp-field-label">T1 Tags</span>
          <div class="chip-toggle-row">${tagChips}</div>
        </div>`;

      card.querySelectorAll("[data-insp-folder]").forEach((btn) => {
        btn.addEventListener("click", () => moveWorktreeToFolder(wt.id, btn.dataset.inspFolder || null, "manual"));
      });
      card.querySelectorAll("[data-insp-tag]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const tid = btn.dataset.inspTag;
          if (wt.tags.includes(tid)) {
            wt.tags = wt.tags.filter((x) => x !== tid);
            pushLog(`Removed tag "${tid}" from "${wt.name}"`, `sheprd labels remove ${tid} --worktree`, "Manual tag toggle.");
          } else {
            wt.tags.push(tid);
            pushLog(`Added tag "${tid}" to "${wt.name}"`, `sheprd labels add ${tid} --worktree`, "Manual tag toggle.");
          }
          renderPlayground();
        });
      });
    }

    $("pg-agent-log").innerHTML = state.logs
      .map(
        (entry) => `
        <div class="log-entry">
          <div class="log-top">
            <span>${esc(entry.title)}</span>
            <span class="log-time">${esc(entry.time)}</span>
          </div>
          <code class="log-cmd">$ ${esc(entry.cmd)}</code>
          <div class="log-reason">${esc(entry.reason)}</div>
        </div>`
      )
      .join("");
  }

  // ── Section 02: F1 + T1 Edge Cases & Micro-States ─────────────
  function renderEdgeCases() {
    const grid = $("edge-grid");
    const cards = [
      {
        kicker: "EDGE CASE 01 · NARROW SIDEBAR (225PX)",
        title: "PR badge never clips; pill degrades to dot",
        preview: `
          <div class="repo-children" style="margin-left:6px;">
            <div class="vfolder-row"><span class="vfolder-chev">▾</span><span class="vfolder-icon">📁</span><span class="vfolder-name">android</span><span class="vfolder-auto">✦</span><span class="vfolder-summary"><span class="vfolder-count">6</span></span></div>
            <div class="vfolder-children">
              <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("busy")}<span class="wt-name">fix/android-chat-pictures</span><span class="wt-right">${renderPill("chat", true)}<span class="wt-pr red">#2076</span></span></div></div>
              <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("busy")}<span class="wt-name">remote android control</span><span class="wt-right">${renderPill("fleet", true)}<span class="wt-pr blue">#2078</span></span></div></div>
            </div>
          </div>`,
        caption: "Below ~235px inside an F1 folder, T1 micro-pills gracefully compress to a <strong>7px color dot</strong> with tooltip before the PR number or branch name gets squeezed.",
      },
      {
        kicker: "EDGE CASE 02 · COLLAPSED FOLDER ROLLUP",
        title: "Active agents & PRs stay visible when folded",
        preview: `
          <div class="repo-children" style="margin-left:6px;">
            <div class="vfolder-row">
              <span class="vfolder-chev">▸</span><span class="vfolder-icon">📁</span><span class="vfolder-name">android</span><span class="vfolder-auto">✦</span>
              <span class="vfolder-summary"><span class="attn-dot"></span><span class="wt-dots busy" style="width:auto">::4</span><span>4 PR</span><span class="vfolder-count">6</span></span>
            </div>
            <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("idle")}<span class="wt-name">computer suspend</span><span class="wt-right">${renderPill("linux")}${renderPill("macos")}</span></div></div>
            <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("busy")}<span class="wt-name">chat html</span><span class="wt-right">${renderPill("chat")}<span class="wt-pr red">#2075</span></span></div></div>
          </div>`,
        caption: "Folding <code>android</code> collapses 6 rows to 1 while rolling up an <strong>attention dot</strong>, active count (<code>::4</code>), and open PR count so nothing gets buried.",
      },
      {
        kicker: "EDGE CASE 03 · REDUNDANCY ELISION + PRIORITY",
        title: "Inside 📁 android, show secondary tag instead",
        preview: `
          <div class="repo-children" style="margin-left:6px;">
            <div class="vfolder-row"><span class="vfolder-chev">▾</span><span class="vfolder-icon">📁</span><span class="vfolder-name">android</span><span class="vfolder-auto">✦</span></div>
            <div class="vfolder-children">
              <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("busy")}<span class="wt-name">add all fleet android</span><span class="wt-right">${renderPill("fleet")}<span class="wt-pr red">#2077</span></span></div></div>
              <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("idle")}<span class="wt-name">android session screen</span><span class="wt-right">${renderPill("ui")}<span class="wt-pr blue">#2071</span></span></div></div>
            </div>
          </div>`,
        caption: "Because the folder already says <code>android</code>, the T1 slot promotes the next useful tag (<code>fleet</code>, <code>ui</code>, <code>chat</code>) instead of repeating <code>android</code> 6 times.",
      },
      {
        kicker: "EDGE CASE 04 · AUTO-CLUSTER THRESHOLD (MIN 3)",
        title: "1–2 worktrees stay flat; 3rd forms folder",
        preview: `
          <div class="repo-children" style="margin-left:6px;">
            <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("busy")}<span class="wt-name">ios live activity pill</span><span class="wt-right">${renderPill("ios")}<span class="wt-pr blue">#2091</span></span></div></div>
            <div class="wt-row" style="cursor:default;"><div class="wt-main">${renderDots("idle")}<span class="wt-name">ios push settings</span><span class="wt-right">${renderPill("ios")}</span></div></div>
          </div>
          <div class="sb-toast" style="margin:6px 4px 0;"><span class="sb-toast-text">At 3rd iOS wt → auto-creates 📁 ios</span><span class="sb-toast-btn">Undo</span></div>`,
        caption: "Avoids noisy 1-item folders: <code>ios</code> worktrees keep their inline pill at root until a <strong>3rd</strong> arrives, then auto-group with a non-blocking inline <strong>Undo</strong>.",
      },
      {
        kicker: "EDGE CASE 05 · MANUAL OVERRIDE PINNING",
        title: "Agents never undo your manual drag",
        preview: `
          <div class="repo-children" style="margin-left:6px;">
            <div class="vfolder-row"><span class="vfolder-chev">▸</span><span class="vfolder-icon">📁</span><span class="vfolder-name">android</span><span class="vfolder-summary"><span class="vfolder-count">5</span></span></div>
            <div class="wt-row selected" style="cursor:default;"><div class="wt-main">${renderDots("busy")}<span class="wt-name">remote android control</span><span class="wt-right"><span class="wt-pin-badge">📌</span>${renderPill("android")}<span class="wt-pr blue">#2078</span></span></div></div>
          </div>`,
        caption: "Drag a high-priority worktree out of <code>android</code> to keep it top-level: it gets a quiet pin so future auto-passes leave it where you put it (and restores its <code>android</code> pill!).",
      },
      {
        kicker: "EDGE CASE 06 · FLEET & PHONE SYNC",
        title: "Same folders & pills on iOS + Android",
        preview: `
          <div class="edge-phone-strip">
            <span><strong>macOS · Linux</strong> <span class="muted">framework/sheprd</span></span>
            <span>📁 android · ${renderPill("android")}</span>
          </div>
          <div class="edge-phone-strip">
            <span><strong>6 paired phones</strong> <span class="muted">iOS · Android</span></span>
            <span class="online-dot"></span>
          </div>
          <div style="margin-top:6px;font:500 10.5px var(--hk-mono);color:var(--sb-muted);text-align:center;">Synced via existing DeviceTags + labels store</div>`,
        caption: "Reuses Sheprd's existing <code>Tags synced · 6 phones</code> sync channel so your <code>android</code> virtual folder and pills appear identically on desktop and mobile.",
      },
    ];

    grid.innerHTML = cards
      .map(
        (c) => `
        <article class="edge-card">
          <div class="edge-head">
            <div class="edge-kicker">${c.kicker}</div>
            <h4>${c.title}</h4>
          </div>
          <div class="edge-preview">${c.preview}</div>
          <div class="edge-caption">${c.caption}</div>
        </article>`
      )
      .join("");
  }

  // ── Section 03: Settings ──────────────────────────────────────
  function renderSettings() {
    $("set-auto-discover").checked = state.autoDiscover;
    const userList = $("settings-user-tags");
    const autoList = $("settings-auto-tags");

    userList.innerHTML = state.tags
      .filter((t) => t.origin === "user")
      .map(
        (t) => `
        <div class="tag-setting-row">
          <span class="tag-pill hue-${t.color}">${esc(t.label)}</span>
          <span class="tag-rule" title="${esc(t.rule)}">${esc(t.rule)}</span>
          <button type="button" class="tag-action-btn danger" data-remove-tag="${esc(t.id)}">Remove</button>
        </div>`
      )
      .join("");

    autoList.innerHTML = state.tags
      .filter((t) => t.origin === "auto")
      .map(
        (t) => `
        <div class="tag-setting-row ${t.blocked ? "blocked" : ""}">
          <span class="tag-pill hue-${t.color}">${esc(t.label)}</span>
          <span class="tag-rule" title="${esc(t.rule)}">${esc(t.rule)}</span>
          ${
            t.blocked
              ? `<button type="button" class="tag-action-btn" data-toggle-block="${esc(t.id)}">Restore</button>`
              : `<button type="button" class="tag-action-btn" data-pin-tag="${esc(t.id)}">Pin</button>
                 <button type="button" class="tag-action-btn danger" data-toggle-block="${esc(t.id)}">Filter out</button>`
          }
        </div>`
      )
      .join("");

    userList.querySelectorAll("[data-remove-tag]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.dataset.removeTag;
        state.tags = state.tags.filter((t) => t.id !== id);
        state.filterInclude.delete(id);
        state.filterExclude.delete(id);
        renderSettings();
        renderPlayground();
      });
    });

    autoList.querySelectorAll("[data-pin-tag]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const t = tagById(btn.dataset.pinTag);
        if (t) {
          t.origin = "user";
          t.blocked = false;
          renderSettings();
          renderPlayground();
        }
      });
    });

    autoList.querySelectorAll("[data-toggle-block]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const t = tagById(btn.dataset.toggleBlock);
        if (t) {
          t.blocked = !t.blocked;
          if (t.blocked) {
            state.filterInclude.delete(t.id);
            state.filterExclude.delete(t.id);
          }
          renderSettings();
          renderPlayground();
        }
      });
    });
  }

  // ── Section 04: Final Summary ─────────────────────────────────
  function renderPicksSummary() {
    const shrinkLabel = state.decisions.shrink_folder === "keep_until_empty" ? "Keep until empty" : "Dissolve at ≤1";
    const overrideLabel = state.decisions.manual_override === "pin_placement" ? "Pin manual placement" : "Re-group on ✦ Organize";
    const barLabel = {
      toggle_strip: "Toggleable # strip",
      always_visible: "Always visible (≥2 tags)",
      search_popover: "Inside 🔍 search only",
    }[state.decisions.filter_bar_placement];

    $("picks-summary").innerHTML = `
      <span class="pick-chip"><strong>Layout:</strong> F1 Tree Folders + T1 Inline Micro-Pills</span>
      <span class="pick-chip"><strong>Automation:</strong> Auto (min 3) · Auto-discover tags On</span>
      <span class="pick-chip"><strong>Shrinking folder:</strong> ${shrinkLabel}</span>
      <span class="pick-chip"><strong>Manual drag-out:</strong> ${overrideLabel}</span>
      <span class="pick-chip"><strong>Tag filter bar:</strong> ${barLabel}</span>`;
  }

  // ── Popover & Modal ───────────────────────────────────────────
  function openRowPopover(wtId, x, y) {
    const wt = state.worktrees.find((w) => w.id === wtId);
    if (!wt) return;
    const pop = $("row-popover");
    const folderItems = [
      ...state.folders.map(
        (f) => `<button type="button" class="pop-item" data-pop-folder="${esc(f.id)}"><span>📁 ${esc(f.name)}</span><span>${wt.folder === f.id ? "✓" : ""}</span></button>`
      ),
      wt.folder ? `<button type="button" class="pop-item" data-pop-folder=""><span>Remove from folder (pin at root)</span><span></span></button>` : "",
      `<button type="button" class="pop-item" data-pop-newfolder="1"><span>+ New virtual folder…</span><span></span></button>`,
    ].join("");

    const tagItems = activeTags()
      .slice(0, 6)
      .map(
        (t) => `<button type="button" class="pop-item" data-pop-tag="${esc(t.id)}">
          <span><span class="tag-dot dot-${t.color}" style="margin-right:6px;"></span>${esc(t.label)}</span>
          <span>${wt.tags.includes(t.id) ? "✓" : ""}</span>
        </button>`
      )
      .join("");

    pop.innerHTML = `
      <div class="pop-section-title">Move to virtual folder</div>
      ${folderItems}
      <div class="pop-divider"></div>
      <div class="pop-section-title">Toggle T1 tags</div>
      ${tagItems}`;

    pop.classList.remove("hidden");
    pop.style.left = `${Math.max(10, Math.min(x, window.innerWidth - 230))}px`;
    pop.style.top = `${Math.max(10, Math.min(y, window.innerHeight - 280))}px`;

    pop.querySelectorAll("[data-pop-folder]").forEach((btn) => {
      btn.addEventListener("click", () => {
        moveWorktreeToFolder(wt.id, btn.dataset.popFolder || null, "manual");
        closePopover();
      });
    });
    const nf = pop.querySelector("[data-pop-newfolder]");
    if (nf) {
      nf.addEventListener("click", () => {
        closePopover();
        openNewFolderModal(wt.id);
      });
    }
    pop.querySelectorAll("[data-pop-tag]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const tid = btn.dataset.popTag;
        if (wt.tags.includes(tid)) wt.tags = wt.tags.filter((v) => v !== tid);
        else wt.tags.push(tid);
        closePopover();
        renderPlayground();
      });
    });
  }

  function closePopover() {
    $("row-popover").classList.add("hidden");
  }

  let pendingModalWtId = null;
  function openNewFolderModal(assignWtId = null) {
    pendingModalWtId = assignWtId;
    $("folder-name-input").value = "";
    $("folder-modal").classList.remove("hidden");
    setTimeout(() => $("folder-name-input").focus(), 20);
  }
  function closeNewFolderModal() {
    $("folder-modal").classList.add("hidden");
    pendingModalWtId = null;
  }

  function renderPlayground() {
    renderTagBar();
    renderTree();
    renderToast();
    renderInspector();
    renderPicksSummary();
  }

  // ── Init Controls ─────────────────────────────────────────────
  function initControls() {
    $("theme-toggle").addEventListener("click", () => {
      const root = document.documentElement;
      root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
    });

    $("reset-all").addEventListener("click", () => {
      state.elideDup = true;
      state.showTagBar = true;
      state.tags = clone(DATA.initialTags);
      state.autoDiscover = true;
      $("pg-elide-dup").checked = true;
      applyScenario("default");
      renderSettings();
    });

    document.querySelectorAll("#scenario-strip [data-scen]").forEach((b) => {
      b.addEventListener("click", () => applyScenario(b.dataset.scen));
    });

    document.querySelectorAll("#pg-width-seg [data-width]").forEach((b) => {
      b.addEventListener("click", () => {
        state.sidebarWidth = Number(b.dataset.width);
        syncScenarioUI();
        renderPlayground();
      });
    });

    $("pg-elide-dup").addEventListener("change", (e) => {
      state.elideDup = e.target.checked;
      renderPlayground();
    });

    $("sb-filter-toggle").addEventListener("click", () => {
      if (state.decisions.filter_bar_placement === "always_visible") return;
      state.showTagBar = !state.showTagBar;
      renderTagBar();
    });

    $("sb-collapse-all").addEventListener("click", () => {
      const anyOpen = state.folders.some((f) => !f.collapsed);
      state.folders.forEach((f) => (f.collapsed = anyOpen));
      renderPlayground();
    });

    $("btn-auto-group").addEventListener("click", runAgentAutoGroup);
    $("btn-sim-agent").addEventListener("click", simulateAgentWorktree);
    $("btn-new-folder").addEventListener("click", () => openNewFolderModal(null));

    $("folder-modal-cancel").addEventListener("click", closeNewFolderModal);
    $("folder-modal-create").addEventListener("click", () => {
      const raw = $("folder-name-input").value.trim().toLowerCase();
      if (!raw) return;
      ensureFolder(raw, false);
      if (pendingModalWtId) moveWorktreeToFolder(pendingModalWtId, raw, "manual");
      else {
        pushLog(`Created virtual folder 📁 ${raw}`, `sheprd worktree folder create ${raw}`, "Manual virtual folder creation.");
        renderPlayground();
      }
      closeNewFolderModal();
    });
    $("folder-name-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") $("folder-modal-create").click();
      if (e.key === "Escape") closeNewFolderModal();
    });

    $("set-auto-discover").addEventListener("change", (e) => {
      state.autoDiscover = e.target.checked;
      renderSettings();
      renderPlayground();
    });

    $("add-tag-form").addEventListener("submit", (e) => {
      e.preventDefault();
      const input = $("new-tag-input");
      const raw = input.value.trim().toLowerCase().replace(/\s+/g, "-");
      if (!raw || tagById(raw)) return;
      const color = $("new-tag-color").value;
      state.tags.push({
        id: raw,
        label: raw,
        color,
        origin: "user",
        enabled: true,
        blocked: false,
        rule: `path: ${raw}/** · branch: *${raw}*`,
      });
      input.value = "";
      pushLog(`Added pinned tag "${raw}" in Settings`, `sheprd config set worktrees.tags.+ "${raw}"`, "Available immediately to agents & T1 pills.");
      renderSettings();
      renderPlayground();
    });

    // Final 3 confirmation decisions
    document.querySelectorAll(".dec-card").forEach((card) => {
      const key = card.dataset.decision;
      card.querySelectorAll("button[data-val]").forEach((btn) => {
        btn.addEventListener("click", () => {
          card.querySelectorAll("button").forEach((b) => b.classList.remove("selected"));
          btn.classList.add("selected");
          state.decisions[key] = btn.dataset.val;
          if (key === "filter_bar_placement") {
            // The popover starts closed; the strip starts open.
            state.showTagBar = btn.dataset.val !== "search_popover";
          }
          renderPlayground();
        });
      });
    });

    $("btn-send-picks").addEventListener("click", () => {
      const payload = {
        folderVariant: "F1",
        tagVariant: "T1",
        automationPolicy: "auto",
        minClusterSize: 3,
        autoDiscoverTags: state.autoDiscover,
        elideRedundantFolderTag: state.elideDup,
        syncScope: "fleet",
        pinnedTags: state.tags.filter((t) => t.origin === "user").map((t) => t.label),
        blockedTags: state.tags.filter((t) => t.blocked).map((t) => t.label),
        ...state.decisions,
      };
      const summary = `Confirmed F1+T1 spec (shrink: ${payload.shrink_folder}, manual: ${payload.manual_override}, filter bar: ${payload.filter_bar_placement})`;
      if (window.HerdrKit && typeof window.HerdrKit.send === "function") {
        window.HerdrKit.send(summary, payload);
      } else if (window.herdr && typeof window.herdr.send === "function") {
        window.herdr.send(summary, payload);
      } else if (navigator.clipboard) {
        navigator.clipboard.writeText(JSON.stringify({ summary, ...payload }, null, 2)).catch(() => {});
      }
      state.toast = { text: "✓ Final spec queued — click Send to agent!", undoSnapshot: null };
      renderToast();
    });

    document.addEventListener("click", (e) => {
      const pop = $("row-popover");
      if (!pop.classList.contains("hidden") && !pop.contains(e.target) && !e.target.closest("[data-wt-menu]")) {
        closePopover();
      }
    });
  }

  initControls();
  renderEdgeCases();
  renderSettings();
  syncScenarioUI();
  renderPlayground();
})();
