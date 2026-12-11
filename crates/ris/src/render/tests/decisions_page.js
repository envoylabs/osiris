// The Decisions view's part of the stand-in for a browser, loaded after
// the browser's (`dom.js`). The `__decisions` helpers act on the view
// and read it back as JSON.

function __decisionsList() { return document.getElementById("decisions-list"); }
function __decisionsDetail() { return document.getElementById("decisions-detail"); }

// The list's rows, in order.
function __decisionsRows() { return __decisionsList().having("row"); }

// The row of the decision `id`.
function __decisionsRow(id) {
  return __decisionsRows().filter(function (r) { return r.getAttribute("data-id") === id; })[0];
}

// What a reader of the view sees, as JSON: the line at the top, the
// list, which row is picked and which has the focus, and the decision
// shown, a line of text for each of its parts.
function __decisionsState() {
  var built = document.getElementById("decisions-built");
  var picked = __decisionsRows().filter(function (r) { return r.classList.contains("picked"); });
  var focused = __decisionsRows().filter(function (r) { return r === document.activeElement; });
  return JSON.stringify({
    line: document.getElementById("decisions-line").textContent,
    built: built.textContent,
    failed: built.classList.contains("failed"),
    rows: __decisionsRows().map(function (r) { return r.textContent; }),
    picked: picked.length ? picked[0].getAttribute("data-id") : null,
    focused: focused.length ? focused[0].getAttribute("data-id") : null,
    shown: __decisionsDetail().all().filter(function (e) {
      return e.childNodes.length === 0 && e.textContent !== "";
    }).map(function (e) { return e.textContent; }),
    list_scroll: __decisionsList().scrollTop,
    detail_scroll: __decisionsDetail().scrollTop
  });
}
