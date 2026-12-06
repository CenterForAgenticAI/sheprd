// Sheprd's size report for a page shown in a chat message, run before the
// page's own scripts. The message sizes the page to what it holds, within
// bounds the app keeps, so the page says how tall that is whenever it
// changes. Only the local page's top frame reports.
(function () {
  "use strict";
  var local = /^(herdr-preview:|https?:\/\/herdr-preview\.localhost[/:])/;
  if (window.top !== window || !local.test(String(location.href))) {
    return;
  }
  if (!window.ipc || typeof window.ipc.postMessage !== "function") {
    return;
  }
  var post = window.ipc.postMessage.bind(window.ipc);
  var sent = -1;
  var queued = false;
  // The page's own height rather than the view's: the root's box, or the
  // body's content and margins when something overflows the root.
  function height() {
    var root = document.documentElement;
    var tall = root ? root.getBoundingClientRect().height : 0;
    var body = document.body;
    if (body) {
      var style = getComputedStyle(body);
      var margins = (parseFloat(style.marginTop) || 0) + (parseFloat(style.marginBottom) || 0);
      tall = Math.max(tall, body.scrollHeight + margins);
    }
    return Math.ceil(tall);
  }
  function report() {
    queued = false;
    var tall = height();
    if (!(tall > 0) || Math.abs(tall - sent) < 2) {
      return;
    }
    sent = tall;
    try {
      post(JSON.stringify({ kind: "size", height: tall }));
    } catch (_) {}
  }
  function queue() {
    if (!queued) {
      queued = true;
      requestAnimationFrame(report);
    }
  }
  function watch() {
    if (typeof ResizeObserver === "function") {
      var observer = new ResizeObserver(queue);
      observer.observe(document.documentElement);
      if (document.body) {
        observer.observe(document.body);
      }
    }
    queue();
  }
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", watch);
  } else {
    watch();
  }
  window.addEventListener("load", queue);
})();
