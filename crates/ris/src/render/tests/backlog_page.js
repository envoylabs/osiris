// The Backlog view's part of the stand-in for a browser, loaded after
// the browser's (`dom.js`). The `__backlog` helpers act on the view and
// read it back as JSON.

function __backlogList() { return document.getElementById("backlog"); }

// The tree's lines the view drew, in order, across its groups.
function __backlogRows() { return __backlogList().having("row"); }

// The line that opens the item `id`: the one drawn in full.
function __backlogRow(id) {
  return __backlogRows().filter(function (r) {
    return r.getAttribute("data-id") === id && r.tabIndex >= 0;
  })[0];
}

// The id of the line with the keyboard's focus, or null when the focus
// is on no line of the view as drawn now.
function __backlogFocused() {
  var on = __backlogRows().filter(function (r) { return r === document.activeElement; });
  return on.length ? on[0].getAttribute("data-id") : null;
}

// What a reader of the view sees, as JSON.
function __backlogState() {
  var built = document.getElementById("backlog-built");
  return JSON.stringify({
    line: document.getElementById("backlog-line").textContent,
    built: built.textContent,
    stale: built.classList.contains("stale"),
    failed: built.classList.contains("failed"),
    groups: __backlogList().having("group").map(function (s) { return s.childNodes[0].textContent; }),
    rows: __backlogRows().map(function (r) {
      return { id: r.getAttribute("data-id"), text: r.textContent, open: r.classList.contains("open") };
    }),
    details: __backlogList().having("detail").map(function (d) {
      return d.childNodes.map(function (c) { return c.textContent; });
    }),
    focused: __backlogFocused(),
    scroll: __backlogList().scrollTop
  });
}
