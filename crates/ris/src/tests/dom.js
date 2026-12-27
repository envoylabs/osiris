// A stand-in for the parts of a browser a page's script uses, so the
// script runs in a test with no browser. It is not a DOM: elements hold
// their children, text, class, attributes and listeners, and an event
// bubbles to the element's parents. Emptying an element (setting its
// text) leaves it nothing to scroll, so its scroll position goes back to
// the top, as a browser's does once it lays the element out again.
// Focus is the browser's too: an element with a tabIndex of 0 or more
// takes it with `focus()`, `document.activeElement` names the one that
// has it, and when that element is taken out by emptying one it is
// inside, the focus goes back to the body. Setting the page's address
// to a fragment that is an element's id moves the focus as a browser's
// scrolling to a fragment does: to that element when it can take the
// focus, and otherwise to the body (HTML, "scroll to the fragment":
// "Run the focusing steps for target, with the Document's viewport as
// the fallback target").
//
// An event goes first down to its element, to what listens in the
// capture phase, then from its element to each of its parents, the
// document and the window, as a click or a key press goes in a browser.
// A key is pressed where the focus is.
//
// No style sheet is read: `getComputedStyle` gives what an element's
// own `style` says, so a test that needs a rule of the page's sheet
// sets it on the element, with its sizes (`scrollWidth`, `clientWidth`).
//
// Time is the test's: `Date.now()` reads the clock `__clock(ms)` sets
// (0 until one does), and a callback given to `setInterval` runs only
// when the test says time has passed, with `__tick()`.
//
// `__build(elements, dataId, data)` makes the page's elements from its
// markup: each is `{ tag, attrs }`, and `data` is the text of the
// element with the id `dataId`, which holds the document. A page's own
// helpers, loaded after this, act on the page and read it back as JSON.

function El(tag) {
  this.tagName = tag.toUpperCase();
  this.nodeType = 1;
  this.childNodes = [];
  this.parentNode = null;
  this.className = "";
  this.attrs = {};
  this.listeners = {};
  this.captures = {};
  this.style = {};
  this.hidden = false;
  this.tabIndex = -1;
  this.scrollTop = 0;
  this.scrollLeft = 0;
  this.scrollWidth = 0;
  this.clientWidth = 0;
  this.offsetWidth = 0;
  this.offsetHeight = 0;
  this._text = "";
  var self = this;
  var names = function () {
    return self.className.split(" ").filter(function (c) { return c !== ""; });
  };
  this.classList = {
    contains: function (c) { return names().indexOf(c) >= 0; },
    toggle: function (c, on) {
      var has = names().indexOf(c) >= 0;
      var want = on === undefined ? !has : Boolean(on);
      if (want && !has) { self.className = names().concat([c]).join(" "); }
      if (!want && has) {
        self.className = names().filter(function (d) { return d !== c; }).join(" ");
      }
      return want;
    }
  };
}
Object.defineProperty(El.prototype, "textContent", {
  get: function () {
    return this._text + this.childNodes.map(function (c) { return c.textContent; }).join("");
  },
  set: function (text) {
    if (this.all().indexOf(document.activeElement) >= 0) {
      document.activeElement = document.body;
    }
    this.childNodes.forEach(function (c) { c.parentNode = null; });
    this.childNodes = [];
    this._text = String(text);
    this.scrollTop = 0;
    this.scrollLeft = 0;
  }
});
El.prototype.appendChild = function (child) {
  child.parentNode = this;
  this.childNodes.push(child);
  return child;
};
El.prototype.setAttribute = function (name, value) {
  if (name === "class") { this.className = String(value); return; }
  this.attrs[name] = String(value);
};
El.prototype.getAttribute = function (name) {
  if (name === "class") { return this.className; }
  return name in this.attrs ? this.attrs[name] : null;
};
El.prototype.addEventListener = function (type, fn, options) {
  __listen(this, type, fn, options);
};
// Takes the focus when it can have it; a browser's options (such as
// `preventScroll`) change nothing here.
El.prototype.focus = function () {
  if (this.tabIndex >= 0) { document.activeElement = this; }
};
El.prototype.getBoundingClientRect = function () {
  return { top: 0, bottom: 40, left: 0, right: 0, width: 0, height: 0 };
};
// Every element below this one, in document order.
El.prototype.all = function () {
  var out = [];
  this.childNodes.forEach(function (c) { out.push(c); out = out.concat(c.all()); });
  return out;
};
// The elements below this one that have the class `c`, in order.
El.prototype.having = function (c) {
  return this.all().filter(function (e) { return e.classList.contains(c); });
};

// Adds `fn` to what listens for `type` on `at`: in the capture phase
// where `options` is true or holds `capture: true`, as a browser reads
// the third argument of `addEventListener`, and otherwise as the event
// bubbles.
function __listen(at, type, fn, options) {
  var capture = options === true || Boolean(options && options.capture);
  var into = capture ? at.captures : at.listeners;
  (into[type] = into[type] || []).push(fn);
}

var __ids = {};
var __tags = {};
var __window = { listeners: {}, captures: {} };
var __document = { listeners: {}, captures: {} };

