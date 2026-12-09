// The page's side of a window that shows a page that changes: ask the
// window for the data as it is now, hand it to `draw` when it differs
// from what was last drawn, and ask again `every` milliseconds after
// each answer. The address is relative, so it is under the page's own
// address, where the window serves it; nothing else is asked for.
//
// A request that fails, or an answer that is not the data (the page
// opened somewhere other than in the window, or the window closing),
// draws nothing and is asked again. An error thrown by `draw` is not
// caught here: it is the page's, and shows where the page's errors do.
function follow(draw, every) {
  let last = null;
  const take = (text) => {
    if (text === null || text === last) return;
    let data;
    try {
      data = JSON.parse(text);
    } catch (e) {
      return;
    }
    last = text;
    draw(data);
  };
  const ask = () => {
    fetch("data", { cache: "no-store" })
      .then((answer) => (answer.ok ? answer.text() : null), () => null)
      .then(take)
      .finally(() => setTimeout(ask, every));
  };
  ask();
}
