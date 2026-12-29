/* Say that a download started. The file comes from GitHub and the browser saves
   it, so the page cannot see its progress: it only confirms the click. */
document.addEventListener("DOMContentLoaded", function () {
  "use strict";
  var BUSY_MS = 6000;

  Array.prototype.forEach.call(document.querySelectorAll("p"), function (block) {
    var links = block.querySelectorAll('a[href^="/download/"]');
    if (!links.length) return;

    // In the page before the click, so screen readers announce the change.
    var status = document.createElement("p");
    status.className = "dl-status";
    status.setAttribute("role", "status");
    block.after(status);

    Array.prototype.forEach.call(links, function (link) {
      var label = link.querySelector(".dl-label");
      var idle = label && label.textContent;
      var timer;
      link.addEventListener("click", function () {
        var retry = document.createElement("a");
        retry.href = link.getAttribute("href");
        retry.textContent = "Try again";
        var kind = link.querySelector(".dl-ext, code").textContent;
        status.replaceChildren(
          "Downloading the " + kind + ". Your browser shows its progress. Nothing happening? ", retry, ".");
        if (!label) return;
        clearTimeout(timer);
        label.textContent = "Downloading…";
        link.classList.add("is-downloading");
        timer = setTimeout(function () {
          label.textContent = idle;
          link.classList.remove("is-downloading");
        }, BUSY_MS);
      });
    });
  });
});