var document = {
  body: null,
  activeElement: null,
  hidden: false,
  getElementById: function (id) { return __ids.hasOwnProperty(id) ? __ids[id] : null; },
  createElement: function (tag) { return new El(tag); },
  querySelector: function (sel) {
    if (sel.charAt(0) === "#") { return document.getElementById(sel.slice(1)); }
    return __tags.hasOwnProperty(sel) ? __tags[sel] : null;
  },
  addEventListener: function (type, fn, options) {
    __listen(__document, type, fn, options);
  }
};
// The element of the page whose id is `id`, whether in its markup or
// drawn by its script, or null when none is.
function __named(id) {
  if (__ids.hasOwnProperty(id)) { return __ids[id]; }
  var found = null;
  Object.keys(__ids).forEach(function (k) {
    __ids[k].all().forEach(function (e) {
      if (found === null && e.getAttribute("id") === id) { found = e; }
    });
  });
  return found;
}

// The page's address, of which only the part from `#` is kept.
var __hash = "";
var window = {
  innerWidth: 1200,
  innerHeight: 800,
  location: {
    get hash() { return __hash; },
    set hash(value) {
      var h = String(value);
      __hash = h === "" || h.charAt(0) === "#" ? h : "#" + h;
      var target = __hash === "" ? null : __named(__hash.slice(1));
      if (target !== null) {
        document.activeElement = target.tabIndex >= 0 ? target : document.body;
      }
    }
  },
  getComputedStyle: function (el) {
    return { overflowX: el.style.overflowX || el.style.overflow || "visible" };
  },
  addEventListener: function (type, fn, options) {
    __listen(__window, type, fn, options);
  }
};
var getComputedStyle = window.getComputedStyle;

function __build(elements, dataId, data) {
  elements.forEach(function (e) {
    var el = new El(e.tag);
    Object.keys(e.attrs).forEach(function (k) { el.setAttribute(k, e.attrs[k]); });
    if (e.attrs.hidden !== undefined) { el.hidden = true; }
    if (e.attrs.tabindex !== undefined) { el.tabIndex = Number(e.attrs.tabindex); }
    if (e.attrs.id !== undefined) { __ids[e.attrs.id] = el; }
    if (!__tags.hasOwnProperty(e.tag)) { __tags[e.tag] = el; }
    if (e.tag === "body") { document.body = el; document.activeElement = el; }
    if (e.attrs.id === dataId) { el.textContent = data; }
  });
}

// Fires `type` at `el` as a click or a key press goes in a browser,
// until a listener stops it: first to what listens in the capture phase
// on the window, the document, and each of `el`'s parents from the
// outermost down to `el`; then as it bubbles, to `el`, each of its
// parents, the document and the window.
function __fire(el, type, props) {
  var event = {
    type: type,
    target: el,
    defaultPrevented: false,
    stopped: false,
    stopPropagation: function () { this.stopped = true; },
    preventDefault: function () { this.defaultPrevented = true; }
  };
  Object.keys(props || {}).forEach(function (k) { event[k] = props[k]; });
  var up = [];
  for (var at = el; at !== null; at = at.parentNode) { up.push(at); }
  var heard = function (on, listening) {
    if (event.stopped) { return; }
    (listening[type] || []).slice().forEach(function (fn) { fn.call(on, event); });
  };
  [__window, __document].concat(up.slice().reverse()).forEach(function (on) {
    heard(on, on.captures);
  });
  up.concat([__document, __window]).forEach(function (on) { heard(on, on.listeners); });
}

// Where the pointer is in the page's text, as a browser gives it for a
// point (`caretRangeFromPoint`): the text under it and the place in
// that text. Null, as over no text, but while `__pointAt` puts the
// pointer on an element's text.
var __caret = null;
document.caretRangeFromPoint = function () { return __caret; };

// The pointer at the character `offset` of the text of `el`, an element
// that holds only text, with `type` fired at it there: a `click` is the
// reader clicking that character, a `mousemove` passing over it.
function __pointAt(el, offset, type) {
  __caret = { startContainer: { nodeType: 3, data: el.textContent }, startOffset: offset };
  __fire(el, type, { clientX: 0, clientY: 0 });
  __caret = null;
}

// A key pressed where the focus is, the body when nothing has it.
function __key(key) { __fire(document.activeElement, "keydown", { key: key }); }

// The reader clicks where nothing takes the focus: it goes to the body.
function __blur() { document.activeElement = document.body; }

// The window gains or loses the reader's attention: `focus` or `blur`.
function __windowEvent(type) {
  (__window.listeners[type] || []).forEach(function (fn) { fn({ type: type }); });
}

var __now = 0;
Date.now = function () { return __now; };
function __clock(ms) { __now = ms; }

var __timers = [];
function setInterval(fn) {
  __timers.push(fn);
  return __timers.length;
}
// Each timer's callback runs once, as time passing would run it.
function __tick() { __timers.slice().forEach(function (fn) { fn(); }); }

// The page is hidden (minimised, another tab) or shown again.
function __visibility(hidden) {
  document.hidden = hidden;
  (__document.listeners.visibilitychange || []).forEach(function (fn) {
    fn({ type: "visibilitychange" });
  });
}
