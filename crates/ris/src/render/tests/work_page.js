// The part of the stand-in for a browser that belongs to the page of
// six views, loaded after the browser's (`dom.js`) and the map,
// progress, leap, backlog, decisions and metrics pages' own. The map
// and progress helpers each say what a reader sees of their own view;
// the test keeps them as `__mapState` and `__progressState`, and the
// others' are `__leapState`, `__backlogState`, `__decisionsState` and
// `__metricsState`. The `__` helpers here act on the bar and read the
// whole page back.

var __VIEWS = ["progress", "map", "leap", "backlog", "decisions", "metrics"];

function __tab(name) { return document.getElementById("tab-" + name); }

// The reader activates the control of `name`, as Enter, Space or a
// click on a button does.
function __tabClick(name) { __fire(__tab(name), "click"); }

// The control that has the keyboard's focus, or null when none has.
function __tabFocused() {
  var on = __VIEWS.filter(function (n) {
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

// The pointer on the word `word` where the elements `ids` (each with
// what is drawn in it, in turn) first write it, at the word's middle,
// with `type` fired there (a `click`, a `mousemove`). False where they
// write the word nowhere.
function __pointWord(ids, word, type) {
  return __pointIn(__byIds(ids), word, type);
}

// The elements whose ids are `ids`, in turn.
function __byIds(ids) {
  return ids.map(function (id) { return document.getElementById(id); });
}

// The elements a reader points at among the elements `els` and what is
// drawn in each, in turn: those that hold only text.
function __textHolders(els) {
  return [].concat.apply([], els.map(function (el) {
    return [el].concat(el.all());
  })).filter(function (e) { return e.childNodes.length === 0; });
}

// The pointer on the word `word` where the elements `els` (each with
// what is drawn in it, in turn) first write it, at the word's middle,
// with `type` fired there. False where they write the word nowhere.
function __pointIn(els, word, type) {
  var leaves = __textHolders(els).filter(function (e) {
    return e.textContent.indexOf(word) >= 0;
  });
  if (leaves.length === 0) { return false; }
  __pointAt(leaves[0], leaves[0].textContent.indexOf(word) + Math.floor(word.length / 2), type);
  return true;
}

// The pointer moves onto the word `word` where the elements `ids` first
// write it, then onto `other` in the same element's text. What a reader
// sees of the pointer over that element after each move, as the page
// sets it (`""` where the page leaves it as it is), with the text the
// element writes: `{ text, on_word, on_other }`, or null where no
// element writes both.
function __hover(ids, word, other) {
  var leaves = __textHolders(__byIds(ids)).filter(function (e) {
    return e.textContent.indexOf(word) >= 0 && e.textContent.indexOf(other) >= 0;
  });
  if (leaves.length === 0) { return null; }
  var leaf = leaves[0];
  var middle = function (w) { return leaf.textContent.indexOf(w) + Math.floor(w.length / 2); };
  __pointAt(leaf, middle(word), "mousemove");
  var onWord = leaf.style.cursor || "";
  __pointAt(leaf, middle(other), "mousemove");
  return { text: leaf.textContent, on_word: onWord, on_other: leaf.style.cursor || "" };
}

// The pointer moves onto the word `word` where the elements `ids` first
// write it, then leaves that element for another of them that writes
// `other`, as a browser has it: `mouseout` at the element left, then a
// `mousemove` on the next. What a reader sees of the pointer over the
// first element before and after it leaves (`""` where the page leaves
// it as it is): `{ on_word, after_leaving }`, or null where no other
// element writes `other`.
function __leave(ids, word, other) {
  var leaves = __textHolders(__byIds(ids));
  var first = leaves.filter(function (e) { return e.textContent.indexOf(word) >= 0; })[0];
  var next = leaves.filter(function (e) {
    return e !== first && e.textContent.indexOf(other) >= 0;
  })[0];
  if (!first || !next) { return null; }
  __pointAt(first, first.textContent.indexOf(word) + Math.floor(word.length / 2), "mousemove");
  var onWord = first.style.cursor || "";
  __fire(first, "mouseout", { relatedTarget: next });
  __pointAt(next, next.textContent.indexOf(other), "mousemove");
  return { on_word: onWord, after_leaving: first.style.cursor || "" };
}

// The first row that opens (one with the class `opens`) in the element
// `id` and what is drawn in it, with its key: `{ row, key }`, or null
// where it has none.
function __openingRow(id) {
  var rows = document.getElementById(id).having("opens");
  return rows.length === 0 ? null : { row: rows[0], key: rows[0].getAttribute("data-key") };
}

// Whether the row that opens what `key` refers to is open, as its
// `aria-expanded` says; null where no row in the element `id` has it.
function __rowOpen(id, key) {
  var rows = document.getElementById(id).having("opens").filter(function (r) {
    return r.getAttribute("data-key") === key;
  });
  return rows.length === 0 ? null : rows[0].getAttribute("aria-expanded") === "true";
}

// The pointer on the id `word` where the first row that opens in the
// element `id` writes it, with a click there; or, where `word` is null,
// a click on the row itself, away from any text. The key of the row
// clicked, or null where there is none or it writes no such word.
function __clickInRow(id, word) {
  var at = __openingRow(id);
  if (at === null) { return null; }
  if (word === null) { __fire(at.row, "click", { clientX: 0, clientY: 0 }); return at.key; }
  return __pointIn([at.row], word, "click") ? at.key : null;
}

// What a reader sees of the supervisor's mark in the bar, and what one
// who does not see it is told: `{ hidden, class, shape, label, title }`.
function __supervisor() {
  var mark = document.getElementById("supervisor");
  return JSON.stringify({
    hidden: Boolean(mark.hidden),
    class: mark.className,
    shape: mark.textContent,
    label: mark.getAttribute("aria-label"),
    title: mark.title
  });
}

// What a reader sees of the count in the Decisions tab, and the tab's
// title: `{ hidden, count, title }`.
function __decisionsWaits() {
  var count = document.getElementById("decisions-waits");
  return JSON.stringify({
    hidden: Boolean(count.hidden),
    count: count.textContent,
    title: __tab("decisions").title || ""
  });
}

// What a reader sees of the pane that shows the record an id refers to.
function __record() {
  return JSON.stringify({
    hidden: document.getElementById("record").hidden,
    id: document.getElementById("record-id").textContent,
    built: document.getElementById("record-built").textContent,
    text: document.getElementById("record-body").textContent
  });
}

// What a reader of the page sees of the two views, as JSON.
function __work() {
  var line = document.getElementById("map-current");
  var none = document.getElementById("map-none");
  return JSON.stringify({
    selected: __VIEWS.filter(function (n) {
      return __tab(n).getAttribute("aria-selected") === "true";
    }),
    hidden: {
      progress: document.getElementById("progress-view").hidden,
      map: document.getElementById("map-view").hidden,
      leap: document.getElementById("leap-view").hidden,
      leap_hint: document.getElementById("hint-leap").hidden,
      backlog: document.getElementById("backlog-view").hidden,
      decisions: document.getElementById("decisions-view").hidden,
      decisions_hint: document.getElementById("hint-decisions").hidden,
      metrics: document.getElementById("metrics-view").hidden,
      metrics_hint: document.getElementById("hint-metrics").hidden,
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
