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

// The control of the list `name`: `waiting` or `taken`.
function __decisionsTab(name) { return document.getElementById("decisions-show-" + name); }

// The controls of the decision shown, in order: each takes the decision
// or is a step to taking it.
function __decisionsControls() {
  return __decisionsDetail().all().filter(function (e) {
    return e.getAttribute("data-control") !== null && e.getAttribute("data-control") !== undefined;
  });
}

// The control named `name` of the decision shown.
function __decisionsControl(name) {
  return __decisionsControls().filter(function (e) {
    return e.getAttribute("data-control") === name;
  })[0];
}

// The reader types `text` in the field `name` of the decision shown,
// as a browser fires `input` on each change of its value.
function __decisionsType(name, text) {
  var field = __decisionsControl(name);
  field.value = text;
  __fire(field, "input");
}

// What the view says the window answered, and whether as a refusal; the
// controls of the decision shown, by name, those that cannot be pressed
// and the one with the focus.
function __decisionsActing() {
  var acted = document.getElementById("decisions-acted");
  var controls = __decisionsControls();
  var name = function (e) { return e.getAttribute("data-control"); };
  var focused = controls.filter(function (e) { return e === document.activeElement; });
  return JSON.stringify({
    acted: acted.textContent,
    refused: acted.classList.contains("refused"),
    controls: controls.map(name),
    disabled: controls.filter(function (e) { return e.disabled; }).map(name),
    focused: focused.length ? name(focused[0]) : null
  });
}

// What a reader of the view sees, as JSON: the line at the top, what
// the control of each list says and which of the lists it marks as
// shown, whether the filters are hidden, the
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
    tabs: ["waiting", "taken"].map(function (name) { return __decisionsTab(name).textContent; }),
    list: ["waiting", "taken"].filter(function (name) {
      return __decisionsTab(name).getAttribute("aria-selected") === "true";
    }),
    filters_hidden: document.getElementById("decisions-filters").hidden,
    sent_back: document.getElementById("decisions-sent-back").childNodes.map(function (c) {
      return c.textContent;
    }),
    retire_requests: document.getElementById("decisions-retire-requests").childNodes.map(
      function (c) { return c.textContent; }),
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
