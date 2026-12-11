// A stand-in for the parts of a browser a page's script uses, so the
// script runs in a test with no browser. It is not a DOM: elements hold
// their children, text, class, attributes and listeners, and an event
// bubbles to the element's parents. Emptying an element (setting its
// text) leaves it nothing to scroll, so its scroll position goes back to
// the top, as a browser's does once it lays the element out again.
// Focus is the browser's too: an element with a tabIndex of 0 or more
// takes it with `focus()`, `document.activeElement` names the one that
// has it, and when that element is taken out by emptying one it is
// inside, the focus goes back to the body.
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
  this.childNodes = [];
  this.parentNode = null;
  this.className = "";
  this.attrs = {};
  this.listeners = {};
  this.style = {};
  this.hidden = false;
  this.tabIndex = -1;
  this.scrollTop = 0;
  this.scrollLeft = 0;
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
El.prototype.addEventListener = function (type, fn) {
  (this.listeners[type] = this.listeners[type] || []).push(fn);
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

var __ids = {};
var __tags = {};
var __window = { listeners: {} };
var __document = { listeners: {} };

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
  addEventListener: function (type, fn) {
    (__document.listeners[type] = __document.listeners[type] || []).push(fn);
  }
};
var window = {
  innerWidth: 1200,
  innerHeight: 800,
  // The page's address, of which only the part after `#` is kept.
  location: { hash: "" },
  addEventListener: function (type, fn) {
    (__window.listeners[type] = __window.listeners[type] || []).push(fn);
  }
};

function __build(elements, dataId, data) {
  elements.forEach(function (e) {
    var el = new El(e.tag);
    Object.keys(e.attrs).forEach(function (k) { el.setAttribute(k, e.attrs[k]); });
    if (e.attrs.hidden !== undefined) { el.hidden = true; }
    if (e.attrs.id !== undefined) { __ids[e.attrs.id] = el; }
    if (!__tags.hasOwnProperty(e.tag)) { __tags[e.tag] = el; }
    if (e.tag === "body") { document.body = el; document.activeElement = el; }
    if (e.attrs.id === dataId) { el.textContent = data; }
  });
}

// Fires `type` at `el`, then at each of its parents until a listener
// stops it, as a click or a key press bubbles in a browser.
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
  for (var at = el; at !== null && !event.stopped; at = at.parentNode) {
    (at.listeners[type] || []).slice().forEach(function (fn) { fn.call(at, event); });
  }
}

// A key pressed with nothing focused: the window's listeners hear it.
function __key(key) {
  (__window.listeners.keydown || []).forEach(function (fn) { fn({ key: key }); });
}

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
