/**
 * UI Logic, DOM Structure & Click-Only Invariant Tests for DJMAX-Stash GUI.
 *
 *   node tests/test_ui_logic.mjs
 *
 * Exercises:
 *   1. Direct pure helpers exported by `src/gui/ui.js`
 *   2. Static DOM / CSS / read-only Sheet structural invariants in `src/gui/ui.html` & `src/gui/ui.css`
 *   3. Real `src/gui/ui.js` event handlers & DOM updates inside an isolated HTML DOM harness
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const UI_HTML_PATH = join(ROOT, "src", "gui", "ui.html");
const UI_CSS_PATH = join(ROOT, "src", "gui", "ui.css");
const UI_JS_PATH = join(ROOT, "src", "gui", "ui.js");

const require = createRequire(import.meta.url);
const uiApi = require(UI_JS_PATH);

let passed = 0;
let failed = 0;

function check(name, condition, detail = "") {
  if (condition) {
    passed += 1;
    console.log(`  ok   ${name}`);
  } else {
    failed += 1;
    console.log(`  FAIL ${name}${detail ? ` -- ${detail}` : ""}`);
  }
}

// ---------------------------------------------------------------------------
// Minimal HTML / CSS-Selector DOM Harness for running real `src/gui/ui.js`
// ---------------------------------------------------------------------------

const VOID_TAGS = new Set([
  "area", "base", "br", "col", "embed", "hr", "img", "input",
  "link", "meta", "param", "source", "track", "wbr",
]);

function decodeEntities(s) {
  return String(s || "")
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

function kebabToCamel(s) {
  return s.replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
}

function camelToKebab(s) {
  return s.replace(/[A-Z]/g, (ch) => "-" + ch.toLowerCase());
}

class MiniElement {
  constructor(tagName, ownerDocument) {
    this.tagName = String(tagName || "div").toUpperCase();
    this.ownerDocument = ownerDocument;
    this.parentNode = null;
    this.children = [];
    this.attrs = new Map();
    this.listeners = new Map();
    this._value = "";
    this._checked = false;
    this._disabled = false;
    this._text = "";
    this.style = {};
    this.scrollTop = 0;
    this.scrollHeight = 0;
    this.paused = true;
    this._loadCount = 0;

    const self = this;
    this.classList = {
      add(...names) {
        const set = self._classSet();
        for (const n of names) if (n) set.add(n);
        self._setClassSet(set);
      },
      remove(...names) {
        const set = self._classSet();
        for (const n of names) set.delete(n);
        self._setClassSet(set);
      },
      toggle(name, force) {
        const set = self._classSet();
        const shouldAdd = force === undefined ? !set.has(name) : Boolean(force);
        if (shouldAdd) set.add(name);
        else set.delete(name);
        self._setClassSet(set);
        return shouldAdd;
      },
      contains(name) {
        return self._classSet().has(name);
      },
    };

    this.dataset = new Proxy(
      {},
      {
        get(_, prop) {
          if (typeof prop !== "string") return undefined;
          return self.attrs.get("data-" + camelToKebab(prop));
        },
        set(_, prop, val) {
          if (typeof prop !== "string") return true;
          self.setAttribute("data-" + camelToKebab(prop), String(val));
          return true;
        },
      }
    );
  }

  _classSet() {
    const raw = this.attrs.get("class") || "";
    return new Set(raw.split(/\s+/).filter(Boolean));
  }

  _setClassSet(set) {
    if (set.size === 0) this.attrs.delete("class");
    else this.attrs.set("class", Array.from(set).join(" "));
  }

  get className() {
    return this.attrs.get("class") || "";
  }

  set className(val) {
    this.attrs.set("class", String(val || ""));
  }

  get id() {
    return this.attrs.get("id") || "";
  }

  set id(val) {
    this.attrs.set("id", String(val || ""));
  }

  get value() {
    if (this.tagName === "SELECT" && !this._value && this.children.length > 0) {
      const opt = this.children.find((c) => c.tagName === "OPTION");
      if (opt) return opt.attrs.get("value") ?? opt.textContent;
    }
    return this._value;
  }

  set value(v) {
    this._value = String(v ?? "");
  }

  get checked() {
    return this._checked;
  }

  set checked(v) {
    this._checked = Boolean(v);
  }

  get disabled() {
    return this._disabled;
  }

  set disabled(v) {
    this._disabled = Boolean(v);
    if (this._disabled) this.attrs.set("disabled", "");
    else this.attrs.delete("disabled");
  }

  get childElementCount() {
    return this.children.length;
  }

  get firstElementChild() {
    return this.children[0] || null;
  }

  get nextElementSibling() {
    if (!this.parentNode) return null;
    const idx = this.parentNode.children.indexOf(this);
    return idx >= 0 ? this.parentNode.children[idx + 1] || null : null;
  }

  get textContent() {
    if (this.children.length === 0) return this._text;
    return this._text + this.children.map((c) => c.textContent).join("");
  }

  set textContent(val) {
    this.children = [];
    this._text = String(val ?? "");
  }

  get innerHTML() {
    return this.children.map((c) => c.outerHTML()).join("") || this._text;
  }

  set innerHTML(html) {
    this.children = [];
    this._text = "";
    const parsed = parseHtmlFragment(String(html || ""), this.ownerDocument);
    for (const child of parsed) {
      this.appendChild(child);
    }
    // Keep track of text-only nodes appended to fragment root
    if (parsed._rootText) this._text = parsed._rootText;
  }

  outerHTML() {
    const tag = this.tagName.toLowerCase();
    const attrStr = Array.from(this.attrs.entries())
      .map(([k, v]) => (v === "" ? k : `${k}="${v}"`))
      .join(" ");
    const open = attrStr ? `<${tag} ${attrStr}>` : `<${tag}>`;
    if (VOID_TAGS.has(tag)) return open;
    return `${open}${this._text}${this.children.map((c) => c.outerHTML()).join("")}</${tag}>`;
  }

  setAttribute(name, val) {
    const key = String(name).toLowerCase();
    this.attrs.set(key, String(val ?? ""));
    if (key === "value") this._value = String(val ?? "");
    if (key === "checked") this._checked = true;
    if (key === "disabled") this._disabled = true;
  }

  getAttribute(name) {
    return this.attrs.get(String(name).toLowerCase()) ?? null;
  }

  removeAttribute(name) {
    const key = String(name).toLowerCase();
    this.attrs.delete(key);
    if (key === "disabled") this._disabled = false;
  }

  get src() {
    return this.attrs.get("src") || "";
  }

  set src(val) {
    if (val === undefined || val === null || val === "") {
      this.attrs.delete("src");
    } else {
      this.attrs.set("src", String(val));
    }
  }

  play() {
    this.paused = false;
    return Promise.resolve();
  }

  pause() {
    this.paused = true;
  }

  load() {
    this._loadCount += 1;
  }

  appendChild(child) {
    if (child.parentNode) {
      const idx = child.parentNode.children.indexOf(child);
      if (idx >= 0) child.parentNode.children.splice(idx, 1);
    }
    child.parentNode = this;
    this.children.push(child);
    return child;
  }

  removeChild(child) {
    const idx = this.children.indexOf(child);
    if (idx >= 0) {
      this.children.splice(idx, 1);
      child.parentNode = null;
    }
    return child;
  }

  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(fn);
  }

  dispatchEvent(ev) {
    ev.target = ev.target || this;
    ev.defaultPrevented = false;
    ev.preventDefault = () => {
      ev.defaultPrevented = true;
    };
    let stopped = false;
    ev.stopPropagation = () => {
      stopped = true;
    };
    let cur = this;
    while (cur && !stopped) {
      ev.currentTarget = cur;
      const list = cur.listeners.get(ev.type) || [];
      for (const fn of list) {
        fn.call(cur, ev);
      }
      cur = ev.bubbles === false ? null : cur.parentNode;
    }
    if (!stopped && ev.bubbles !== false && this.ownerDocument && typeof this.ownerDocument._dispatchDocEvent === "function") {
      ev.currentTarget = this.ownerDocument;
      this.ownerDocument._dispatchDocEvent(ev);
    }
    return !ev.defaultPrevented;
  }

  click() {
    if (this.disabled) return;
    this.dispatchEvent({ type: "click", bubbles: true, clientX: 10, clientY: 10 });
  }

  focus() {
    if (this.ownerDocument) this.ownerDocument.activeElement = this;
  }

  select() {}
  scrollIntoView() {}
  getBoundingClientRect() {
    return { left: 0, right: 400, top: 0, bottom: 20, width: 400, height: 20 };
  }
  setPointerCapture() {}
  releasePointerCapture() {}

  matches(selector) {
    return matchesSelector(this, selector);
  }

  closest(selector) {
    const parts = splitSelectorList(selector);
    let cur = this;
    while (cur) {
      for (const sel of parts) {
        if (matchesSimpleOrCompound(cur, sel)) return cur;
      }
      cur = cur.parentNode;
    }
    return null;
  }

  querySelectorAll(selector) {
    const parts = splitSelectorList(selector);
    const out = [];
    const walk = (node) => {
      for (const c of node.children) {
        if (parts.some((sel) => matchesSelector(c, sel))) {
          out.push(c);
        }
        walk(c);
      }
    };
    walk(this);
    return out;
  }

  querySelector(selector) {
    return this.querySelectorAll(selector)[0] || null;
  }
}

function splitSelectorList(selector) {
  const out = [];
  let cur = "";
  let inBracket = false;
  let quote = "";
  for (const ch of String(selector || "")) {
    if (quote) {
      cur += ch;
      if (ch === quote) quote = "";
    } else if (ch === '"' || ch === "'") {
      cur += ch;
      quote = ch;
    } else if (ch === "[") {
      cur += ch;
      inBracket = true;
    } else if (ch === "]") {
      cur += ch;
      inBracket = false;
    } else if (ch === "," && !inBracket) {
      if (cur.trim()) out.push(cur.trim());
      cur = "";
    } else {
      cur += ch;
    }
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

function matchesSimpleOrCompound(el, compound) {
  if (!el || !el.tagName) return false;
  let s = compound.trim();
  if (!s) return false;

  // Attribute selectors [...]
  const attrMatches = [];
  s = s.replace(/\[([^\]]+)\]/g, (_, inner) => {
    const eq = inner.indexOf("=");
    if (eq < 0) {
      attrMatches.push({ key: inner.trim().toLowerCase(), val: null });
    } else {
      const key = inner.slice(0, eq).trim().toLowerCase();
      let val = inner.slice(eq + 1).trim();
      if (
        (val.startsWith('"') && val.endsWith('"')) ||
        (val.startsWith("'") && val.endsWith("'"))
      ) {
        val = val.slice(1, -1);
      }
      attrMatches.push({ key, val });
    }
    return "";
  });

  for (const am of attrMatches) {
    if (!el.attrs.has(am.key)) return false;
    if (am.val !== null && el.attrs.get(am.key) !== am.val) return false;
  }

  // Extract #id and .class tokens and optional tag
  const ids = [];
  const classes = [];
  s = s.replace(/#([A-Za-z0-9_-]+)/g, (_, id) => {
    ids.push(id);
    return "";
  });
  s = s.replace(/\.([A-Za-z0-9_-]+)/g, (_, cls) => {
    classes.push(cls);
    return "";
  });
  const tag = s.trim();
  if (tag && tag !== "*" && el.tagName.toLowerCase() !== tag.toLowerCase()) {
    return false;
  }
  for (const id of ids) {
    if (el.id !== id) return false;
  }
  for (const cls of classes) {
    if (!el.classList.contains(cls)) return false;
  }
  return true;
}

function splitDescendantParts(selector) {
  const out = [];
  let cur = "";
  let inBracket = false;
  let quote = "";
  for (const ch of String(selector || "").trim()) {
    if (quote) {
      cur += ch;
      if (ch === quote) quote = "";
    } else if (ch === '"' || ch === "'") {
      cur += ch;
      quote = ch;
    } else if (ch === "[") {
      cur += ch;
      inBracket = true;
    } else if (ch === "]") {
      cur += ch;
      inBracket = false;
    } else if (/\s/.test(ch) && !inBracket) {
      if (cur) {
        out.push(cur);
        cur = "";
      }
    } else {
      cur += ch;
    }
  }
  if (cur) out.push(cur);
  return out;
}

function matchesSelector(el, selector) {
  const parts = splitDescendantParts(selector);
  if (parts.length === 0) return false;
  if (!matchesSimpleOrCompound(el, parts[parts.length - 1])) return false;
  let cur = el.parentNode;
  for (let i = parts.length - 2; i >= 0; i--) {
    while (cur && !matchesSimpleOrCompound(cur, parts[i])) {
      cur = cur.parentNode;
    }
    if (!cur) return false;
    cur = cur.parentNode;
  }
  return true;
}

function parseAttributes(attrText, el) {
  const re = /([A-Za-z_:][A-Za-z0-9_.:-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g;
  let m;
  while ((m = re.exec(attrText)) !== null) {
    const key = m[1].toLowerCase();
    const val = decodeEntities(m[2] ?? m[3] ?? m[4] ?? "");
    el.setAttribute(key, val);
  }
}

function parseHtmlFragment(html, doc) {
  const rootChildren = [];
  let rootText = "";
  const stack = [];
  const tokenRe = /<!--[\s\S]*?-->|<\/([A-Za-z0-9-]+)\s*>|<([A-Za-z0-9-]+)([^>]*?)(\/?)>/g;
  let lastIdx = 0;
  let m;

  const appendText = (raw) => {
    const txt = decodeEntities(raw);
    if (!txt) return;
    if (stack.length > 0) {
      const top = stack[stack.length - 1];
      top._text += txt;
    } else if (txt.trim()) {
      rootText += txt;
    }
  };

  while ((m = tokenRe.exec(html)) !== null) {
    if (m.index > lastIdx) {
      appendText(html.slice(lastIdx, m.index));
    }
    lastIdx = tokenRe.lastIndex;

    if (m[0].startsWith("<!--")) continue;

    if (m[1]) {
      // Closing tag
      const closeName = m[1].toUpperCase();
      for (let i = stack.length - 1; i >= 0; i--) {
        if (stack[i].tagName === closeName) {
          stack.length = i;
          break;
        }
      }
      continue;
    }

    const tagName = m[2].toLowerCase();
    const attrText = m[3] || "";
    const selfClose = m[4] === "/" || VOID_TAGS.has(tagName);
    const el = new MiniElement(tagName, doc);
    parseAttributes(attrText, el);

    if (stack.length > 0) {
      stack[stack.length - 1].appendChild(el);
    } else {
      rootChildren.push(el);
    }

    if (!selfClose && tagName !== "script" && tagName !== "style") {
      stack.push(el);
    } else if (!selfClose && (tagName === "script" || tagName === "style")) {
      // Skip until matching closing tag
      const endTag = `</${tagName}>`;
      const endIdx = html.toLowerCase().indexOf(endTag, tokenRe.lastIndex);
      if (endIdx >= 0) {
        tokenRe.lastIndex = endIdx + endTag.length;
        lastIdx = tokenRe.lastIndex;
      }
    }
  }
  if (lastIdx < html.length) {
    appendText(html.slice(lastIdx));
  }
  rootChildren._rootText = rootText;
  return rootChildren;
}

function createUiTestHarness() {
  const html = readFileSync(UI_HTML_PATH, "utf8");
  const jsSource = readFileSync(UI_JS_PATH, "utf8");

  const docListeners = new Map();
  const winListeners = new Map();
  const postedIpc = [];
  const fetchCalls = [];

  const doc = {
    body: null,
    activeElement: null,
    createElement(tag) {
      return new MiniElement(tag, doc);
    },
    getElementById(id) {
      const walk = (node) => {
        for (const c of node.children) {
          if (c.id === id) return c;
          const hit = walk(c);
          if (hit) return hit;
        }
        return null;
      };
      return doc.body ? walk(doc.body) : null;
    },
    querySelectorAll(sel) {
      return doc.body ? doc.body.querySelectorAll(sel) : [];
    },
    querySelector(sel) {
      return doc.body ? doc.body.querySelector(sel) : null;
    },
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, []);
      docListeners.get(type).push(fn);
    },
    _dispatchDocEvent(ev) {
      for (const fn of docListeners.get(ev.type) || []) {
        fn.call(doc, ev);
      }
    },
  };

  const root = new MiniElement("html", doc);
  const parsed = parseHtmlFragment(html, doc);
  for (const node of parsed) {
    root.appendChild(node);
  }
  const body = root.querySelector("body") || root;
  doc.body = body;

  const win = {
    innerWidth: 1280,
    innerHeight: 820,
    ipc: {
      postMessage(raw) {
        postedIpc.push(JSON.parse(raw));
      },
    },
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, []);
      winListeners.get(type).push(fn);
    },
  };

  const sandbox = {
    window: win,
    document: doc,
    console,
    setTimeout,
    clearTimeout,
    URL,
    CSS: { escape: (s) => String(s).replace(/([[\].:#])/g, "\\$1") },
    Audio: class FakeAudio {
      constructor(url) {
        this.src = url;
        this.paused = true;
        this.currentTime = 0;
        this.duration = 12;
      }
      addEventListener() {}
      play() {
        this.paused = false;
        return Promise.resolve();
      }
      pause() {
        this.paused = true;
      }
    },
    fetch() {
      fetchCalls.push(arguments);
      throw new Error("Unexpected network fetch / 404 probe in UI");
    },
    navigator: {
      clipboard: {
        writeText: () => Promise.resolve(),
      },
    },
    globalThis: null,
  };
  sandbox.globalThis = sandbox;
  win.document = doc;

  vm.runInNewContext(jsSource, sandbox, { filename: "src/gui/ui.js" });

  // Trigger DOMContentLoaded
  for (const fn of docListeners.get("DOMContentLoaded") || []) {
    fn({ type: "DOMContentLoaded" });
  }

  return {
    doc,
    win,
    postedIpc,
    fetchCalls,
    emitEvent(ev) {
      win.__onStashEvent(ev);
    },
    dispatchWindowKeydown(key, opts = {}) {
      const ev = {
        type: "keydown",
        key,
        ctrlKey: Boolean(opts.ctrlKey),
        metaKey: Boolean(opts.metaKey),
        altKey: Boolean(opts.altKey),
        preventDefault() {},
      };
      for (const fn of winListeners.get("keydown") || []) {
        fn(ev);
      }
    },
    dispatchTreeKeydown(key) {
      const treeScroll = doc.getElementById("treeScroll");
      treeScroll.dispatchEvent({ type: "keydown", key, bubbles: true });
    },
    clearPostedIpc() {
      postedIpc.length = 0;
    },
  };
}

// ---------------------------------------------------------------------------
// 1. Pure Helper Tests (direct exports from src/gui/ui.js)
// ---------------------------------------------------------------------------

console.log("1. Pure helper unit tests (src/gui/ui.js exports)");
{
  check("shouldShowInspectorPane true for browse, catalog, gears",
    uiApi.shouldShowInspectorPane("browse") === true &&
    uiApi.shouldShowInspectorPane("catalog") === true &&
    uiApi.shouldShowInspectorPane("gears") === true
  );
  check("shouldShowInspectorPane false for sheet, library, transfers, settings",
    uiApi.shouldShowInspectorPane("sheet") === false &&
    uiApi.shouldShowInspectorPane("library") === false &&
    uiApi.shouldShowInspectorPane("transfers") === false &&
    uiApi.shouldShowInspectorPane("settings") === false
  );

  // Strict click-only descriptor checks
  check("canInspectClickTarget allows song-name",
    uiApi.canInspectClickTarget({ role: "song-name" }) === true);
  check("canInspectClickTarget allows gear-card",
    uiApi.canInspectClickTarget({ role: "gear-card" }) === true);
  check("canInspectClickTarget rejects checkbox, expander, badge, preview button, dlc, folder",
    uiApi.canInspectClickTarget({ role: "song-name", isCheckbox: true }) === false &&
    uiApi.canInspectClickTarget({ role: "gear-card", isCheckbox: true }) === false &&
    uiApi.canInspectClickTarget({ role: "song-name", isExpander: true }) === false &&
    uiApi.canInspectClickTarget({ role: "song-name", isBadge: true }) === false &&
    uiApi.canInspectClickTarget({ role: "song-name", isPreviewButton: true }) === false &&
    uiApi.canInspectClickTarget({ role: "dlc" }) === false &&
    uiApi.canInspectClickTarget({ role: "songs-container" }) === false &&
    uiApi.canInspectClickTarget({ role: "folder" }) === false &&
    uiApi.canInspectClickTarget(null) === false
  );

  // Tiered Song Eyecatch & Cover fallback (zero 404 probes)
  const idx = {
    "850": {
      eyecatch: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/eyecatch.png",
      cover: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/song_pic_f_atashidesu_01.png",
      previewOgg: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.ogg",
      previewWebm: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.webm",
      hasMv: true,
    },
    "851": {
      eyecatch: null,
      cover: "By_DLC/V Stage/Songs/851/Preview/song_pic_f_851_01.png",
      previewOgg: "By_DLC/V Stage/Songs/851/Preview/851_preview.ogg",
    },
  };
  const dlcVStage = { name: "V Stage", eyecatch_key: "Assets/DLC_Eyecatches/43_V_STAGE.png" };
  const dlcNoEye = { name: "Portable 1", eyecatch_key: null };

  const t1 = uiApi.resolveSongThumbnail({ title: "atashidesu - Sobrem [850]", dlc: "V Stage" }, dlcVStage, idx);
  check("tier 1 resolves song eyecatch first",
    t1.source === "Eyecatch" &&
    t1.key === "By_DLC/V Stage/Songs/atashidesu [850]/Preview/eyecatch.png" &&
    t1.url.startsWith("http://stash.localhost/asset?key=")
  );

  const t2 = uiApi.resolveSongThumbnail({ title: "Song 851 [851]", dlc: "V Stage" }, dlcVStage, idx);
  check("tier 2 falls back to cover when eyecatch is null",
    t2.source === "Cover" &&
    t2.key === "By_DLC/V Stage/Songs/851/Preview/song_pic_f_851_01.png"
  );

  const t3 = uiApi.resolveSongThumbnail({ title: "Song 852 [852]", dlc: "V Stage" }, dlcVStage, idx);
  check("tier 3 falls back to DLC capsule when song has no eyecatch or cover",
    t3.source === "DLC Capsule" &&
    t3.key === "Assets/DLC_Eyecatches/43_V_STAGE.png"
  );

  const t4 = uiApi.resolveSongThumbnail({ title: "Track [10]", dlc: "Portable 1" }, dlcNoEye, idx);
  check("tier 4 falls back to monogram with zero network URL",
    t4.source === "Monogram" &&
    t4.url === null &&
    t4.monogram === "P1 · 10"
  );

  const split = uiApi.splitSongTitleArtist("NB RANGER : Eternal Promise - NieN [857]");
  check("splitSongTitleArtist extracts name, artist, and numeric ID",
    split.name === "NB RANGER : Eternal Promise" &&
    split.artist === "NieN" &&
    split.idNum === 857
  );

  check("classifySongFileGroup separates Chart and OGG / Preview / Metadata",
    uiApi.classifySongFileGroup({ display_name: "Chart and OGG/atashidesu.mp4" }) === "chart" &&
    uiApi.classifySongFileGroup({ display_name: "Preview/eyecatch.png" }) === "preview" &&
    uiApi.classifySongFileGroup({ display_name: "song.json" }) === "other"
  );

  // Sheet helpers
  const headers = [
    "Song ID", "Song Code", "Song Name (Korean)", "Song Name (English)", "DLC", "Artist",
    "4B stars", "5B stars", "6B stars", "8B stars",
    "4B NM", "4B HD", "4B MX", "4B SC",
    "5B NM", "5B HD", "5B MX", "5B SC",
    "6B NM", "6B HD", "6B MX", "6B SC",
    "8B NM", "8B HD", "8B MX", "8B SC",
  ];
  const cells850 = [
    "850", "atashidesu", "atashidesu", "atashidesu", "V STAGE PACK", "Sobrem",
    "11", "12", "13", "13",
    "4", "8", "11", "8",
    "5", "9", "12", "9",
    "5", "9", "13", "10",
    "5", "9", "13", "10",
  ];
  const mx = uiApi.extractSheetDifficultyMatrix(headers, cells850);
  check("extractSheetDifficultyMatrix parses 4B/5B/6B/8B stars & difficulties",
    mx.b4.stars === "11" && mx.b4.sc === "8" && mx.b6.mx === "13" && mx.b8.sc === "10"
  );

  const sampleRows = [
    { row_index: 2, song_id: 850, song_code: "atashidesu", title_en: "atashidesu", title_kr: "atashidesu", dlc: "V STAGE PACK", artist: "Sobrem", matched_song_id: "V Stage/atashidesu [850]", matched_dlc: "V Stage", matched_prefix: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/", cells: cells850 },
    { row_index: 3, song_id: 218, song_code: "", title_en: "Only On", title_kr: "Only On", dlc: "", artist: "Dok2", matched_song_id: null, matched_dlc: null, matched_prefix: null, cells: [] },
  ];
  check("isSheetRowInR2 distinguishes matched vs absent 218 Only On",
    uiApi.isSheetRowInR2(sampleRows[0], idx) === true &&
    uiApi.isSheetRowInR2(sampleRows[1], idx) === false
  );
  check("filterSheetRows filters by in_r2, not_r2, DLC (ignoring PACK suffix), and search needle",
    uiApi.filterSheetRows(sampleRows, { r2Filter: "in_r2" }, idx).length === 1 &&
    uiApi.filterSheetRows(sampleRows, { r2Filter: "not_r2" }, idx)[0].song_id === 218 &&
    uiApi.filterSheetRows(sampleRows, { dlcFilter: "V Stage" }, idx).length === 1 &&
    uiApi.filterSheetRows(sampleRows, { needle: "dok2" }, idx)[0].song_id === 218
  );
  const sortedByIdDesc = uiApi.sortSheetRows(sampleRows, "id", false, idx);
  const sortedByR2 = uiApi.sortSheetRows([...sampleRows].reverse(), "r2", true, idx);
  check("sortSheetRows orders by id and R2 presence",
    sortedByIdDesc[0].song_id === 850 && sortedByR2[0].song_id === 850
  );

  // State machine invariant: scan_done must never populate inspector
  const st = uiApi.createInitialUiState();
  uiApi.applyIncomingEventToState(st, { type: "dlc_added", dlc: { name: "V Stage", prefix: "djmax/By_DLC/V Stage/", folders: [] } });
  uiApi.applyIncomingEventToState(st, { type: "scan_done", signed_in_email: "" });
  check("applyIncomingEventToState keeps inspector idle on dlc_added + scan_done",
    st.inspector.active === false && st.inspector.files.length === 0
  );
}

// ---------------------------------------------------------------------------
// 2. Static DOM / CSS / Read-Only Structure Checks
// ---------------------------------------------------------------------------

console.log("2. HTML / CSS / Read-Only Sheet structural checks");
{
  const html = readFileSync(UI_HTML_PATH, "utf8");
  const css = readFileSync(UI_CSS_PATH, "utf8");
  const js = readFileSync(UI_JS_PATH, "utf8");

  for (const view of ["browse", "catalog", "sheet", "gears", "library", "transfers", "settings"]) {
    check(`ui.html has nav item and panel for "${view}"`,
      html.includes(`data-view="${view}"`) && html.includes(`id="view-${view}"`)
    );
  }

  check("ui.html has click-only inspector idle copy & hidden populated container",
    html.includes('id="inspIdleState"') &&
    html.includes("Click a song name or gear to inspect contents") &&
    html.includes('id="inspPopulated"')
  );

  // Read-only Sheet check: extract #view-sheet and #sheetModal blocks
  const sheetSection = html.slice(html.indexOf('id="view-sheet"'), html.indexOf('id="view-gears"'));
  const modalSection = html.slice(html.indexOf('id="sheetModal"'), html.indexOf('id="ctxMenu"'));
  check("Sheet view & modal are strictly read-only (no text inputs, textareas, or contenteditable)",
    sheetSection.includes("READ-ONLY") &&
    !/<input\b|<textarea\b|contenteditable/i.test(sheetSection) &&
    !/<input\b|<textarea\b|contenteditable/i.test(modalSection) &&
    !/save_sheet|edit_sheet|write_sheet/i.test(js)
  );

  for (const cat of ["all", "RespectV Gears", "Notes", "Technika Skins", "Technika Themes", "DLC In-Game Gears"]) {
    check(`ui.html Gears view has category tab "${cat}"`, html.includes(`data-gcat="${cat}"`));
  }

  for (const cls of [".insp-idle-state", ".insp-populated", ".song-name-link", ".gear-card", ".song-card", ".catalog-compact-row", ".sheet-table", ".diff-matrix", ".modal-backdrop.open"]) {
    check(`ui.css defines ${cls}`, css.includes(cls));
  }
}

// ---------------------------------------------------------------------------
// 3. Live DOM + IPC Simulation Using Real src/gui/ui.js
// ---------------------------------------------------------------------------

console.log("3. Real ui.js DOM & IPC behavioral tests");
{
  const h = createUiTestHarness();
  const { doc, postedIpc, fetchCalls } = h;

  const initCmds = postedIpc.map((m) => m.cmd);
  check("DOMContentLoaded posts ui_ready and keeps inspector idle",
    initCmds.includes("ui_ready") &&
    doc.getElementById("inspIdleState").style.display === "flex" &&
    doc.getElementById("inspPopulated").style.display === "none"
  );
  h.clearPostedIpc();

  // Emit init + assets_meta_loaded + dlc_added + scan_done
  h.emitEvent({
    type: "init",
    version: "2.1.0",
    config: { api_url: "http://127.0.0.1:9999", root_prefix: "djmax/", dlc_dir: "By_DLC", song_dir: "Songs", output_dir: "C:\\DL", workers: 6 },
  });
  h.emitEvent({
    type: "assets_meta_loaded",
    eyecatch_map: {
      dlcs: {
        "Arcaea": "Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.png",
        "V Stage": "Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.png",
      },
      gear_packs: {},
    },
    preview_index: {
      "850": {
        eyecatch: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/eyecatch.png",
        cover: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/song_pic_f_atashidesu_01.png",
        previewOgg: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.ogg",
        previewWebm: "By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.webm",
        hasMv: true,
      },
      "857": {
        eyecatch: "By_DLC/V Stage2/Songs/NB RANGER _ Eternal Promise [857]/Preview/eyecatch.png",
        cover: null,
        previewOgg: "By_DLC/V Stage2/Songs/NB RANGER _ Eternal Promise [857]/Preview/eternalpromise_preview.ogg",
        previewWebm: "By_DLC/V Stage2/Songs/NB RANGER _ Eternal Promise [857]/Preview/eternalpromise_preview.webm",
        hasMv: true,
      },
    },
  });
  h.emitEvent({
    type: "dlc_added",
    dlc: {
      name: "Arcaea",
      prefix: "djmax/By_DLC/Arcaea/",
      eyecatch_key: "djmax/Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.png",
      local: { status: "missing", detail: "Not on disk", local_files: 0, local_bytes: 0, has_part: false },
      folders: [
        { name: "Songs", prefix: "djmax/By_DLC/Arcaea/Songs/", parent: "Arcaea", is_song_container: true, local: { status: "missing" } },
        { name: "Other Assets", prefix: "djmax/By_DLC/Arcaea/Other Assets/", parent: "Arcaea", is_song_container: false, local: { status: "missing" } },
      ],
    },
  });
  h.emitEvent({
    type: "dlc_added",
    dlc: {
      name: "V Stage",
      prefix: "djmax/By_DLC/V Stage/",
      eyecatch_key: "djmax/Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.png",
      local: { status: "missing", detail: "Not on disk", local_files: 0, local_bytes: 0, has_part: false },
      folders: [
        { name: "Songs", prefix: "djmax/By_DLC/V Stage/Songs/", parent: "V Stage", is_song_container: true, local: { status: "missing" } },
      ],
    },
  });
  h.emitEvent({ type: "scan_done", signed_in_email: "" });

  check("scan_done leaves right-hand contents pane strictly idle and emits zero inspect commands",
    !postedIpc.some((m) => m.cmd === "inspect_node" || m.cmd === "inspect_gear") &&
    doc.getElementById("inspIdleState").style.display === "flex" &&
    doc.getElementById("inspPopulated").style.display === "none"
  );

  // Expand Arcaea DLC, click DLC row background, check box, click badge, expand Songs container
  const treeRowsEl = doc.getElementById("treeRows");
  const arcaeaDlcRow = treeRowsEl.querySelector('[data-kind="dlc"]');
  assert.ok(arcaeaDlcRow, "Arcaea DLC row must render");

  // Click DLC row background -> focus only, NO inspect
  arcaeaDlcRow.querySelector(".node-label").click();
  // Click DLC checkbox -> check only, NO inspect
  arcaeaDlcRow.querySelector('[data-action="check"]').click();
  // Click DLC status badge -> focus only, NO inspect
  arcaeaDlcRow.querySelector(".badge").click();
  // Uncheck DLC so state stays clean
  treeRowsEl.querySelector('[data-kind="dlc"] [data-action="check"]').click();
  // Expand DLC via chevron
  treeRowsEl.querySelector('[data-kind="dlc"] [data-action="expand"]').click();

  // Click non-gear folder ("Other Assets") -> focus only, NO inspect
  const otherAssetsRow = treeRowsEl.querySelector('[data-kind="folder"]');
  assert.ok(otherAssetsRow, "Other Assets folder row should be visible");
  otherAssetsRow.querySelector(".node-label").click();

  // Click Songs container label & expand Songs container
  const songsContainerRow = treeRowsEl.querySelector('[data-kind="songs_container"]');
  songsContainerRow.querySelector(".node-label").click();
  songsContainerRow.querySelector('[data-action="expand"]').click();

  check("Expanding DLC, clicking DLC/folder/Songs/checkbox/badge emits ZERO inspect_node",
    !postedIpc.some((m) => m.cmd === "inspect_node") &&
    postedIpc.some((m) => m.cmd === "load_songs" && m.dlc_name === "Arcaea") &&
    doc.getElementById("inspPopulated").style.display === "flex" &&
    doc.getElementById("inspPopulated").innerHTML.includes("DLC PACK")
  );

  // Emit songs_loaded for Arcaea and V Stage
  h.emitEvent({
    type: "songs_loaded",
    dlc_name: "Arcaea",
    songs: [
      {
        id: "Arcaea/Halcyon [222]",
        dlc: "Arcaea",
        title: "Halcyon [222]",
        prefix: "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/",
        chart_prefix: "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/",
        chart_dir: "Chart and OGG",
        has_chart: true,
        has_preview: false,
        song_id_num: 222,
        local: { status: "missing" },
      },
    ],
  });
  h.emitEvent({
    type: "songs_loaded",
    dlc_name: "V Stage",
    songs: [
      {
        id: "V Stage/atashidesu (feat. Hatsune Miku) - Sobrem [850]",
        dlc: "V Stage",
        title: "atashidesu (feat. Hatsune Miku) - Sobrem [850]",
        prefix: "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/",
        chart_prefix: "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Chart and OGG/",
        chart_dir: "Chart and OGG",
        has_chart: true,
        has_preview: true,
        song_id_num: 850,
        local: { status: "missing" },
      },
    ],
  });

  // Expand V Stage too
  const vStageRow = treeRowsEl.querySelectorAll('[data-kind="dlc"]').find((r) => r.textContent.includes("V Stage"));
  vStageRow.querySelector('[data-action="expand"]').click();
  const vStageSongsRow = treeRowsEl.querySelectorAll('[data-kind="songs_container"]').find((r) => r.dataset.idx !== songsContainerRow.dataset.idx);
  if (vStageSongsRow) {
    vStageSongsRow.querySelector('[data-action="expand"]').click();
  }

  h.clearPostedIpc();

  // Keyboard ArrowDown / ArrowUp in Stash Tree MUST NEVER inspect!
  h.dispatchTreeKeydown("ArrowDown");
  h.dispatchTreeKeydown("ArrowDown");
  h.dispatchTreeKeydown("ArrowUp");
  check("ArrowDown/ArrowUp keyboard navigation never populates song inspector or emits inspect_node",
    !postedIpc.some((m) => m.cmd === "inspect_node") &&
    !doc.getElementById("inspPopulated").innerHTML.includes("R2 Song Contents")
  );

  // Clicking song row background / badge / checkbox MUST NEVER inspect!
  const songRow = treeRowsEl.querySelector('[data-kind="song"]');
  assert.ok(songRow, "Song row should be rendered");
  songRow.querySelector(".tree-cell-info").click();
  songRow.querySelector(".badge").click();
  songRow.querySelector('[data-action="check"]').click();
  // Uncheck
  treeRowsEl.querySelector('[data-kind="song"] [data-action="check"]').click();

  check("Clicking song row background, badge, or checkbox never emits inspect_node",
    !postedIpc.some((m) => m.cmd === "inspect_node") &&
    !doc.getElementById("inspPopulated").innerHTML.includes("R2 Song Contents")
  );

  // NOW click the actual [data-role="song-name"] button!
  const songNameBtn = treeRowsEl.querySelector('[data-role="song-name"]');
  assert.ok(songNameBtn, "Song row must contain [data-role='song-name']");
  songNameBtn.click();

  check("Clicking [data-role='song-name'] emits inspect_node(kind='song')",
    postedIpc.some((m) => m.cmd === "inspect_node" && m.kind === "song")
  );

  // Simulate Rust inspector_loaded response with Chart and OGG/ + Preview/
  h.emitEvent({
    type: "inspector_loaded",
    kind: "song",
    dlc_name: "V Stage",
    song_title: "atashidesu (feat. Hatsune Miku) - Sobrem [850]",
    song_id_num: 850,
    prefix: "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/",
    rel_path: "By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]",
    media: {
      eyecatch_key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/eyecatch.png",
      cover_key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/song_pic_f_atashidesu_01.png",
      preview_ogg_key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.ogg",
      preview_webm_key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.webm",
      has_mv: true,
    },
    local: { status: "missing" },
    total_bytes: 204800,
    files: [
      { key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Chart and OGG/atashidesu.ogg", display_name: "Chart and OGG/atashidesu.ogg", group: "chart", tag: "OGG", size: 8192 },
      { key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Chart and OGG/atashidesu.mp4", display_name: "Chart and OGG/atashidesu.mp4", group: "chart", tag: "MV", size: 131072 },
      { key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/eyecatch.png", display_name: "Preview/eyecatch.png", group: "preview", tag: "IMG", size: 1024 },
      { key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.ogg", display_name: "Preview/atashidesu_preview.ogg", group: "preview", tag: "PREV", size: 4096 },
    ],
  });

  const inspPop = doc.getElementById("inspPopulated");
  check("inspector_loaded populates right-hand contents pane with Chart and OGG/ + Preview/ + eyecatch",
    inspPop.style.display === "flex" &&
    inspPop.innerHTML.includes("Chart and OGG/") &&
    inspPop.innerHTML.includes("Preview/") &&
    inspPop.innerHTML.includes("http://stash.localhost/asset?key=")
  );

  // Regression: context-menu "open_local" uses right-clicked row's prefix/rel_path, NOT state.inspector.relPath
  h.clearPostedIpc();
  const halcyonRow = treeRowsEl.querySelectorAll('[data-kind="song"]').find((r) => r.textContent.includes("Halcyon"));
  assert.ok(halcyonRow, "Halcyon row should be visible for contextmenu test");
  halcyonRow.dispatchEvent({ type: "contextmenu", bubbles: true, clientX: 50, clientY: 60 });
  doc.getElementById("ctxMenu").querySelector('[data-ctx="open_local"]').click();
  const openLocalMsg = postedIpc.find((m) => m.cmd === "open_path");
  check("Context menu open_local sends right-clicked row prefix rather than state.inspector.relPath",
    openLocalMsg &&
    openLocalMsg.prefix === "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/" &&
    !openLocalMsg.rel_path.includes("atashidesu")
  );

  // Switch to Songs Catalog (Ctrl+2)
  h.clearPostedIpc();
  doc.querySelector('[data-view="catalog"]').click();
  check("Songs Catalog keeps right-hand inspectorPane visible",
    !doc.getElementById("inspectorPane").classList.contains("hidden")
  );

  // Test Grid & Compact rendering + click-only in Catalog
  const catBody = doc.getElementById("catBody");
  check("Catalog Grid renders song cards with Eyecatch and DLC Capsule image URLs",
    catBody.querySelectorAll(".song-card").length === 2 &&
    catBody.innerHTML.includes("eyecatch.png") &&
    catBody.innerHTML.includes("http://stash.localhost/asset?key=")
  );

  // Click card background, checkbox & preview button in Catalog Grid -> MUST NOT emit inspect_node
  h.clearPostedIpc();
  catBody.querySelector(".song-card-artist").click();
  catBody.querySelector("[data-cat-chk]").click();
  const prevBtn = catBody.querySelector('[data-role="song-preview"]:not([disabled])');
  if (prevBtn) prevBtn.click();
  check("Catalog Grid card background, checkbox & preview button clicks never emit inspect_node",
    !postedIpc.some((m) => m.cmd === "inspect_node")
  );
  // Click song name in Catalog Grid -> DOES emit inspect_node
  catBody.querySelector('[data-role="song-name"]').click();
  check("Clicking [data-role='song-name'] in Grid Catalog emits inspect_node",
    postedIpc.some((m) => m.cmd === "inspect_node" && m.kind === "song")
  );
  h.clearPostedIpc();

  // Toggle Compact mode -> click [data-role="song-name"] -> emits inspect_node
  doc.getElementById("btnCatCompact").click();
  check("Catalog Compact mode renders compact rows",
    catBody.querySelectorAll(".catalog-compact-row").length === 2
  );
  catBody.querySelector('[data-role="song-name"]').click();
  check("Clicking [data-role='song-name'] in Compact Catalog emits inspect_node",
    postedIpc.some((m) => m.cmd === "inspect_node" && m.kind === "song")
  );

  // Switch to Sheet (Ctrl+3) -> inspectorPane hidden, loads workbook
  h.clearPostedIpc();
  doc.querySelector('[data-view="sheet"]').click();
  check("Sheet view hides right-hand inspectorPane and posts load_sheet",
    doc.getElementById("inspectorPane").classList.contains("hidden") &&
    postedIpc.some((m) => m.cmd === "load_sheet")
  );

  // Emit sheet_loaded with matched 850, quote-stripped 857, and absent 218 Only On
  h.emitEvent({
    type: "sheet_loaded",
    workbook: {
      source: "djmax/By_DLC/djmax_songs_with_code.xlsx",
      sheets: [
        {
          name: "Songs",
          headers: ["Song ID", "Song Code", "Song Name (Korean)", "Song Name (English)", "DLC", "Artist", "4B stars", "5B stars", "6B stars", "8B stars", "4B NM", "4B HD", "4B MX", "4B SC"],
          rows: [
            {
              row_index: 2,
              song_id: 218,
              song_code: "",
              title_kr: "Only On",
              title_en: "Only On",
              dlc: "",
              artist: "Dok2",
              cells: ["218", "", "Only On", "Only On", "", "Dok2"],
              matched_song_id: null,
              matched_dlc: null,
              matched_prefix: null,
            },
            {
              row_index: 3,
              song_id: 850,
              song_code: "atashidesu",
              title_kr: "atashidesu (feat. Hatsune Miku)",
              title_en: "atashidesu (feat. Hatsune Miku)",
              dlc: "V STAGE PACK",
              artist: "Sobrem",
              cells: ["850", "atashidesu", "atashidesu (feat. Hatsune Miku)", "atashidesu (feat. Hatsune Miku)", "V STAGE PACK", "Sobrem", "11", "12", "13", "13", "4", "8", "11", "8"],
              matched_song_id: "V Stage/atashidesu (feat. Hatsune Miku) - Sobrem [850]",
              matched_dlc: "V Stage",
              matched_prefix: "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/",
            },
          ],
        },
        {
          name: "Sources",
          headers: ["Column(s)", "Source"],
          rows: [{ row_index: 2, cells: ["Song ID", "song_text_table"] }],
        },
      ],
    },
  });

  const sheetBody = doc.getElementById("sheetTableBody");
  check("Sheet renders Songs rows with NOT IN R2 STASH for 218 Only On and IN STASH for 850",
    sheetBody.innerHTML.includes("Only On") &&
    sheetBody.innerHTML.includes("NOT IN R2 STASH") &&
    sheetBody.innerHTML.includes("IN STASH")
  );
  const jump218 = sheetBody.querySelector('[data-jump-catalog="2"]');
  const jump850 = sheetBody.querySelector('[data-jump-catalog="3"]');
  check("View in Songs is disabled for 218 Only On and enabled for 850",
    jump218 && jump218.disabled === true && jump850 && jump850.disabled === false
  );

  // Sheet R2 filter, DLC filter, search input, and tab switching
  const r2Sel = doc.getElementById("sheetR2Filter");
  r2Sel.value = "not_r2";
  r2Sel.dispatchEvent({ type: "change", bubbles: true });
  check("Sheet R2 filter 'not_r2' isolates absent row 218 Only On",
    sheetBody.querySelectorAll("tr").length === 1 && sheetBody.innerHTML.includes("Only On")
  );
  r2Sel.value = "all";
  r2Sel.dispatchEvent({ type: "change", bubbles: true });

  const searchInp = doc.getElementById("searchInput");
  searchInp.value = "atashidesu";
  searchInp.dispatchEvent({ type: "input", bubbles: true });
  check("Global search filters Sheet rows to matching song",
    sheetBody.querySelectorAll("tr").length === 1 && sheetBody.innerHTML.includes("atashidesu")
  );
  searchInp.value = "";
  searchInp.dispatchEvent({ type: "input", bubbles: true });

  doc.getElementById("sheetTabs").querySelector('[data-sheet-tab="Sources"]').click();
  check("Sheet tab switching renders Sources tab read-only",
    sheetBody.innerHTML.includes("song_text_table")
  );
  doc.getElementById("sheetTabs").querySelector('[data-sheet-tab="Songs"]').click();

  // Open Inspect / Download popup for unmatched 218 Only On
  h.clearPostedIpc();
  sheetBody.querySelector('[data-open-modal="2"]').click();
  check("Inspect / Download posts inspect_song_popup for 218 Only On",
    postedIpc.some((m) => m.cmd === "inspect_song_popup" && m.song_id === 218)
  );
  h.emitEvent({
    type: "song_popup_loaded",
    in_stash: false,
    row_index: 2,
    song_id: 218,
    title_en: "Only On",
    dlc: "",
    artist: "Dok2",
    chart_files: [],
    preview_files: [],
  });
  check("Unmatched 218 popup keeps downloads & View in Songs disabled",
    doc.getElementById("sheetModal").classList.contains("open") &&
    doc.getElementById("modalR2Badge").textContent === "NOT IN R2 STASH" &&
    doc.getElementById("modalBtnViewSongs").disabled === true &&
    doc.getElementById("modalDlChart").disabled === true &&
    doc.getElementById("modalDlMv").disabled === true &&
    doc.getElementById("modalDlPreview").disabled === true
  );
  doc.getElementById("modalBtnClose").click();

  // Open Inspect / Download popup for matched 850
  h.clearPostedIpc();
  sheetBody.querySelector('[data-open-modal="3"]').click();
  h.emitEvent({
    type: "song_popup_loaded",
    in_stash: true,
    row_index: 3,
    song_id: 850,
    matched_song_id: "V Stage/atashidesu (feat. Hatsune Miku) - Sobrem [850]",
    matched_dlc: "V Stage",
    matched_prefix: "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/",
    media: {
      eyecatch_key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/eyecatch.png",
      preview_ogg_key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.ogg",
      preview_webm_key: "djmax/By_DLC/V Stage/Songs/atashidesu [850]/Preview/atashidesu_preview.webm",
    },
    chart_files: [{ display_name: "atashidesu.ogg", tag: "OGG", size: 8192 }],
    preview_files: [{ display_name: "eyecatch.png", tag: "IMG", size: 1024 }],
  });
  check("Matched 850 popup enables downloads & View in Songs and renders difficulty matrix",
    doc.getElementById("modalR2Badge").textContent === "IN R2 STASH" &&
    doc.getElementById("modalBtnViewSongs").disabled === false &&
    doc.getElementById("modalDlChart").disabled === false &&
    doc.getElementById("modalBody").innerHTML.includes("diff-matrix")
  );

  // Regression: stopActivePlayer() clears #sheetModal <video> even when #inspectorPane <video> precedes it in DOM order
  const modalBox = doc.getElementById("sheetModal").querySelector('[data-player-scope="modal"]');
  const modalPlayBtn = modalBox.querySelector('[data-player-play]');
  const modalStage = modalBox.querySelector(".preview-video-stage");
  const modalVideo = modalStage.querySelector("video");
  modalPlayBtn.click();
  check("Modal mixed preview activates looping #sheetModal <video> stage",
    modalStage.style.display === "block" &&
    modalVideo.loop === true &&
    modalVideo.muted === true &&
    modalVideo.src.includes("atashidesu_preview.webm") &&
    modalVideo.paused === false
  );

  // Activate an "On Disk" status filter before jumping via View in Songs (song 850 is "missing")
  doc.querySelector('.filter-pill[data-filter="downloaded"]').click();

  // View in Songs from modal closes modal (calling stopActivePlayer) and redirects to Catalog
  doc.getElementById("modalBtnViewSongs").click();
  check("stopActivePlayer pauses & clears #sheetModal <video> when #inspectorPane precedes it",
    modalVideo.paused === true &&
    modalVideo.getAttribute("src") === null &&
    modalVideo._loadCount >= 1 &&
    modalStage.style.display === "none"
  );
  check("executeCatalogJump resets statusFilter to 'all' so missing jumped song [850] is visible",
    doc.querySelector('.filter-pill[data-filter="all"]').classList.contains("active") &&
    !doc.querySelector('.filter-pill[data-filter="downloaded"]').classList.contains("active") &&
    doc.getElementById("view-catalog").classList.contains("active") &&
    doc.getElementById("selCatDlc").value === "V Stage" &&
    Boolean(doc.getElementById("catBody").querySelector(".song-card.highlighted, .catalog-compact-row.highlighted"))
  );

  // Test auto-indexing View in Songs with null/empty matchedDlc: must NOT fire prematurely on unrelated songs_loaded, and waits for catalog_ready
  doc.querySelector('[data-view="sheet"]').click();
  h.emitEvent({
    type: "sheet_loaded",
    workbook: {
      source: "demo",
      sheets: [{
        name: "Songs",
        headers: ["Song ID", "Song Code", "Song Name (Korean)", "Song Name (English)", "DLC", "Artist"],
        rows: [{
          row_index: 5,
          song_id: 857,
          song_code: "eternalpromise",
          title_kr: "NB RANGER : Eternal Promise",
          title_en: "NB RANGER : Eternal Promise",
          dlc: "V STAGE PACK",
          artist: "NieN",
          cells: ["857", "eternalpromise", "NB RANGER : Eternal Promise", "NB RANGER : Eternal Promise", "V STAGE PACK", "NieN"],
          matched_song_id: "",
          matched_dlc: "",
          matched_prefix: "",
        }],
      }],
    },
  });
  h.emitEvent({
    type: "dlc_added",
    dlc: { name: "V Stage2", prefix: "djmax/By_DLC/V Stage2/", folders: [] },
  });
  h.clearPostedIpc();
  doc.getElementById("sheetTableBody").querySelector('[data-jump-catalog="5"]').click();
  check("View in Songs auto-triggers load_all_songs when target DLC songs are not loaded yet",
    postedIpc.some((m) => m.cmd === "load_all_songs")
  );
  // Unrelated DLC finishes first -> must stay on sheet and wait for catalog_ready
  h.emitEvent({
    type: "songs_loaded",
    dlc_name: "Arcaea",
    songs: [{
      id: "Arcaea/Halcyon [222]",
      dlc: "Arcaea",
      title: "Halcyon [222]",
      prefix: "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/",
      song_id_num: 222,
      has_chart: true,
      local: { status: "missing" },
    }],
  });
  check("pendingCatalogJump with empty matchedDlc does NOT fire prematurely on unrelated songs_loaded",
    doc.getElementById("view-sheet").classList.contains("active") &&
    !doc.getElementById("view-catalog").classList.contains("active")
  );
  h.emitEvent({
    type: "songs_loaded",
    dlc_name: "V Stage2",
    songs: [{
      id: "V Stage2/NB RANGER _ Eternal Promise [857]",
      dlc: "V Stage2",
      title: "NB RANGER : Eternal Promise - NieN [857]",
      prefix: "djmax/By_DLC/V Stage2/Songs/NB RANGER _ Eternal Promise [857]/",
      song_id_num: 857,
      has_chart: true,
      local: { status: "missing" },
    }],
  });
  h.emitEvent({ type: "catalog_ready" });
  check("Completing catalog_ready jumps automatically to Catalog for matched song [857]",
    doc.getElementById("view-catalog").classList.contains("active") &&
    doc.getElementById("selCatDlc").value === "V Stage2"
  );

  // Switch to Gears & Assets (Ctrl+4)
  h.clearPostedIpc();
  doc.querySelector('[data-view="gears"]').click();
  check("Gears & Assets shows inspectorPane and posts load_gears_assets",
    !doc.getElementById("inspectorPane").classList.contains("hidden") &&
    postedIpc.some((m) => m.cmd === "load_gears_assets")
  );
  h.emitEvent({
    type: "gears_assets_loaded",
    entries: [
      {
        id: "GearAlice",
        display_name: "Alice",
        category: "RespectV Gears",
        accent_color: "#C79855",
        file_count: 2,
        prefix: "djmax/Assets/LocalAssets/RespectV/gears/GearAlice/",
        thumbnail_key: "djmax/Assets/LocalAssets/RespectV/gears/GearAlice/gear_bg_solid.png",
        local_status: { status: "missing" },
      },
      {
        id: "Technika1",
        display_name: "Technika 1",
        category: "Technika Themes",
        accent_color: "#38BDF8",
        file_count: 2,
        prefix: "djmax/Assets/LocalAssets/TechnikaThemes/Technika1/",
        thumbnail_key: "djmax/Assets/LocalAssets/TechnikaThemes/Technika1/preview.png",
        local_status: { status: "missing" },
      },
    ],
  });

  const gearsGrid = doc.getElementById("gearsGrid");
  check("Gears & Assets renders accent color, thumbnail, and category tabs",
    gearsGrid.querySelectorAll('[data-role="gear-card"]').length === 2 &&
    gearsGrid.innerHTML.includes("#C79855") &&
    gearsGrid.innerHTML.includes("http://stash.localhost/asset?key=")
  );

  // Category filter tab
  doc.getElementById("gearsTabsBar").querySelector('[data-gcat="Technika Themes"]').click();
  check("Gears category tab filters visible gear cards",
    gearsGrid.querySelectorAll('[data-role="gear-card"]').length === 1 &&
    gearsGrid.innerHTML.includes("Technika 1")
  );
  doc.getElementById("gearsTabsBar").querySelector('[data-gcat="all"]').click();

  // Click gear checkbox -> MUST NOT emit inspect_gear!
  h.clearPostedIpc();
  gearsGrid.querySelector('[data-role="gear-check"]').click();
  check("Clicking gear checkbox never emits inspect_gear",
    !postedIpc.some((m) => m.cmd === "inspect_gear")
  );

  // Click specific gear card -> emits inspect_gear and populates inspectorPane
  gearsGrid.querySelector('[data-role="gear-card"]').click();
  check("Clicking [data-role='gear-card'] emits inspect_gear",
    postedIpc.some((m) => m.cmd === "inspect_gear" && m.gear_id === "GearAlice")
  );
  h.emitEvent({
    type: "inspector_loaded",
    kind: "gear",
    gear_id: "GearAlice",
    display_name: "Alice",
    category: "RespectV Gears",
    accent_color: "#C79855",
    prefix: "djmax/Assets/LocalAssets/RespectV/gears/GearAlice/",
    rel_path: "Assets/LocalAssets/RespectV/gears/GearAlice",
    preview_layers: ["djmax/Assets/LocalAssets/RespectV/gears/GearAlice/gear_bg_solid.png"],
    modes: ["4B", "5B", "6B", "8B"],
    local: { status: "missing" },
    total_bytes: 1024,
    files: [
      { key: "djmax/Assets/LocalAssets/RespectV/gears/GearAlice/manifest.json", display_name: "manifest.json", tag: "JSON", size: 128 },
      { key: "djmax/Assets/LocalAssets/RespectV/gears/GearAlice/gear_bg_solid.png", display_name: "gear_bg_solid.png", tag: "PNG", size: 896 },
    ],
  });
  check("Gear inspector populates right-hand contents pane with layers, manifest, and accent",
    doc.getElementById("inspPopulated").style.display === "flex" &&
    doc.getElementById("inspPopulated").innerHTML.includes("manifest.json") &&
    doc.getElementById("inspPopulated").innerHTML.includes("#C79855")
  );

  // Interactive UI Theme simulator: multi-video pool, loop variants, 4B-8B SFX, Left/Right vs Out, SFX list view
  h.emitEvent({
    type: "gears_assets_loaded",
    entries: [
      {
        id: "uitheme_live",
        display_name: "LIVE (S7)",
        category: "UI Themes",
        accent_color: "#4cc9f0",
        file_count: 100,
        prefix: "Assets/UIThemes/live/",
        thumbnail_key: "Assets/UIThemes/live/modes/freestyle/bg.png",
        preview_type: "ui_theme_interactive",
        preview_layers: [
          "Assets/UIThemes/live/modes/freestyle/bg.png",
          "Assets/UIThemes/live/modes/freestyle/loop_1.mp4",
        ],
        local_status: { status: "missing" },
      },
      {
        id: "se_mode_change",
        display_name: "se_mode_change",
        category: "SFX & Audio",
        accent_color: "#7aa8e8",
        file_count: 1,
        prefix: "Assets/SFX/se_mode_change.ogg",
        thumbnail_key: null,
        preview_type: "audio",
        preview_layers: ["Assets/SFX/se_mode_change.ogg"],
        local_status: { status: "missing" },
      },
    ],
  });

  // Switch to SFX & Audio tab -> must render list rows (.sfx-row), NOT grid cards (.gear-card)
  doc.getElementById("gearsTabsBar").querySelector('[data-gcat="SFX & Audio"]').click();
  check("SFX & Audio renders list layout (.sfx-list-mode / .sfx-row) instead of card grid",
    gearsGrid.classList.contains("sfx-list-mode") &&
    gearsGrid.querySelectorAll(".sfx-row").length === 1 &&
    gearsGrid.querySelectorAll("[data-sfx-play]").length === 1
  );

  // Switch to UI Themes tab and click LIVE (S7)
  doc.getElementById("gearsTabsBar").querySelector('[data-gcat="UI Themes"]').click();
  gearsGrid.querySelector('[data-gear-id="uitheme_live"]').click();
  h.emitEvent({
    type: "inspector_loaded",
    kind: "gear",
    gear_id: "uitheme_live",
    display_name: "LIVE (S7)",
    category: "UI Themes",
    accent_color: "#4cc9f0",
    prefix: "Assets/UIThemes/live/",
    rel_path: "Assets/UIThemes/live",
    preview_layers: [
      "Assets/UIThemes/live/modes/freestyle/bg.png",
      "Assets/UIThemes/live/modes/freestyle/loop_1.mp4",
    ],
    modes: [],
    local: { status: "missing" },
    total_bytes: 2048,
    files: [
      { key: "Assets/UIThemes/live/modes/freestyle/bg.png", display_name: "modes/freestyle/bg.png", tag: "PNG", size: 100 },
      { key: "Assets/UIThemes/live/modes/freestyle/logo.png", display_name: "modes/freestyle/logo.png", tag: "PNG", size: 100 },
      { key: "Assets/UIThemes/live/modes/freestyle/loop_1.mp4", display_name: "modes/freestyle/loop_1.mp4", tag: "MP4", size: 100 },
      { key: "Assets/UIThemes/live/modes/freestyle/loop_2.mp4", display_name: "modes/freestyle/loop_2.mp4", tag: "MP4", size: 100 },
      { key: "Assets/UIThemes/live/modes/freestyle/out.mp4", display_name: "modes/freestyle/out.mp4", tag: "MP4", size: 100 },
      { key: "Assets/UIThemes/live/modes/online/bg.png", display_name: "modes/online/bg.png", tag: "PNG", size: 100 },
      { key: "Assets/UIThemes/live/modes/online/logo.png", display_name: "modes/online/logo.png", tag: "PNG", size: 100 },
      { key: "Assets/UIThemes/live/modes/online/loop_1.mp4", display_name: "modes/online/loop_1.mp4", tag: "MP4", size: 100 },
      { key: "Assets/UIThemes/live/modes/online/out.mp4", display_name: "modes/online/out.mp4", tag: "MP4", size: 100 },
      { key: "Assets/UIThemes/live/audio/bgm_main.ogg", display_name: "audio/bgm_main.ogg", tag: "OGG", size: 100 },
      { key: "Assets/UIThemes/live/audio/se_transition_01.ogg", display_name: "audio/se_transition_01.ogg", tag: "OGG", size: 100 },
      { key: "Assets/UIThemes/live/audio/se_4b.ogg", display_name: "audio/se_4b.ogg", tag: "OGG", size: 100 },
      { key: "Assets/UIThemes/live/audio/voice_freestyle_loop_1_1.ogg", display_name: "audio/voice_freestyle_loop_1_1.ogg", tag: "OGG", size: 100 },
    ],
  });

  const poolEl = doc.getElementById("themeSimVideoPool");
  check("Interactive UI Theme renders 2-slot ping-pong video pool, Loop 1/2 variants, 4B SFX, and Out button",
    Boolean(poolEl) &&
    Boolean(doc.getElementById("themeSimVideoA")) &&
    Boolean(doc.getElementById("themeSimVideoB")) &&
    Boolean(doc.getElementById("themeSimOutVideo")) &&
    doc.getElementById("inspPopulated").querySelectorAll("[data-theme-variant]").length === 2 &&
    doc.getElementById("inspPopulated").querySelectorAll("[data-theme-keysfx]").length === 1 &&
    Boolean(doc.getElementById("btnThemeSimOut"))
  );

  // Clicking Right (▶) opens slide overlay (bg cross-fade + logo slide) without triggering Out video
  doc.getElementById("inspPopulated").querySelector('[data-theme-dir="1"]').click();
  check("UI Theme Right transition activates slide track without triggering Out video",
    doc.getElementById("themeSimSlideTrack").style.display === "block" &&
    !doc.getElementById("themeSimOutVideo").classList.contains("active")
  );

  // Clicking Out button activates #themeSimOutVideo
  doc.getElementById("btnThemeSimOut").click();
  check("UI Theme Out button activates dedicated #themeSimOutVideo",
    doc.getElementById("themeSimOutVideo").classList.contains("active") &&
    doc.getElementById("themeSimOutVideo").src.includes("out.mp4")
  );

  check("Zero blind 404 fetch probes occurred during UI lifecycle", fetchCalls.length === 0);
}

console.log(`\n${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
