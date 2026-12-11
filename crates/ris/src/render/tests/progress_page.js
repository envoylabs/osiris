// The progress page's part of the stand-in for a browser, loaded after
// the browser's (`dom.js`). The `__` helpers act on the page and read
// it back as JSON.

function __page() { return document.getElementById("page"); }

// The section the page drew with the id `id`.
function __section(id) {
  return __page().childNodes.filter(function (s) { return s.getAttribute("id") === id; })[0];
}

// The lines of the items' tree, in order.
function __lines() { return __section("items").having("row"); }

// The tree's first line for `id`, the one that opens it.
function __line(id) {
  return __lines().filter(function (r) { return r.getAttribute("data-id") === id; })[0];
}

function __open(id) { __fire(__line(id), "click"); }
function __press(id, key) { __fire(__line(id), "keydown", { key: key }); }
function __scroll(top) { __page().scrollTop = top; }
// The reader moves the keyboard's focus to the line that opens `id`.
function __focus(id) { __line(id).focus(); }

// The id of the tree's line that has the focus, or null when the focus
// is on no line of the tree as drawn now.
var __focused = function () {
  var at = __lines().indexOf(document.activeElement);
  return at < 0 ? null : __lines()[at].getAttribute("data-id");
};

var __texts = function (els) { return els.map(function (e) { return e.textContent; }); };

// Whether an element's mark says it changed since the reader last
// looked.
var __marked = function (el) {
  var mark = el.having("mark")[0];
  return mark !== undefined && mark.textContent !== " ";
};

// What a reader of the page sees, as JSON.
function __state() {
  return JSON.stringify({
    title: document.getElementById("title").textContent,
    state: document.getElementById("state").textContent,
    branch: document.getElementById("branch").textContent,
    built: document.getElementById("built").textContent,
    stale: document.getElementById("built").classList.contains("stale"),
    look_failed: document.getElementById("built").classList.contains("failed"),
    sections: __page().childNodes.map(function (s) { return s.getAttribute("id"); }),
    lines: __lines().map(function (r) {
      return {
        id: r.getAttribute("data-id"),
        text: r.textContent,
        marked: __marked(r),
        open: r.classList.contains("open")
      };
    }),
    focused: __focused(),
    details: __texts(__section("items").having("detail")),
    seats: __texts(__section("seats").having("seat")),
    decisions: __texts(__section("decisions").having("row")),
    failed: __section("failed").having("failed").map(function (r) {
      return { text: r.textContent, passed: r.classList.contains("passed") };
    }),
    events: __section("events").having("event").map(function (r) {
      return { text: r.textContent, fresh: __marked(r) };
    }),
    scroll: __page().scrollTop
  });
}
