// The Leap view's part of the stand-in for a browser, loaded after the
// browser's (`dom.js`). `__leapState` reads the view back as JSON.

// What a reader of the view sees, as JSON: the line at the top, when
// the document was built, the controls that step through the places
// (whether they are shown, which can be pressed and what they count),
// the place shown (its heading, each line of its orientation and the
// command that answers it), and its code: each row's line number and
// text, and the spans drawn in a colour of their own, each as its kind
// and its text.
function __leapState() {
  var built = document.getElementById("leap-built");
  var place = document.getElementById("leap-place");
  var code = document.getElementById("leap-code");
  var heading = place.all().filter(function (e) { return e.tagName === "H2"; });
  var texts = function (cls) {
    return place.having(cls).map(function (e) { return e.textContent; });
  };
  return JSON.stringify({
    line: document.getElementById("leap-line").textContent,
    built: built.textContent,
    failed: built.classList.contains("failed"),
    steps_hidden: document.getElementById("leap-steps").hidden,
    count: document.getElementById("leap-count").textContent,
    previous: !document.getElementById("leap-previous").disabled,
    next: !document.getElementById("leap-next").disabled,
    heading: heading.length ? heading[0].textContent : null,
    orientation: texts("orientation"),
    answer: texts("answer"),
    rows: code.having("row").map(function (r) {
      return [r.having("num")[1].textContent, r.having("code")[0].textContent];
    }),
    coloured: code.all().filter(function (e) {
      return e.className.indexOf("tok ") === 0;
    }).map(function (e) { return [e.className.slice(4), e.textContent]; }),
    code_scroll: code.scrollTop
  });
}
