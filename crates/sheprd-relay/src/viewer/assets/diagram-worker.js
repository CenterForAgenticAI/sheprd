// Draws one diagram at a time for `diagram.js`, with the Rust guest's
// `drawDiagram`. It has its own WASM instance, apart from the worker that
// holds the session's keys, so a source that hangs or crashes the drawing
// costs only this worker.
import init, { drawDiagram } from "./guest.js";

const ready = init();
self.onmessage = async ({ data: { language, source } }) => {
  try {
    await ready;
    const drawn = drawDiagram(language, source);
    self.postMessage(drawn ? JSON.parse(drawn) : null);
  } catch (error) {
    // Reaches the page's `onerror`, which replaces this worker.
    self.reportError(error);
  }
};
