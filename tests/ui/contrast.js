// Contrast on the page as it's shown (issue #258): visible text against the
// background behind it (4.5:1, or 3:1 for large text, as WCAG AA asks), and the
// edges of fields (3:1, for a control's bounds). Run by test_contrast.py as the
// body of a function; returns the failures as [{target, detail}].
const out = [];

function describe(el) {
  let s = el.tagName.toLowerCase();
  if (el.id) s += "#" + el.id;
  const cls = (el.getAttribute("class") || "").trim().split(/\s+/).filter(Boolean).slice(0, 2);
  if (cls.length) s += "." + cls.join(".");
  const text = (el.textContent || "").trim().replace(/\s+/g, " ").slice(0, 40);
  return text ? `${s} "${text}"` : s;
}

function visible(el) {
  const r = el.getBoundingClientRect();
  if (r.width === 0 || r.height === 0) return false;
  for (let e = el; e; e = e.parentElement) {
    const cs = getComputedStyle(e);
    if (cs.display === "none" || cs.visibility === "hidden" || parseFloat(cs.opacity) === 0 || e.hidden) return false;
  }
  return true;
}

function parse(c) {
  const m = c && c.match(/rgba?\(([^)]+)\)/);
  if (!m) return null;
  const p = m[1].split(/[ ,/]+/).filter(Boolean).map(Number);
  return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1];
}
const blend = (top, bottom) => [0, 1, 2].map(i => top[i] * top[3] + bottom[i] * (1 - top[3])).concat([1]);
function luminance([r, g, b]) {
  const f = v => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
}
function ratio(a, b) {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

// The color behind an element: its ancestors' backgrounds blended, or null
// where an image or a gradient is in the way.
function background(el) {
  const layers = [];
  for (let e = el; e; e = e.parentElement) {
    const cs = getComputedStyle(e);
    if (cs.backgroundImage && cs.backgroundImage !== "none") return null;
    const c = parse(cs.backgroundColor);
    if (c && c[3] > 0) {
      layers.push(c);
      if (c[3] === 1) break;
    }
  }
  let bg = [255, 255, 255, 1];
  for (let i = layers.length - 1; i >= 0; i--) bg = blend(layers[i], bg);
  return bg;
}

const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
const seen = new Set();
for (let n = walker.nextNode(); n; n = walker.nextNode()) {
  const el = n.parentElement;
  if (!n.textContent.trim() || !el || seen.has(el)) continue;
  seen.add(el);
  // SVG text sits on the drawing's own colors; disabled controls are exempt.
  if (el.closest("svg, script, style, option, [aria-hidden=true], :disabled, [aria-disabled=true]")) continue;
  if (!visible(el)) continue;
  const cs = getComputedStyle(el);
  const fg = parse(cs.color), bg = background(el);
  if (!fg || !bg) continue;
  let opacity = 1;
  for (let e = el; e; e = e.parentElement) opacity *= parseFloat(getComputedStyle(e).opacity);
  const text = blend([fg[0], fg[1], fg[2], fg[3] * opacity], bg);
  const size = parseFloat(cs.fontSize);
  const large = size >= 24 || (parseInt(cs.fontWeight, 10) >= 700 && size >= 18.66);
  const need = large ? 3 : 4.5;
  const r = ratio(text, bg);
  if (r < need) out.push({ target: describe(el), detail: `text ${r.toFixed(2)} < ${need} (${cs.color} on rgb(${bg.slice(0, 3).map(Math.round)}))` });
}

for (const f of document.querySelectorAll("input:not([type=checkbox]):not([type=radio]):not([type=range]):not([type=color]):not([type=file]), select, textarea")) {
  if (!visible(f)) continue;
  const edge = parse(getComputedStyle(f).boxShadow);
  const around = f.parentElement && background(f.parentElement);
  if (!edge || !around) continue;
  const r = ratio(blend(edge, around), around);
  if (r < 3) out.push({ target: describe(f), detail: `edge ${r.toFixed(2)} < 3` });
}
return out;
