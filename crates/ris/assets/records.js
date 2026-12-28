// The record an id names, read beside the view: a click on an id
// written anywhere on the page (I-7, D-4, A-2, P-3, M-12, or the start
// of an evidence id, E-1a2b3c4d) opens the record in the pane `#record`,
// as `ris show` prints it for the person who opened the window. The
// page asks the window for the record the word clicked names, at
// `record/` and the word (`crate::records::ONE`); the window answers
// from the log it holds and finds the record by the rule `ris show`
// finds one by, so nothing is run to show one. The page follows
// `records`, which says when the window last read the log, and asks
// again for the record it shows when that changes. A click on another
// id, in a view or in the pane, shows its record in place of the first;
// Escape and the pane's button close it. Only a click opens one: the
// pointer passing over an id shows the hand, as over a row that opens,
// and asks the window for nothing. A click on an id opens its record
// and does nothing else where it falls.
//
// Which id was clicked, or is under the pointer, is read from where the
// pointer is in the text the browser gives for that point
// (`caretRangeFromPoint`, or `caretPositionFromPoint` where that is what
// it has), so a line that writes several ids opens the one under the
// pointer. A word that has the form of an id and names no record opens
// nothing.

// The word in `text` that stands at `offset`, or that ends there, where
// it has the form of an id: a letter, a dash, then digits or the
// letters of a hash. Null where none does.
function idAt(text, offset) {
  "use strict";
  var form = /(^|[^A-Za-z0-9-])([A-Za-z]-[0-9A-Fa-f]+)(?![A-Za-z0-9-])/g;
  for (var m = form.exec(text); m !== null; m = form.exec(text)) {
    var start = m.index + m[1].length;
    if (offset >= start && offset <= start + m[2].length) { return m[2]; }
  }
  return null;
}

(function () {
  "use strict";
  var byId = function (id) { return document.getElementById(id); };
  var pane = byId("record");
  var doc = JSON.parse(byId("records-data").textContent);
  // The id whose record the pane shows, or null while it is closed, and
  // the record, or null where the window no longer holds it.
  var shown = null;
  var record = null;
  // How many times the page has asked for a record: only the answer to
  // the latest is drawn, so a slow answer cannot replace a later one.
  var asks = 0;

  var draw = function () {
    pane.hidden = shown === null;
    if (shown === null) { return; }
    byId("record-id").textContent = shown;
    drawBuilt(byId("record-built"), doc);
    byId("record-body").textContent = record ? record.text : "the log holds no record " + shown;
  };

  var show = function (id, held) {
    var fresh = id !== shown;
    shown = id;
    record = held;
    draw();
    if (fresh) { byId("record-body").scrollTop = 0; }
  };

  // Ask the window for the record `word` names, and hand `answered` the
  // record, or null where it names none. A request that fails, or an
  // answer that is not the window's, hands on nothing.
  var ask = function (word, answered) {
    asks += 1;
    var mine = asks;
    fetch("record/" + word, { cache: "no-store" })
      .then(function (a) { return a.ok ? a.text() : null; }, function () { return null; })
      .then(function (text) {
        if (text === null || mine !== asks) { return; }
        var answer;
        try { answer = JSON.parse(text); } catch (e) { return; }
        if (answer && answer.asked === word) { answered(answer.record); }
      });
  };

  // The text the browser gives for the point the pointer event `event`
  // is at, and where in it: `{ text, offset }`, or null where the point
  // is in no text.
  var pointed = function (event) {
    if (typeof document.caretRangeFromPoint === "function") {
      var r = document.caretRangeFromPoint(event.clientX, event.clientY);
      return r && r.startContainer.nodeType === 3 ?
        { text: r.startContainer.data, offset: r.startOffset } : null;
    }
    if (typeof document.caretPositionFromPoint === "function") {
      var p = document.caretPositionFromPoint(event.clientX, event.clientY);
      return p && p.offsetNode.nodeType === 3 ? { text: p.offsetNode.data, offset: p.offset } : null;
    }
    return null;
  };

  // The id under the pointer event `event`, or null where it is on none
  // or on a field the reader writes in. A click and a pointer move both
  // go by this one function, so the hand shows where a click opens.
  var idUnder = function (event) {
    var t = event.target;
    if (t && (/^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName) || t.isContentEditable)) { return null; }
    var at = pointed(event);
    return at === null ? null : idAt(at.text, at.offset);
  };

  // A click on an id does that and nothing else: the page listens before
  // the elements below it (the capture phase) and stops the click there,
  // so a row that opens, or picks what it writes, is left as it was. The
  // rest of such a row still opens it.
  document.addEventListener("click", function (event) {
    var word = idUnder(event);
    if (word === null) { return; }
    event.stopPropagation();
    ask(word, function (held) { if (held !== null) { show(held.id, held); } });
  }, true);

  // Each move sets the cursor of the element the pointer is on from that
  // move alone: the hand where the point is on an id, the element's own
  // cursor where it is not. The element the pointer leaves is given its
  // own cursor back, so no element keeps the hand, nor passes it to the
  // elements inside it, once the pointer is off it: the hand shows only
  // where a click opens.
  document.addEventListener("mousemove", function (event) {
    // Mutable by interface: `CSSStyleDeclaration.cursor` is where a page
    // sets the pointer's cursor, and it is set only on an element.
    event.target.style.cursor = idUnder(event) === null ? "" : "pointer";
  }, true);
  document.addEventListener("mouseout", function (event) {
    // Mutable by interface: `CSSStyleDeclaration.cursor` is where a page
    // sets the pointer's cursor, and it is set only on an element.
    event.target.style.cursor = "";
  }, true);
  byId("record-close").addEventListener("click", function () { asks += 1; show(null, null); });
  // Escape closes the pane before anything below it takes the key, so
  // the map's diff pane stays open behind it.
  document.addEventListener("keydown", function (event) {
    if (event.key !== "Escape" || shown === null || event.defaultPrevented) { return; }
    event.preventDefault();
    event.stopPropagation();
    asks += 1;
    show(null, null);
  });

  follow("records", function (later) {
    doc = later;
    draw();
    if (shown !== null) {
      var id = shown;
      ask(id, function (held) { if (shown === id) { show(id, held); } });
    }
  }, 1000);
}());
