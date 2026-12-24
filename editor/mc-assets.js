/* MCAssets: client side of the asset service (see docs/EDITOR-RENDER.md).
 * Fetches selected files of the Minecraft client jar through the plugin (never from Mojang directly),
 * decodes textures to ImageBitmaps and caches everything with a size cap. No dependencies. */
(function () {
'use strict';

var BASE = 'assets/';
var CACHE_BYTES = 96 * 1024 * 1024;     // decoded texture cache cap
var JSON_MAX = 4000;                    // cached json documents
var listeners = [];
var info = { state: 'unknown', version: '', message: '', progress: 0 };
var epoch = 0;                          // bumps when the asset set may have changed (cache reset)
var jsonCache = new Map(), imgCache = new Map(), pend = new Map(), idxCache = new Map(), metaCache = new Map();
var imgBytes = 0, pollTimer = 0, firstStatus = null;

function norm(p) {
  p = String(p == null ? '' : p).trim();
  if (p.indexOf(':') > 0 && /^[a-z0-9_.-]+:/.test(p)) p = p.replace(/^minecraft:/, '').replace(/^[a-z0-9_.-]+:/, '');
  return p.replace(/^\/+/, '');
}
function bad(p) { return !p || p.indexOf('..') >= 0 || p.indexOf('\\') >= 0 || p.indexOf('\0') >= 0; }
function enc(p) { return p.split('/').map(encodeURIComponent).join('/'); }
function emit() { for (var i = 0; i < listeners.length; i++) { try { listeners[i](snapshot()); } catch (e) { /* listener failure must not break others */ } } }
function snapshot() { return { state: info.state, version: info.version, message: info.message, progress: info.progress }; }

function reset() {
  epoch++;
  jsonCache.clear(); idxCache.clear(); metaCache.clear(); pend.clear(); metaSet = null;
  imgCache.clear(); imgBytes = 0;
}

function apply(s) {
  if (!s || typeof s !== 'object') return;
  var was = info.state;
  var next = { state: String(s.state || 'off'), version: String(s.version || ''), message: String(s.message || ''), progress: Number(s.progress) || 0 };
  var changed = next.state !== info.state || next.version !== info.version || next.message !== info.message || Math.abs(next.progress - info.progress) > 0.004;
  info = next;
  if (was !== info.state && (info.state === 'ready' || was === 'ready')) reset();
  if (info.state === 'downloading') schedulePoll(); else if (pollTimer) { clearTimeout(pollTimer); pollTimer = 0; }
  if (changed) emit();
}
function schedulePoll() {
  if (pollTimer) return;
  pollTimer = setTimeout(function () { pollTimer = 0; status(); }, 900);
}
function status() {
  var p = fetch(BASE + 'status', { cache: 'no-store' }).then(function (r) {
    if (!r.ok) throw new Error('status ' + r.status);
    return r.json();
  }).then(function (s) { apply(s); return snapshot(); }).catch(function () {
    // old backend without the asset service: behave as "off"
    if (info.state === 'unknown') apply({ state: 'off' });
    return snapshot();
  });
  if (!firstStatus) firstStatus = p;
  return p;
}
function prepare() {
  return fetch(BASE + 'prepare', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}', cache: 'no-store' })
    .then(function (r) { return r.json().catch(function () { return null; }); })
    .then(function (s) { if (s && s.state) apply(s); return status(); })
    .catch(function (e) { apply({ state: 'error', message: String(e && e.message || e) }); return snapshot(); });
}
function whenKnown() { return info.state === 'unknown' ? (firstStatus || status()) : Promise.resolve(); }

function fetchRaw(path) {
  return fetch(BASE + 'f/' + enc(path), { cache: 'force-cache' }).then(function (r) { return r.ok ? r : null; }).catch(function () { return null; });
}
function once(key, make) {
  if (pend.has(key)) return pend.get(key);
  var ep = epoch;
  var p = make().then(function (v) { if (pend.get(key) === p) pend.delete(key); return { v: v, ep: ep }; }, function () { if (pend.get(key) === p) pend.delete(key); return { v: null, ep: ep }; });
  pend.set(key, p);
  return p;
}

function json(path) {
  path = norm(path);
  if (bad(path)) return Promise.resolve(null);
  if (jsonCache.has(path)) return Promise.resolve(jsonCache.get(path));
  return whenKnown().then(function () {
    if (info.state !== 'ready') return null;
    return once('j:' + path, function () { return fetchRaw(path).then(function (r) { return r ? r.json().catch(function () { return null; }) : null; }); }).then(function (o) {
      if (o.ep === epoch) {
        if (jsonCache.size >= JSON_MAX) jsonCache.delete(jsonCache.keys().next().value);
        jsonCache.set(path, o.v);
      }
      return o.v;
    });
  });
}
function text(path) {
  path = norm(path);
  if (bad(path)) return Promise.resolve(null);
  return whenKnown().then(function () { if (info.state !== 'ready') return null; return fetchRaw(path).then(function (r) { return r ? r.text() : null; }); });
}
function decode(blob) {
  if (typeof createImageBitmap === 'function') {
    return createImageBitmap(blob, { premultiplyAlpha: 'none', colorSpaceConversion: 'none' }).catch(function () { return createImageBitmap(blob); });
  }
  return new Promise(function (res, rej) {
    var u = URL.createObjectURL(blob), im = new Image();
    im.onload = function () { URL.revokeObjectURL(u); res(im); };
    im.onerror = function () { URL.revokeObjectURL(u); rej(new Error('decode')); };
    im.src = u;
  });
}
function remember(key, bmp) {
  var bytes = bmp ? (bmp.width * bmp.height * 4) : 64;
  imgCache.set(key, { bmp: bmp, bytes: bytes });
  imgBytes += bytes;
  while (imgBytes > CACHE_BYTES && imgCache.size > 1) {            // drop the oldest entries; users keep their own reference
    var k = imgCache.keys().next().value; var e = imgCache.get(k); imgCache.delete(k); imgBytes -= e.bytes;
  }
}
function image(path) {
  path = norm(path);
  if (bad(path)) return Promise.resolve(null);
  if (!/\.png$/.test(path)) path += '.png';
  var hit = imgCache.get(path);
  if (hit) { imgCache.delete(path); imgCache.set(path, hit); return Promise.resolve(hit.bmp); }
  return whenKnown().then(function () {
    if (info.state !== 'ready') return null;
    return once('i:' + path, function () { return fetchRaw(path).then(function (r) { return r ? r.blob().then(decode) : null; }); }).then(function (o) {
      if (o.ep === epoch) remember(path, o.v);
      return o.v;
    });
  });
}
var metaSet = null;       // paths that have a .mcmeta file (from one recursive index call), or false if unknown
function loadMetaSet() {
  if (metaSet !== null) return Promise.resolve(metaSet);
  return whenKnown().then(function () {
    if (info.state !== 'ready') return false;
    return once('x:meta', function () { return fetch(BASE + 'index?prefix=' + encodeURIComponent('textures/'), { cache: 'no-store' }).then(function (r) { return r.ok ? r.json() : []; }); }).then(function (o) {
      var set = new Set(); (Array.isArray(o.v) ? o.v : []).forEach(function (n) { n = String(n).replace(/^assets\/minecraft\//, ''); if (/\.mcmeta$/.test(n)) set.add(n.indexOf('textures/') === 0 ? n : 'textures/' + n); });
      if (o.ep === epoch) metaSet = set.size ? set : false;
      return set.size ? set : false;
    });
  });
}
function mcmeta(path) {   // animation description of a texture, or null
  path = norm(path); if (!/\.png$/.test(path)) path += '.png';
  if (metaCache.has(path)) return Promise.resolve(metaCache.get(path));
  return loadMetaSet().then(function (set) {
    if (set && !set.has(path + '.mcmeta')) { metaCache.set(path, null); return null; }
    return json(path + '.mcmeta').then(function (m) { metaCache.set(path, m); return m; });
  });
}
function index(prefix) {
  prefix = norm(prefix);
  if (idxCache.has(prefix)) return Promise.resolve(idxCache.get(prefix));
  return whenKnown().then(function () {
    if (info.state !== 'ready') return [];
    return once('x:' + prefix, function () {
      return fetch(BASE + 'index?prefix=' + encodeURIComponent(prefix), { cache: 'no-store' }).then(function (r) { return r.ok ? r.json() : []; });
    }).then(function (o) {
      var list = Array.isArray(o.v) ? o.v.map(function (n) { n = String(n).replace(/^assets\/minecraft\//, ''); return n.indexOf(prefix) === 0 ? n.slice(prefix.length) : n; }) : [];
      list = list.filter(function (n) { return n && (prefix.slice(-1) !== '/' || n.indexOf('/') < 0); });
      if (o.ep === epoch) idxCache.set(prefix, list);
      return list;
    });
  });
}
/* names (without extension) directly below a prefix, e.g. namesOf('textures/item/') -> ['apple', ...] */
function names(prefix) {
  return index(prefix).then(function (l) { return l.map(function (n) { return n.replace(/\.(png|json)$/, ''); }).filter(function (n, i, a) { return n && a.indexOf(n) === i; }); });
}
var skinCache = new Map();
function skin(nameOrValue) {
  var key = String(nameOrValue || '').trim();
  if (!key) return Promise.resolve(null);
  if (skinCache.has(key)) return skinCache.get(key);
  var p = whenKnown().then(function () {
    if (info.state !== 'ready') return null;
    return fetch(BASE + 'skin/' + encodeURIComponent(key), { cache: 'force-cache' }).then(function (r) { return r.ok ? r.blob().then(decode) : null; });
  }).catch(function () { return null; });
  if (skinCache.size > 64) skinCache.delete(skinCache.keys().next().value);
  skinCache.set(key, p);
  p.then(function (v) { if (!v && skinCache.get(key) === p) skinCache.delete(key); });
  return p;
}
function onchange(fn) {
  if (typeof fn !== 'function') return function () {};
  listeners.push(fn);
  return function () { var i = listeners.indexOf(fn); if (i >= 0) listeners.splice(i, 1); };
}

window.MCAssets = {
  status: status, prepare: prepare, json: json, text: text, image: image, mcmeta: mcmeta, index: index, names: names, skin: skin,
  onchange: onchange, apply: apply, norm: norm,
  get state() { return info.state; }, get info() { return snapshot(); }, get ready() { return info.state === 'ready'; },
  get epoch() { return epoch; },
  cacheBytes: function () { return imgBytes; }
};
status();
})();
