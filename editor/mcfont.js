/* MCFont: draws text with the real Minecraft bitmap font from the client jar (served by MCAssets).
 * Formatting like the game: colours, bold (+1 px offset and advance), italic (shear), underline, strikethrough,
 * obfuscated, drop shadow and the text display background. Output is a <canvas> at an integer pixel scale. */
(function () {
'use strict';

var A = window.MCAssets;
var glyphs = new Map();           // codepoint -> {t:'b', img, sx, sy, cw, ch, w, adv, asc, h} | {t:'s', adv}
var loaded = false, loading = null, listeners = [];
var tintCache = new Map();
var byAdv = null;                 // advance -> [codepoints] for obfuscated text
var OPTION_DEFAULTS = { uniform: false, jp: false };

function filterOk(f) {
  if (!f || typeof f !== 'object') return true;
  for (var k in f) { if (k in OPTION_DEFAULTS && OPTION_DEFAULTS[k] !== f[k]) return false; }
  return true;
}
async function loadProviders(list, out, depth) {
  for (var i = 0; i < list.length; i++) {
    var p = list[i];
    if (!p || !filterOk(p.filter)) continue;
    if (p.type === 'reference') {
      if (depth > 6) continue;
      var j = await A.json('font/' + A.norm(String(p.id)).replace(/^font\//, '') + '.json');
      if (j && j.providers) await loadProviders(j.providers, out, depth + 1);
    } else out.push(p);
  }
}
function glyphWidth(px, W, sx, sy, cw, ch) {
  for (var x = cw - 1; x >= 0; x--) for (var y = 0; y < ch; y++) if (px[((sy + y) * W + sx + x) * 4 + 3] > 0) return x + 1;
  return 0;
}
async function load() {
  if (loaded) return true;
  if (loading) return loading;
  loading = (async function () {
    var def = await A.json('font/default.json');
    if (!def || !def.providers) { loading = null; return false; }
    var provs = []; await loadProviders(def.providers, provs, 0);
    glyphs.clear(); tintCache.clear();
    for (var pi = 0; pi < provs.length; pi++) {
      var p = provs[pi];
      if (p.type === 'space') {
        for (var ch in p.advances || {}) { var cp0 = ch.codePointAt(0); if (!glyphs.has(cp0)) glyphs.set(cp0, { t: 's', adv: p.advances[ch] }); }
      } else if (p.type === 'bitmap' && p.file && Array.isArray(p.chars)) {
        var file = A.norm(String(p.file)); if (!/\.png$/.test(file)) file += '.png';
        var bmp = await A.image('textures/' + file.replace(/^textures\//, ''));
        if (!bmp) continue;
        var cv = document.createElement('canvas'); cv.width = bmp.width; cv.height = bmp.height;
        var cx = cv.getContext('2d', { willReadFrequently: true }); cx.drawImage(bmp, 0, 0);
        var px = cx.getImageData(0, 0, bmp.width, bmp.height).data;
        var rows = p.chars.map(function (r) { return Array.from(r); }), cols = rows[0].length;
        var cw = bmp.width / cols, chh = bmp.height / rows.length, height = p.height || 8, scale = height / chh;
        for (var r = 0; r < rows.length; r++) for (var c = 0; c < rows[r].length; c++) {
          var cp = rows[r][c].codePointAt(0);
          if (cp === 0 || glyphs.has(cp)) continue;
          var w = glyphWidth(px, bmp.width, Math.round(c * cw), Math.round(r * chh), Math.round(cw), Math.round(chh));
          glyphs.set(cp, { t: 'b', img: bmp, sx: Math.round(c * cw), sy: Math.round(r * chh), cw: Math.round(cw), ch: Math.round(chh), w: w, adv: Math.floor(0.5 + w * scale) + 1, asc: p.ascent === undefined ? 7 : p.ascent, h: height });
        }
      }
    }
    byAdv = {};
    glyphs.forEach(function (g, cp) { if (g.t === 'b' && cp > 32 && cp < 256) (byAdv[g.adv] = byAdv[g.adv] || []).push(cp); });
    loaded = glyphs.size > 0; loading = null;
    if (loaded) listeners.slice().forEach(function (f) { try { f(); } catch (e) { /* ignore */ } });
    return loaded;
  })();
  return loading;
}
var measureCtx = null;
function sysAdv(ch, bold) {
  measureCtx = measureCtx || document.createElement('canvas').getContext('2d');
  measureCtx.font = (bold ? 'bold ' : '') + '8px system-ui, sans-serif';
  return Math.max(1, Math.round(measureCtx.measureText(ch).width)) + 1;
}
function advOf(cp, ch, bold) {
  var g = glyphs.get(cp), a = g ? g.adv : sysAdv(ch, bold);
  return a + (bold ? 1 : 0);
}
function toRuns(line, defColor) {
  var out = [];
  (Array.isArray(line) ? line : [line]).forEach(function (r) {
    if (r === null || r === undefined) return;
    if (typeof r === 'string') { out.push({ t: r, color: defColor, b: 0, i: 0, u: 0, s: 0, k: 0 }); return; }
    var t = r.text !== undefined ? r.text : r.t; if (t === undefined || t === '') return;
    out.push({ t: String(t), color: r.color || defColor, b: r.bold || r.b, i: r.italic || r.i, u: r.underlined || r.underline || r.u, s: r.strikethrough || r.strike || r.s, k: r.obfuscated || r.k || r.obf });
  });
  return out;
}
function lineW(runs) {
  var w = 0;
  runs.forEach(function (r) { Array.from(r.t).forEach(function (ch) { w += advOf(ch.codePointAt(0), ch, r.b); }); });
  return w;
}
function parseColor(c) {
  if (typeof c === 'number') return [(c >> 16) & 255, (c >> 8) & 255, c & 255];
  var m = /^#?([0-9a-f]{6})$/i.exec(String(c || '')); if (m) { var n = parseInt(m[1], 16); return [(n >> 16) & 255, (n >> 8) & 255, n & 255]; }
  m = /^#?([0-9a-f]{3})$/i.exec(String(c || '')); if (m) { var s = m[1]; return [parseInt(s[0] + s[0], 16), parseInt(s[1] + s[1], 16), parseInt(s[2] + s[2], 16)]; }
  return [255, 255, 255];
}
function tinted(g, rgb) {
  var key = g.sx + ',' + g.sy + ',' + g.cw + ',' + g.ch + ',' + g.img.width + ',' + rgb.join(',');
  var hit = tintCache.get(key); if (hit) return hit;
  var c = document.createElement('canvas'); c.width = g.cw; c.height = g.ch;
  var x = c.getContext('2d');
  x.drawImage(g.img, g.sx, g.sy, g.cw, g.ch, 0, 0, g.cw, g.ch);
  x.globalCompositeOperation = 'source-in'; x.fillStyle = 'rgb(' + rgb.join(',') + ')'; x.fillRect(0, 0, g.cw, g.ch);
  if (tintCache.size > 3000) tintCache.clear();
  tintCache.set(key, c); return c;
}
function paint(x, runs, ox, oy, S, shadow, rnd) {
  var cx = ox;
  runs.forEach(function (r) {
    var rgb = parseColor(r.color);
    if (shadow) rgb = [rgb[0] >> 2, rgb[1] >> 2, rgb[2] >> 2];
    var start = cx;
    Array.from(r.t).forEach(function (ch) {
      var cp = ch.codePointAt(0), g = glyphs.get(cp), adv = advOf(cp, ch, r.b);
      if (r.k && g && g.t === 'b' && byAdv) {                               // obfuscated: another glyph of the same advance
        var pool = byAdv[g.adv]; if (pool && pool.length > 1) { cp = pool[Math.floor(rnd() * pool.length)]; g = glyphs.get(cp); }
      }
      if (g && g.t === 'b') {
        var sc = g.h / g.ch, top = oy + (7 - g.asc), passes = r.b ? [0, 1] : [0], src = tinted(g, rgb);
        passes.forEach(function (bo) {
          if (r.i) {
            for (var row = 0; row < g.ch; row++) {
              var dx = Math.round(1 - 0.25 * (row * sc + 0.5 * sc));
              x.drawImage(src, 0, row, g.cw, 1, Math.round((cx + bo + dx * 1) * S), Math.round((top + row * sc) * S), g.cw * sc * S, Math.max(1, Math.round(sc * S)));
            }
          } else x.drawImage(src, 0, 0, g.cw, g.ch, (cx + bo) * S, top * S, g.cw * sc * S, g.h * S);
        });
      } else if (g === undefined) {                                           // unknown glyph: system font fallback
        x.save(); x.fillStyle = 'rgb(' + rgb.join(',') + ')'; x.textBaseline = 'alphabetic';
        x.font = (r.i ? 'italic ' : '') + (r.b ? 'bold ' : '') + (8 * S) + 'px system-ui, sans-serif';
        x.fillText(ch, cx * S, (oy + 7) * S); x.restore();
      }
      cx += adv;
    });
    var fill = function (y0, y1) { x.fillStyle = 'rgb(' + rgb.join(',') + ')'; var a = Math.round(y0 * S), b = Math.round(y1 * S); x.fillRect(Math.round(start * S), a, Math.round((cx - start) * S), Math.max(1, b - a)); };
    if (r.u) fill(oy + 8, oy + 9);
    if (r.s) fill(oy + 3.5, oy + 4.5);
  });
}

/* lines: array of lines; a line is an array of runs {text,color,bold,italic,underlined,strikethrough,obfuscated}
 * (the editor's short names t,b,i,u,s,k work too). opts: scale (int), shadow, background, bgColor, padding,
 * lineHeight, align, defaultColor, seed */
function render(lines, opts) {
  opts = opts || {};
  var S = Math.max(1, Math.round(opts.scale || 2)), pad = opts.padding === undefined ? 1 : opts.padding, lh = opts.lineHeight || 10;
  var def = opts.defaultColor || '#ffffff';
  if (lines.length && !Array.isArray(lines[0])) lines = [lines];
  var L = lines.map(function (l) { return toRuns(l, def); }), widths = L.map(lineW);
  var bg = opts.background !== false, shadow = opts.shadow !== false;
  var W = Math.max(1, Math.max.apply(null, widths.concat([0]))), H = (L.length - 1) * lh + 8;
  var tw = W + (bg ? pad * 2 : 0) + (shadow ? 1 : 0), th = H + (bg ? pad * 2 : 0) + (shadow ? 1 : 0);
  var cv = document.createElement('canvas'); cv.width = tw * S; cv.height = th * S;
  var x = cv.getContext('2d'); x.imageSmoothingEnabled = false;
  if (bg) { x.fillStyle = opts.bgColor || 'rgba(0,0,0,0.251)'; x.fillRect(0, 0, (W + pad * 2) * S, (H + pad * 2) * S); }
  var seed = (opts.seed === undefined ? Math.floor(performance.now() / 90) : opts.seed) >>> 0;
  var rnd = function () { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed / 4294967296; };
  var animated = L.some(function (l) { return l.some(function (r) { return r.k; }); });
  L.forEach(function (runs, i) {
    var ox = (bg ? pad : 0) + (opts.align === 'left' ? 0 : (W - widths[i]) / 2), oy = (bg ? pad : 0) + i * lh;
    ox = Math.floor(ox);
    if (shadow) paint(x, runs, ox + 1, oy + 1, S, true, rnd);
    paint(x, runs, ox, oy, S, false, rnd);
  });
  cv.mcW = tw; cv.mcH = th; cv.mcScale = S; cv.mcAnimated = animated;
  return cv;
}
function measure(lines, opts) {
  opts = opts || {};
  if (lines.length && !Array.isArray(lines[0])) lines = [lines];
  var L = lines.map(function (l) { return toRuns(l, '#fff'); }), w = Math.max.apply(null, L.map(lineW).concat([0]));
  return { width: w, height: (L.length - 1) * (opts.lineHeight || 10) + 8 };
}

A.onchange(function (s) { if (s.state === 'ready') { loaded = false; loading = null; load(); } else if (s.state !== 'ready') { loaded = false; glyphs.clear(); } });
window.MCFont = {
  load: load, render: render, measure: measure,
  get ready() { return loaded; },
  onready: function (fn) { listeners.push(fn); if (loaded) fn(); return function () { var i = listeners.indexOf(fn); if (i >= 0) listeners.splice(i, 1); }; }
};
if (A.state === 'ready') load(); else A.status().then(function (s) { if (s.state === 'ready') load(); });
})();
