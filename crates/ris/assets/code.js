// A row of code, as every view that shows code draws one: the Map's
// diff pane and its calls view, and the Leap view. The row's colours
// are the style sheet's of the map page (`.diff .row`), which a page
// that draws a row carries.
//
// `cls` is the row's kind (`add`, `del`, `ctx`, `hunk`, `note`), `was`
// and `now` its line numbers in the file as it was and as it is (""
// for none), `sign` what stands before the code, and `text` the code.
// `spans` are the document's colours for the line: each
// `[start, end, kind]` over its text, in order. A span is drawn in its
// kind's colour and what lies between in the row's own; with none, or
// with spans that do not fit the text, the line is drawn whole in the
// row's colour.
var codeRow = (function () {
  "use strict";
  var span = function (cls, text) {
    var s = document.createElement("span");
    s.className = cls;
    s.textContent = text;
    return s;
  };
  var code = function (text, spans) {
    var c = span("code", text);
    var fits = spans !== undefined && spans.length > 0 && spans.every(function (s, i) {
      return s[0] < s[1] && s[1] <= text.length && s[0] >= (i === 0 ? 0 : spans[i - 1][1]);
    });
    if (!fits) { return c; }
    c.textContent = "";
    var at = 0;
    spans.forEach(function (s) {
      if (s[0] > at) { c.appendChild(span("", text.slice(at, s[0]))); }
      c.appendChild(span("tok " + s[2], text.slice(s[0], s[1])));
      at = s[1];
    });
    if (at < text.length) { c.appendChild(span("", text.slice(at))); }
    return c;
  };
  return function (cls, was, now, sign, text, spans) {
    var r = document.createElement("div");
    r.className = "row " + cls;
    var gutter = span("gutter", "");
    gutter.appendChild(span("num", was));
    gutter.appendChild(span("num", now));
    r.appendChild(gutter);
    r.appendChild(span("sign", sign));
    r.appendChild(code(text, spans));
    return r;
  };
}());
