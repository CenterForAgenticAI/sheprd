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
  // The height of what the page holds, not of the view: the bottom of the
  // body's content, plus the space the body keeps below it. A body or root
  // stretched to the view's height (100vh, height: 100%) would otherwise
  // report the view back and grow the page with every report.
  function px(value) {
    return parseFloat(value) || 0;
  }
  function height() {
    var body = document.body;
    if (!body) {
      return 0;
    }
    var range = document.createRange();
    range.selectNodeContents(body);
    var bottom = range.getBoundingClientRect().bottom;
    var last = body.lastElementChild;
    if (last) {
      bottom += px(getComputedStyle(last).marginBottom);
    }
    var style = getComputedStyle(body);
    bottom += px(style.paddingBottom) + px(style.borderBottomWidth) + px(style.marginBottom);
    return Math.ceil(bottom + window.scrollY);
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
