// The Metrics view's part of the stand-in for a browser, loaded after
// the browser's (`dom.js`). The `__metrics` helpers act on the view and
// read it back as JSON.

function __metricsList() { return document.getElementById("metrics-phases"); }
function __metricsDetail() { return document.getElementById("metrics-detail"); }

// The list's rows, in order.
function __metricsRows() { return __metricsList().having("row"); }

// The row of the phase `id`.
function __metricsRow(id) {
  return __metricsRows().filter(function (r) { return r.getAttribute("data-id") === id; })[0];
}

// The text of each leaf of `el` that has text, in order.
function __leaves(el) {
  return el.all().filter(function (e) {
    return e.childNodes.length === 0 && e.textContent !== "";
  }).map(function (e) { return e.textContent; });
}

// How the phases grew, as drawn: the table's rows, the heads first,
// each the text of its cells with whether it is marked as the open
// phase's, and what the panel says where it has no table.
function __metricsGrowth() {
  var box = document.getElementById("metrics-growth");
  return {
    rows: box.all().filter(function (e) { return e.tagName === "TR"; }).map(function (r) {
      return {
        cells: r.childNodes.map(function (c) { return c.textContent; }),
        open: r.classList.contains("open")
      };
    }),
    said: box.having("quiet").map(function (e) { return e.textContent; })
  };
}

// What a reader of the view sees, as JSON: how the phases grew, the
// line at the top, the phases listed, which is picked and which has the focus, the phase
// shown (its heading, each line of its sums, and the item table's rows,
// each a list of its cells' text), the titles that keep a cell's number
// as the document has it, the text marked as not known, and each cell
// that spans several heads with how many.
function __metricsState() {
  var built = document.getElementById("metrics-built");
  var picked = __metricsRows().filter(function (r) { return r.classList.contains("picked"); });
  var focused = __metricsRows().filter(function (r) { return r === document.activeElement; });
  var detail = __metricsDetail();
  var heading = detail.all().filter(function (e) { return e.tagName === "H2"; });
  var sums = detail.having("sums");
  var table = detail.all().filter(function (e) { return e.getAttribute("data-part") === "items"; });
  var items = table.length ? table[0].childNodes.map(function (tr) {
    return tr.childNodes.map(function (c) { return c.textContent; });
  }) : [];
  var empty = detail.having("items").length ? detail.having("items")[0].having("quiet") : [];
  return JSON.stringify({
    growth: __metricsGrowth(),
    line: document.getElementById("metrics-line").textContent,
    built: built.textContent,
    failed: built.classList.contains("failed"),
    rows: __metricsRows().map(function (r) { return r.textContent; }),
    picked: picked.length ? picked[0].getAttribute("data-id") : null,
    focused: focused.length ? focused[0].getAttribute("data-id") : null,
    heading: heading.length ? heading[0].textContent : null,
    sums: sums.length ? __leaves(sums[0]) : [],
    items: items,
    no_items: empty.map(function (e) { return e.textContent; }),
    titles: detail.all().filter(function (e) { return e.title; }).map(function (e) {
      return [e.textContent, e.title];
    }),
    unknown: detail.having("unknown").map(function (e) { return e.textContent; }),
    spans: detail.all().filter(function (e) { return e.getAttribute("colspan"); }).map(function (e) {
      return [e.textContent, e.getAttribute("colspan")];
    }),
    detail_scroll: detail.scrollTop
  });
}
