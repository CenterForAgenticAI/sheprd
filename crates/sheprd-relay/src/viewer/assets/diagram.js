// Mermaid and Graphviz DOT diagrams inside shared Luau components, drawn by
// `diagram-worker.js` as the desktop and phone apps draw them. A source that
// does not draw stays the code box the caller made.
//
// Security invariant: labels are an untrusted agent's text, so the SVG is
// rebuilt from the few elements and attributes the exporter writes, never
// inserted as markup.
(() => {
  const SVG_NS = "http://www.w3.org/2000/svg";
  const TIMEOUT = 10_000;
  const MAX_KEPT = 32;
  const ELEMENTS = new Set(["circle", "ellipse", "line", "path", "polygon", "polyline", "rect", "svg", "text"]);
  const ATTRIBUTES = new Set([
    "cx", "cy", "d", "dominant-baseline", "fill", "fill-opacity", "font-size", "font-weight", "height",
    "points", "r", "rx", "ry", "stroke", "stroke-dasharray", "stroke-linecap", "stroke-linejoin",
    "stroke-opacity", "stroke-width", "text-anchor", "viewBox", "width", "x", "x1", "x2", "y", "y1", "y2"
  ]);

  function rebuild(from) {
    if (!ELEMENTS.has(from.localName)) return null;
    const node = document.createElementNS(SVG_NS, from.localName);
    for (const { name, value } of Array.from(from.attributes)) {
      if (ATTRIBUTES.has(name) && !/url\s*\(/i.test(value)) node.setAttribute(name, value);
    }
    if (from.localName === "text") {
      node.textContent = from.textContent;
    } else {
      for (const child of Array.from(from.children)) {
        const copy = rebuild(child);
        if (copy) node.appendChild(copy);
      }
    }
    return node;
  }

  // Both palettes; the stylesheet shows the one for the page's theme.
  function picture(drawn, label) {
    const box = document.createElement("div");
    box.className = "luau-diagram";
    box.setAttribute("role", "img");
    box.setAttribute("aria-label", label);
    for (const theme of ["light", "dark"]) {
      const parsed = new DOMParser().parseFromString(drawn[theme], "image/svg+xml");
      const svg = rebuild(parsed.documentElement);
      if (svg?.tagName.toLowerCase() !== "svg") return null;
      svg.setAttribute("class", `luau-diagram-${theme}`);
      box.appendChild(svg);
    }
    return box;
  }

  function create(workerFactory) {
    const kept = new Map();
    let queue = [];
    let current = null;
    let timer = null;
    let worker = null;

    function stop() {
      clearTimeout(timer);
      if (worker) {
        worker.onmessage = worker.onerror = null;
        worker.terminate();
        worker = null;
      }
    }

    function finish(drawn) {
      clearTimeout(timer);
      const job = current;
      current = null;
      if (!job) return;
      kept.set(job.key, drawn);
      if (kept.size > MAX_KEPT) kept.delete(kept.keys().next().value);
      for (const done of job.waiting.values()) done(drawn);
      next();
    }

    // Only the diagram being drawn is lost with its worker.
    function fail() {
      stop();
      finish(null);
    }

    function next() {
      if (current || !queue.length) return;
      current = queue.shift();
      timer = setTimeout(fail, TIMEOUT);
      try {
        if (!worker) {
          worker = workerFactory ? workerFactory() : new Worker("diagram-worker.js", { type: "module" });
          worker.onmessage = ({ data }) => finish(data);
          worker.onerror = fail;
        }
        worker.postMessage({ language: current.language, source: current.source });
      } catch {
        fail();
      }
    }

    // Forgets what `owner` waits for, and any drawing nobody waits for any
    // more. The one being drawn finishes: it is bounded by its timeout.
    function cancel(owner) {
      current?.waiting.delete(owner);
      for (const job of queue) job.waiting.delete(owner);
      queue = queue.filter(job => job.waiting.size > 0);
    }

    // Calls `done` with the drawing, or null; at once when it is known.
    // `owner` is the place it shows in, which waits for one drawing at a
    // time, so the queue never outgrows the diagrams on the page.
    function draw(owner, language, source, done) {
      cancel(owner);
      const key = `${language}\n${source}`;
      if (kept.has(key)) {
        done(kept.get(key));
        return;
      }
      const same = [current, ...queue].find(job => job?.key === key);
      if (same) {
        same.waiting.set(owner, done);
        return;
      }
      queue.push({ key, language, source, waiting: new Map([[owner, done]]) });
      next();
    }

    // Forgets every drawing: they hold the conversation's text.
    function clear() {
      stop();
      kept.clear();
      queue = [];
      current = null;
    }

    return { draw, cancel, clear };
  }

  window.SheprdDiagrams = { create, picture };
})();
