// The address still holds the code and state: keep them out of the history.
history.replaceState(null, "", location.pathname);
const back = document.querySelector("a[data-auto]");
// The app comes forward on its own when it can. Ask only if it did not.
if (back) setTimeout(() => { if (document.hasFocus()) location.href = back.href; }, 1000);
