// The page's side of a window that acts: ask the window to do `asked`,
// one of the acts it takes (`ris::act`), and hand `done` its answer,
// `{ ok, said }`: `said` is what the command that does the same would
// say, or its refusal. The address is relative, so it is under the
// page's own address, where the window serves it.
//
// What is asked goes as JSON in a header, in visible ASCII, which is
// what a header carries: every other character is written as its JSON
// escape, which reads back as the same text. A request that fails, or an
// answer that is not the window's (the page opened somewhere other than
// in the window, or the window closing), is handed to `done` as an
// answer that is not ok and says that none came: whether the act was
// done is then not known here, and what the page shows of the work says.
// An error thrown by `done` is not caught here: it is the page's, and
// shows where the page's errors do.
function act(asked, done) {
  const escaped = (c) => "\\u" + ("000" + c.charCodeAt(0).toString(16)).slice(-4);
  const text = JSON.stringify(asked).replace(/[\u007f-\uffff]/g, escaped);
  const unanswered = () => ({
    ok: false,
    said: "the window did not answer: what is shown here says whether it was done",
  });
  const read = (body) => {
    try {
      const answer = JSON.parse(body);
      return typeof answer.said === "string" ? answer : unanswered();
    } catch (e) {
      return unanswered();
    }
  };
  fetch("act", { method: "POST", cache: "no-store", headers: { "ris-asked": text } })
    .then((answer) => answer.text())
    .then(read, unanswered)
    .then(done);
}
