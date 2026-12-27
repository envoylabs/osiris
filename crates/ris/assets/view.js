// What the views of the window's page share: the making of an element
// and its placing in another, the line that says when a view's document
// was built, the parts of the page's address a view keeps, the keys a
// view takes and steps through its list by, who the window acts as for a
// view that asks it to, and the line that says what the window answered.
// Each is stated here once, and a view's own script calls it. The
// progress page, written on its own as well as in the window, carries
// this script there too.

// A new element of the kind `tag`, of the class `cls` where it is given
// one, holding the text `text` where there is any. It is put in nothing.
function el(tag, cls, text) {
  "use strict";
  var e = document.createElement(tag);
  if (cls) { e.className = cls; }
  if (text !== undefined) { e.textContent = text; }
  return e;
}

// `child`, put last in `parent`.
function add(parent, child) {
  "use strict";
  parent.appendChild(child);
  return child;
}

// When the document `doc` was built, by the reader's clock, written in
// the element `p`: marked when the document is older than a following
// window ever leaves one, or when the latest look at the work failed.
function drawBuilt(p, doc) {
  "use strict";
  var pad = function (n) { return (n < 10 ? "0" : "") + n; };
  var stale = Date.now() - doc.built_at > doc.stale_after_seconds * 1000;
  var at = new Date(doc.built_at);
  var text = "built " + pad(at.getHours()) + ":" + pad(at.getMinutes()) + ":" +
    pad(at.getSeconds());
  if (doc.look_error) { text += "; the latest look at the work failed: " + doc.look_error; }
  if (stale) {
    text = "stale: " + text + "; this window has stopped following the work: " +
      "close it and run ris ui again";
  }
  p.textContent = text;
  p.classList.toggle("stale", stale);
  p.classList.toggle("failed", Boolean(doc.look_error));
}

// The part `name` of the page's address (`name=value`, among the parts
// it holds), or "" when it has none.
function addressed(name) {
  "use strict";
  var part = new RegExp("(?:^#|&)" + name + "=([^&]*)(?=&|$)").exec(window.location.hash);
  return part ? decodeURIComponent(part[1]) : "";
}

// Keep `parts` in the page's address, each a `name=value` as it is to
// stand there, in place of every part listed in `ours`, and beside the
// parts the page keeps there for anything else.
function keepAddressed(ours, parts) {
  "use strict";
  var kept = window.location.hash.replace(/^#/, "").split("&").filter(function (p) {
    return p !== "" && ours.indexOf(p.split("=")[0]) < 0;
  }).concat(parts);
  var want = kept.length ? "#" + kept.join("&") : "";
  if (window.location.hash !== want) { window.location.hash = want; }
}

// The key of the key press `event` where the view `view` takes it: one
// of the letters `keys`, pressed with no modifier while that view is
// the one shown (the page says which on its body, `data-shown`),
// wherever the focus is but in a field that takes text or a choice. A
// key taken already, or any other, is null and is left as it is.
function viewKey(event, view, keys) {
  "use strict";
  var key = event.key;
  if (typeof key !== "string" || key.length !== 1 || keys.indexOf(key) < 0) { return null; }
  if (event.defaultPrevented || document.body.getAttribute("data-shown") !== view) { return null; }
  if (event.altKey || event.ctrlKey || event.metaKey) { return null; }
  var t = event.target;
  if (t && (/^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName) || t.isContentEditable)) { return null; }
  return key;
}

// Who the window does what a view asks as, which the page that holds
// the views is written with (the element `work-acts-as`); null where
// nothing acts for the page (no such page, or no script to ask with),
// and a view then asks nothing. It is shown, and is no part of what is
// asked: the window knows who opened it.
function actsAs() {
  "use strict";
  var data = document.getElementById("work-acts-as");
  return data && typeof act === "function" ? JSON.parse(data.textContent) : null;
}

// An actor in words: the person, or a seat by its name.
function who(actor) {
  "use strict";
  return actor.kind === "person" ? "the person" : actor.seat;
}

// What the window said of the last thing a view asked of it, written in
// the element `p`: that it has been asked and has not answered while
// `asking`, or else what it said in the answer `answered` (null where
// nothing was asked yet) after `prefix`, marked where it refused.
function drawActed(p, asking, answered, prefix) {
  "use strict";
  p.textContent = asking ? "asked the window; waiting for its answer" :
    (answered ? prefix + answered.said : "");
  p.classList.toggle("refused", !asking && answered !== null && !answered.ok);
}

// The entry of `order` a step from `chosen`: the next for the key `n`,
// the one before for `p`. Null where there is none that way.
function stepped(order, chosen, key) {
  "use strict";
  var at = order.indexOf(chosen) + (key === "n" ? 1 : -1);
  return at < 0 || at >= order.length ? null : order[at];
}
