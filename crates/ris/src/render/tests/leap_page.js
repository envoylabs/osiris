// The Leap view's part of the stand-in for a browser, loaded after the
// browser's (`dom.js`). `__leapState` reads the view back as JSON.

// What a reader of the view sees, as JSON: the line at the top, when
// the document was built, the controls that step through the places
// (whether they are shown, which can be pressed and what they count),
// the place shown (its heading, each line of its orientation, each line
// of what was answered there and the commands that answer it), and its
// code: each row's line number and text, and the spans drawn in a
// colour of their own, each as its kind and its text. Of answering in
// the window: whether its controls are shown and who they say the
// window acts as, what is typed of what is wrong and of the item it
// bears on, the controls that cannot be pressed, what the window said
// of the last answer and whether that was a refusal, and the id of the
// element with the keyboard's focus.
function __leapState() {
  var built = document.getElementById("leap-built");
  var place = document.getElementById("leap-shown");
  var commands = document.getElementById("leap-commands");
  var code = document.getElementById("leap-code");
  var acted = document.getElementById("leap-acted");
  var answering = document.getElementById("leap-answering");
  var heading = place.all().filter(function (e) { return e.tagName === "H2"; });
  var texts = function (box, cls) {
    return box.having(cls).map(function (e) { return e.textContent; });
  };
  return JSON.stringify({
    said: texts(place, "said"),
    answering: !answering.hidden,
    answering_as: document.getElementById("leap-answering-as").textContent,
    wrong: document.getElementById("leap-wrong").value,
    about: document.getElementById("leap-about").value,
    disabled: ["leap-nothing-wrong", "leap-record"].filter(function (id) {
      return Boolean(document.getElementById(id).disabled);
    }),
    acted: acted.textContent,
    refused: acted.classList.contains("refused"),
    focused: document.activeElement.getAttribute("id"),
    line: document.getElementById("leap-line").textContent,
    built: built.textContent,
    failed: built.classList.contains("failed"),
    steps_hidden: document.getElementById("leap-steps").hidden,
    count: document.getElementById("leap-count").textContent,
    previous: !document.getElementById("leap-previous").disabled,
    next: !document.getElementById("leap-next").disabled,
    heading: heading.length ? heading[0].textContent : null,
    orientation: texts(place, "orientation"),
    answer: texts(commands, "answer"),
    rows: code.having("row").map(function (r) {
      return [r.having("num")[1].textContent, r.having("code")[0].textContent];
    }),
    coloured: code.all().filter(function (e) {
      return e.className.indexOf("tok ") === 0;
    }).map(function (e) { return [e.className.slice(4), e.textContent]; }),
    code_scroll: code.scrollTop
  });
}
