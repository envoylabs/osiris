// The part of the stand-in for a browser that belongs to the page of
// two views, loaded after the browser's (`dom.js`), the map page's and
// the progress page's. Those two each say what a reader sees of their
// own view; the test keeps them as `__mapState` and `__progressState`.
// The `__` helpers here act on the bar and read the whole page back.

function __tab(name) { return document.getElementById("tab-" + name); }

// A key pressed with the keyboard's focus on the control of `name`.
function __tabKey(name, key) { __fire(__tab(name), "keydown", { key: key }); }

// The reader activates the control of `name`, as Enter, Space or a
// click on a button does.
function __tabClick(name) { __fire(__tab(name), "click"); }

// The control that has the keyboard's focus, or null when none has.
function __tabFocused() {
  var on = ["progress", "map"].filter(function (n) {
    return document.activeElement === __tab(n);
  });
  return on.length ? on[0] : null;
}

// The files whose rows are expanded for their marked lines, by path.
function __expanded() {
  var rows = document.getElementById("list-rows").childNodes;
  var out = [];
  rows.forEach(function (tr, i) {
    if (!tr.classList.contains("marks") || tr.hidden) { return; }
    var file = rows[i - 1];
    out.push(file.all().filter(function (e) { return e.className === "path"; })[0].textContent);
  });
  return out;
}

// The reader expands, or folds again, the row of the file at `path`.
function __expand(path) {
  __rows().forEach(function (tr) {
    var named = tr.all().filter(function (e) { return e.className === "path"; })[0];
    if (named.textContent !== path) { return; }
    __fire(tr.all().filter(function (e) { return e.tagName === "BUTTON"; })[0], "click");
  });
}

// What a reader of the page sees of the two views, as JSON.
function __work() {
  var line = document.getElementById("map-current");
  var none = document.getElementById("map-none");
  return JSON.stringify({
    selected: ["progress", "map"].filter(function (n) {
      return __tab(n).getAttribute("aria-selected") === "true";
    }),
    hidden: {
      progress: document.getElementById("progress-view").hidden,
      map: document.getElementById("map-view").hidden,
      drawn: document.getElementById("map-drawn").hidden,
      none: none.hidden
    },
    focused: __tabFocused(),
    address: window.location.hash,
    line: line.textContent,
    line_stale: line.classList.contains("stale"),
    line_failed: line.classList.contains("failed"),
    none: none.textContent,
    map_title: document.getElementById("map-title").textContent,
    expanded: __expanded(),
    pane_scroll: document.getElementById("pane-body").scrollTop,
    list_scroll: document.getElementById("list").scrollTop
  });
}
