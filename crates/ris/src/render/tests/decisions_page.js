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

// The box of the filter `name`: `kind`, `phase` or `by`.
function __decisionsBox(name) { return document.getElementById("decisions-" + name); }

// The reader sets the filter `name` to `value`, as choosing it in its
// box does.
function __decisionsFilter(name, value) {
  var box = __decisionsBox(name);
  box.value = value;
  __fire(box, "change");
}

// What a reader of the view sees, as JSON: the line at the top, the
// decisions sent back, a line each, the filters (what each is set to and the values it offers) and the count
// of what they list, the list's headings and rows, which row is picked
// and which has the focus, and the decision shown, a line of text for
// each of its parts.
function __decisionsState() {
  var built = document.getElementById("decisions-built");
  var picked = __decisionsRows().filter(function (r) { return r.classList.contains("picked"); });
  var focused = __decisionsRows().filter(function (r) { return r === document.activeElement; });
  var filters = {};
  var choices = {};
  ["kind", "phase", "by"].forEach(function (name) {
    var box = __decisionsBox(name);
    filters[name] = box.value;
    choices[name] = box.childNodes.map(function (o) { return o.value; });
  });
  return JSON.stringify({
    line: document.getElementById("decisions-line").textContent,
    sent_back: document.getElementById("decisions-sent-back").childNodes.map(function (c) {
      return c.textContent;
    }),
    built: built.textContent,
    failed: built.classList.contains("failed"),
    filters: filters,
    choices: choices,
    count: document.getElementById("decisions-count").textContent,
    headings: __decisionsList().having("heading").map(function (h) { return h.textContent; }),
    empty: __decisionsList().childNodes.filter(function (c) {
      return c.classList.contains("quiet");
    }).map(function (c) { return c.textContent; }),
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
