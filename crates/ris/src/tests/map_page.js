// The map page's part of the stand-in for a browser, loaded after the
// browser's (`dom.js`). d3 is replaced by a stub that accepts any chain
// of calls and draws nothing, so the graph's drawing is not exercised
// here; the list, the view switch and the pane are plain DOM and are.
// The `__` helpers below act on the page and read it back as JSON.

var d3 = (function () {
  var chain = new Proxy(function () {}, {
    get: function (target, key) {
      if (key === Symbol.toPrimitive) { return function () { return 0; }; }
      return chain;
    },
    apply: function () { return chain; }
  });
  var max = function (values, of) {
    var most;
    values.forEach(function (v) {
      var x = of(v);
      if (most === undefined || x > most) { most = x; }
    });
    return most;
  };
  return new Proxy({}, {
    get: function (target, key) { return key === "max" ? max : chain; }
  });
}());

function __rows() {
  return document.getElementById("list-rows").childNodes.filter(function (tr) {
    return tr.classList.contains("file");
  });
}

// What the expanded rows hold, in order: every child of their cells.
function __detail() {
  var out = [];
  document.getElementById("list-rows").childNodes.forEach(function (tr) {
    if (!tr.classList.contains("marks")) { return; }
    tr.childNodes.forEach(function (td) { out = out.concat(td.childNodes); });
  });
  return out;
}
// The folds: each holds a row's lines one step from an effect.
function __folds() {
  return __detail().filter(function (el) { return el.classList.contains("steps"); });
}
// The buttons that open them, in the same order.
function __unfolds() {
  return __detail().filter(function (el) { return el.tagName === "BUTTON"; });
}
// The marked lines an expanded row shows, outside any fold.
function __marks() {
  return __detail().filter(function (el) {
    return el.tagName === "DIV" && !el.classList.contains("steps");
  });
}
// The lines one step from an effect, inside the folds.
function __steps() {
  var out = [];
  __folds().forEach(function (fold) { out = out.concat(fold.childNodes); });
  return out;
}
// The marked lines that open a function in the calls view.
function __opening() {
  return __marks().filter(function (div) { return div.classList.contains("go"); });
}

// The rows of code under the element `id`, as JSON: each with its
// class, its code's text whole, and its coloured spans as
// `[text, kind]`.
function __code(id) {
  var rows = document.getElementById(id).all().filter(function (e) {
    return e.className.indexOf("row ") === 0;
  });
  return JSON.stringify(rows.map(function (r) {
    var code = r.childNodes.filter(function (e) { return e.className === "code"; })[0];
    return {
      row: r.className.slice(4),
      text: code.textContent,
      spans: code.childNodes.filter(function (e) {
        return e.className.indexOf("tok ") === 0;
      }).map(function (e) { return [e.textContent, e.className.slice(4)]; })
    };
  }));
}

function __click(id) { __fire(document.getElementById(id), "click"); }
function __clickMark(i) { __fire(__opening()[i], "click"); }
function __clickUnfold(i) { __fire(__unfolds()[i], "click"); }
function __clickStep(i) { __fire(__steps()[i], "click"); }
function __clickRow(i) { __fire(__rows()[i], "click"); }

// What a reader of the page sees, as JSON.
function __state() {
  var pressed = {};
  ["list", "graph", "calls"].forEach(function (v) {
    pressed[v] = document.getElementById("view-" + v).getAttribute("aria-pressed");
  });
  var body = document.getElementById("pane-body");
  return JSON.stringify({
    body: document.body.className,
    pressed: pressed,
    rows: __rows().map(function (tr) {
      return {
        path: tr.all().filter(function (e) { return e.className === "path"; })[0].textContent,
        picked: tr.classList.contains("picked")
      };
    }),
    marks: __marks().map(function (div) {
      return { text: div.textContent, opens: div.classList.contains("go") };
    }),
    steps: __steps().map(function (div) {
      return { text: div.textContent, opens: div.classList.contains("go") };
    }),
    folds: __folds().map(function (fold, i) {
      return { label: __unfolds()[i].textContent, hidden: fold.hidden };
    }),
    list_top: document.getElementById("list").style.top || "",
    pane_path: document.getElementById("pane-path").textContent,
    pane_rows: body.all().filter(function (e) {
      return e.className.indexOf("row ") === 0;
    }).map(function (e) { return e.className.slice(4); }),
    pane_text: body.textContent,
    calls_note: document.getElementById("calls-note").textContent
  });
}
