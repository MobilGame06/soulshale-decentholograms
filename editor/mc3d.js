/* MC3D: Minecraft item, block, head and mob renderer for the hologram editor preview.
 * Plain script, no dependencies. WebGL1 with a 2D software fallback. All textures and models come from
 * MCAssets (the client jar, served by the plugin); mob geometry comes from MCMobs (mobs.js). */
(function () {
'use strict';

var A = window.MCAssets;
var D2R = Math.PI / 180;

/* ------------------------------------------------------------------ math (column-major 4x4) */
function m4() { return new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]); }
function mul(a, b) {
  var o = new Float32Array(16);
  for (var c = 0; c < 4; c++) for (var r = 0; r < 4; r++) {
    var s = 0; for (var k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
    o[c * 4 + r] = s;
  }
  return o;
}
function mulN() { var r = arguments[0]; for (var i = 1; i < arguments.length; i++) r = mul(r, arguments[i]); return r; }
function trM(x, y, z) { var m = m4(); m[12] = x; m[13] = y; m[14] = z; return m; }
function scM(x, y, z) { var m = m4(); m[0] = x; m[5] = y; m[10] = z; return m; }
function rxM(d) { var c = Math.cos(d * D2R), s = Math.sin(d * D2R), m = m4(); m[5] = c; m[6] = s; m[9] = -s; m[10] = c; return m; }
function ryM(d) { var c = Math.cos(d * D2R), s = Math.sin(d * D2R), m = m4(); m[0] = c; m[2] = -s; m[8] = s; m[10] = c; return m; }
function rzM(d) { var c = Math.cos(d * D2R), s = Math.sin(d * D2R), m = m4(); m[0] = c; m[1] = s; m[4] = -s; m[5] = c; return m; }
function quatM(q) {
  var x = q[0], y = q[1], z = q[2], w = q[3], m = m4();
  var n = Math.sqrt(x * x + y * y + z * z + w * w) || 1; x /= n; y /= n; z /= n; w /= n;
  m[0] = 1 - 2 * (y * y + z * z); m[1] = 2 * (x * y + z * w); m[2] = 2 * (x * z - y * w);
  m[4] = 2 * (x * y - z * w); m[5] = 1 - 2 * (x * x + z * z); m[6] = 2 * (y * z + x * w);
  m[8] = 2 * (x * z + y * w); m[9] = 2 * (y * z - x * w); m[10] = 1 - 2 * (x * x + y * y);
  return m;
}
function xp(m, x, y, z) { return [m[0] * x + m[4] * y + m[8] * z + m[12], m[1] * x + m[5] * y + m[9] * z + m[13], m[2] * x + m[6] * y + m[10] * z + m[14]]; }
function xn(m, x, y, z) { return [m[0] * x + m[4] * y + m[8] * z, m[1] * x + m[5] * y + m[9] * z, m[2] * x + m[6] * y + m[10] * z]; }
function norm3(v) { var l = Math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) || 1; return [v[0] / l, v[1] / l, v[2] / l]; }
function cross(a, b) { return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]; }
function sub(a, b) { return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]; }
function nearestAxis(n) {
  var ax = Math.abs(n[0]), ay = Math.abs(n[1]), az = Math.abs(n[2]);
  if (ay >= ax && ay >= az) return [0, n[1] < 0 ? -1 : 1, 0];
  if (ax >= az) return [n[0] < 0 ? -1 : 1, 0, 0];
  return [0, 0, n[2] < 0 ? -1 : 1];
}
/* item display transform: translate * Rx*Ry*Rz * scale (JOML rotationXYZ as in the game) */
function displayM(d) {
  if (!d) return m4();
  var t = d.translation || [0, 0, 0], r = d.rotation || [0, 0, 0], s = d.scale || [1, 1, 1];
  var cl = function (v) { return Math.max(-80, Math.min(80, v)); };
  return mulN(trM(cl(t[0]) / 16, cl(t[1]) / 16, cl(t[2]) / 16), rxM(r[0]), ryM(r[1]), rzM(r[2]), scM(Math.min(4, s[0]), Math.min(4, s[1]), Math.min(4, s[2])));
}
/* item definition "transformation": translation * left_rotation * scale * right_rotation */
function transformationM(t) {
  if (!t) return m4();
  if (Array.isArray(t) && t.length === 16) { var m = m4(); for (var i = 0; i < 4; i++) for (var j = 0; j < 4; j++) m[j * 4 + i] = t[i * 4 + j]; return m; }
  var tr = t.translation || [0, 0, 0], l = t.left_rotation || [0, 0, 0, 1], s = t.scale || [1, 1, 1], r = t.right_rotation || [0, 0, 0, 1];
  return mulN(trM(tr[0], tr[1], tr[2]), quatM(l), scM(s[0], s[1], s[2]), quatM(r));
}

/* ------------------------------------------------------------------ colours */
function rgb(i) { return [((i >> 16) & 255) / 255, ((i >> 8) & 255) / 255, (i & 255) / 255]; }
var TINT = { grass: 0x91BD59, foliage: 0x77AB2F, water: 0x3F76E4, leather: 0xA06540, potion: 0x385DC6 };
var DYE = { white: 0xF9FFFE, orange: 0xF9801D, magenta: 0xC74EBD, light_blue: 0x3AB3DA, yellow: 0xFED83D, lime: 0x80C71F, pink: 0xF38BAA, gray: 0x474F52, light_gray: 0x9D9D97, cyan: 0x169C9C, purple: 0x8932B8, blue: 0x3C44AA, brown: 0x835432, green: 0x5E7C16, red: 0xB02E26, black: 0x1D1D21 };

/* ------------------------------------------------------------------ textures */
var texCache = new Map();               // path -> Promise<Tex>
var TEX_MAX = 600;
var missingCanvas = null;
function missingBitmap() {
  if (missingCanvas) return missingCanvas;
  var c = document.createElement('canvas'); c.width = c.height = 16;
  var x = c.getContext('2d');
  for (var yy = 0; yy < 2; yy++) for (var xx = 0; xx < 2; xx++) { x.fillStyle = (xx ^ yy) ? '#f800f8' : '#000000'; x.fillRect(xx * 8, yy * 8, 8, 8); }
  missingCanvas = c; return c;
}
function Tex(path, bmp, meta, missing) {
  this.path = path; this.bmp = bmp; this.w = bmp.width; this.h = bmp.height; this.missing = !!missing;
  this.fw = this.w; this.fh = this.h; this.anim = null; this.gl = null; this.glCtx = null; this._px = null;
  var a = meta && meta.animation;
  if (a) {
    var fw = a.width || this.w, fh = a.height || (a.width ? a.width : this.w);
    if (fh > 0 && fw > 0 && this.h >= fh) {
      var n = Math.floor(this.h / fh), ft = a.frametime || 1, seq = [], total = 0;
      if (Array.isArray(a.frames) && a.frames.length) {
        a.frames.forEach(function (f) { var i = typeof f === 'number' ? f : f.index, t = typeof f === 'number' ? ft : (f.time || ft); if (i < n) { seq.push([i, t]); total += t; } });
      } else for (var i = 0; i < n; i++) { seq.push([i, ft]); total += ft; }
      this.fw = fw; this.fh = fh;
      if (seq.length > 1) this.anim = { seq: seq, total: total };
    }
  }
}
Tex.prototype.frameAt = function (ms) {
  if (!this.anim) return 0;
  var t = Math.floor(ms / 50) % this.anim.total;
  for (var i = 0; i < this.anim.seq.length; i++) { t -= this.anim.seq[i][1]; if (t < 0) return this.anim.seq[i][0]; }
  return 0;
};
Tex.prototype.pixels = function () {          // RGBA of the whole image (for extrusion and the software renderer)
  if (this._px) return this._px;
  var c = document.createElement('canvas'); c.width = this.w; c.height = this.h;
  var x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(this.bmp, 0, 0);
  this._px = x.getImageData(0, 0, this.w, this.h); return this._px;
};
function texPath(ref) {
  var p = A.norm(ref);
  if (!/\.png$/.test(p)) p += '.png';
  return /^textures\//.test(p) ? p : 'textures/' + p;
}
function getTex(path) {
  var hit = texCache.get(path);
  if (hit) { texCache.delete(path); texCache.set(path, hit); return hit; }
  var p = Promise.all([A.image(path), A.mcmeta(path)]).then(function (r) {
    return r[0] ? new Tex(path, r[0], r[1], false) : new Tex(path, missingBitmap(), null, true);
  });
  texCache.set(path, p);
  if (texCache.size > TEX_MAX) {
    var k = texCache.keys().next().value, old = texCache.get(k); texCache.delete(k);
    old.then(function (t) { freeTex(t); });
  }
  return p;
}
function freeTex(t) { if (t.gl && t.glCtx && !t.glCtx.isContextLost()) { try { t.glCtx.deleteTexture(t.gl); } catch (e) { /* gone */ } } t.gl = null; t.glCtx = null; }

/* ------------------------------------------------------------------ mesh builder */
function MB() { this.groups = []; this.cur = null; this.min = [1e9, 1e9, 1e9]; this.max = [-1e9, -1e9, -1e9]; this.n = 0; }
MB.prototype.group = function (tex, mode) {
  mode = mode || 0;
  if (!this.cur || this.cur.tex !== tex || this.cur.mode !== mode) { this.cur = { tex: tex, mode: mode, v: [] }; this.groups.push(this.cur); }
  return this.cur;
};
/* P: 4 points TL,BL,BR,TR; UV: 4 [u,v] in 0..1 (frame relative); col [r,g,b]; nrm [x,y,z] */
MB.prototype.quad = function (tex, P, UV, col, nrm, mode) {
  var g = this.group(tex, mode), o = [0, 1, 2, 0, 2, 3];
  var gn = cross(sub(P[1], P[0]), sub(P[2], P[1]));
  if (gn[0] * nrm[0] + gn[1] * nrm[1] + gn[2] * nrm[2] < 0) { P = [P[0], P[3], P[2], P[1]]; UV = [UV[0], UV[3], UV[2], UV[1]]; }   // keep front faces counter-clockwise
  for (var k = 0; k < 6; k++) {
    var i = o[k], p = P[i];
    g.v.push(p[0], p[1], p[2], UV[i][0], UV[i][1], col[0], col[1], col[2], nrm[0], nrm[1], nrm[2]);
    for (var a = 0; a < 3; a++) { if (p[a] < this.min[a]) this.min[a] = p[a]; if (p[a] > this.max[a]) this.max[a] = p[a]; }
  }
  this.n++;
};
MB.prototype.finish = function () {
  this.groups.forEach(function (g) { g.data = new Float32Array(g.v); g.count = g.data.length / 11; g.v = null; });
  return this;
};
/* transform a finished mesh set of quads: quads are kept as simple records until baked with a matrix */
function Q(tex, P, UV, col, nrm, mode) { return { tex: tex, P: P, UV: UV, col: col, nrm: nrm, mode: mode || 0 }; }
function bakeInto(mb, quads, M) {
  quads.forEach(function (q) {
    var P = q.P.map(function (p) { return xp(M, p[0], p[1], p[2]); });
    var n = norm3(xn(M, q.nrm[0], q.nrm[1], q.nrm[2]));
    mb.quad(q.tex, P, q.UV, q.col, n, q.mode);
  });
}

/* ------------------------------------------------------------------ block model faces */
var DIRS = ['down', 'up', 'north', 'south', 'west', 'east'];
function faceCorners(d, f, t) {   // TL, BL, BR, TR as seen from outside (model units 0..16, y up)
  var x1 = f[0], y1 = f[1], z1 = f[2], x2 = t[0], y2 = t[1], z2 = t[2];
  switch (d) {
    case 'up': return [[x1, y2, z1], [x1, y2, z2], [x2, y2, z2], [x2, y2, z1]];
    case 'down': return [[x1, y1, z2], [x1, y1, z1], [x2, y1, z1], [x2, y1, z2]];
    case 'north': return [[x2, y2, z1], [x2, y1, z1], [x1, y1, z1], [x1, y2, z1]];
    case 'south': return [[x1, y2, z2], [x1, y1, z2], [x2, y1, z2], [x2, y2, z2]];
    case 'west': return [[x1, y2, z1], [x1, y1, z1], [x1, y1, z2], [x1, y2, z2]];
    default: return [[x2, y2, z2], [x2, y1, z2], [x2, y1, z1], [x2, y2, z1]];   // east
  }
}
function defaultUV(d, f, t) {
  var x1 = f[0], y1 = f[1], z1 = f[2], x2 = t[0], y2 = t[1], z2 = t[2];
  switch (d) {
    case 'down': return [x1, 16 - z2, x2, 16 - z1];
    case 'up': return [x1, z1, x2, z2];
    case 'north': return [16 - x2, 16 - y2, 16 - x1, 16 - y1];
    case 'south': return [x1, 16 - y2, x2, 16 - y1];
    case 'west': return [z1, 16 - y2, z2, 16 - y1];
    default: return [16 - z2, 16 - y2, 16 - z1, 16 - y1];
  }
}
function uvCorners(uv, rot) {     // texture coords (0..16) for TL,BL,BR,TR, rotated clockwise by rot degrees
  var c = [[uv[0], uv[1]], [uv[0], uv[3]], [uv[2], uv[3]], [uv[2], uv[1]]], k = ((rot || 0) / 90 | 0) & 3, o = [];
  for (var i = 0; i < 4; i++) o.push(c[(i + k) & 3]);
  return o;
}
function elementRotation(el, P) {
  var r = el.rotation; if (!r || !r.angle) return P;
  var o = r.origin || [8, 8, 8], a = r.angle * D2R, c = Math.cos(a), s = Math.sin(a), ax = r.axis;
  var sc = r.rescale ? 1 / Math.cos(Math.abs(a)) : 1;
  return P.map(function (p) {
    var x = p[0] - o[0], y = p[1] - o[1], z = p[2] - o[2];
    if (r.rescale) { if (ax === 'x') { y *= sc; z *= sc; } else if (ax === 'y') { x *= sc; z *= sc; } else { x *= sc; y *= sc; } }
    var nx = x, ny = y, nz = z;
    if (ax === 'x') { ny = y * c - z * s; nz = y * s + z * c; }
    else if (ax === 'y') { nx = x * c + z * s; nz = -x * s + z * c; }
    else { nx = x * c - y * s; ny = x * s + y * c; }
    return [nx + o[0], ny + o[1], nz + o[2]];
  });
}
function resolveRef(tx, ref) {
  var guard = 0;
  while (guard++ < 24) {
    if (ref && typeof ref === 'object' && typeof ref.sprite === 'string') ref = ref.sprite;      // {sprite, force_translucent}
    if (typeof ref === 'string' && ref.charAt(0) === '#') ref = tx[ref.slice(1)]; else break;
  }
  if (ref && typeof ref === 'object' && typeof ref.sprite === 'string') ref = ref.sprite;
  return (typeof ref === 'string' && ref.charAt(0) !== '#') ? ref : null;
}
function tintColor(tints, idx) {
  if (idx === undefined || idx === null || idx < 0) return [1, 1, 1];
  var c = tints && tints[idx];
  return c === undefined || c === null ? [1, 1, 1] : rgb(c);
}
/* returns quads for a resolved model (non generated) */
async function bakeElements(model, tints) {
  var quads = [], els = model.elements || [], paths = {}, i, j;
  for (i = 0; i < els.length; i++) for (var d in els[i].faces || {}) {
    var rp = resolveRef(model.textures, els[i].faces[d].texture); paths[rp ? texPath(rp) : '#missing'] = 1;
  }
  var tx = {};
  await Promise.all(Object.keys(paths).map(async function (p) { tx[p] = p === '#missing' ? new Tex('#missing', missingBitmap(), null, true) : await getTex(p); }));
  els.forEach(function (el) {
    var f = el.from, t = el.to;
    if (!f || !t) return;
    DIRS.forEach(function (dir) {
      var face = el.faces && el.faces[dir]; if (!face) return;
      var rp = resolveRef(model.textures, face.texture), tex = tx[rp ? texPath(rp) : '#missing'];
      var uv = face.uv || defaultUV(dir, f, t);
      var UV = uvCorners(uv, face.rotation).map(function (q) { return [q[0] / 16, q[1] / 16]; });
      var P = elementRotation(el, faceCorners(dir, f, t)).map(function (p) { return [p[0] / 16 - 0.5, p[1] / 16 - 0.5, p[2] / 16 - 0.5]; });
      var n = norm3(cross(sub(P[1], P[0]), sub(P[2], P[1])));
      quads.push(Q(tex, P, UV, tintColor(tints, face.tintindex), nearestAxis(n)));
    });
  });
  void j;
  return quads;
}
/* builtin/generated: every layer is a flat sprite extruded by 1/16 */
async function bakeGenerated(model, tints) {
  var quads = [], layer = 0;
  while (model.textures['layer' + layer] !== undefined && layer < 5) {
    var rp = resolveRef(model.textures, model.textures['layer' + layer]);
    var tex = rp ? await getTex(texPath(rp)) : new Tex('#missing', missingBitmap(), null, true);
    var col = tintColor(tints, layer), W = tex.fw, H = tex.fh, px = tex.pixels().data, s = 16 / W, sy = 16 / H;
    var front = function (dir, z0, z1) {
      var f = [0, 0, z0], t = [16, 16, z1], P = faceCorners(dir, f, t).map(function (p) { return [p[0] / 16 - 0.5, p[1] / 16 - 0.5, p[2] / 16 - 0.5]; });
      var UV = uvCorners(defaultUV(dir, f, t), 0).map(function (q) { return [q[0] / 16, q[1] / 16]; });
      quads.push(Q(tex, P, UV, col, dir === 'south' ? [0, 0, 1] : [0, 0, -1]));
    };
    front('north', 7.5, 8.5); front('south', 7.5, 8.5);
    var op = function (x, y) { return x >= 0 && y >= 0 && x < W && y < H && px[(y * tex.w + x) * 4 + 3] > 0; };
    for (var y = 0; y < H; y++) for (var x = 0; x < W; x++) {
      if (!op(x, y)) continue;
      var x0 = x * s, x1 = (x + 1) * s, yb = 16 - (y + 1) * sy, yt = 16 - y * sy;
      var uc = (x + 0.5) / W, vc = (y + 0.5) / H, UVc = [[uc, vc], [uc, vc], [uc, vc], [uc, vc]];
      var side = function (dir, ok) {
        if (ok) return;
        var P = faceCorners(dir, [x0, yb, 7.5], [x1, yt, 8.5]).map(function (p) { return [p[0] / 16 - 0.5, p[1] / 16 - 0.5, p[2] / 16 - 0.5]; });
        var nn = { up: [0, 1, 0], down: [0, -1, 0], west: [-1, 0, 0], east: [1, 0, 0] }[dir];
        quads.push(Q(tex, P, UVc, col, nn));
      };
      side('up', op(x, y - 1)); side('down', op(x, y + 1)); side('west', op(x - 1, y)); side('east', op(x + 1, y));
    }
    layer++;
  }
  return quads;
}

/* ------------------------------------------------------------------ model json resolution */
var modelCache = new Map();
function loadModel(path) {
  path = A.norm(path).replace(/^models\//, '').replace(/\.json$/, '');
  var hit = modelCache.get(path); if (hit) return hit;
  var p = (async function () {
    var chain = [], cur = path, g = 0, builtin = null;
    while (cur && g++ < 16) {
      if (cur.indexOf('builtin/') === 0) { builtin = cur.slice(8); break; }
      var j = await A.json('models/' + cur + '.json');
      if (!j) { if (!chain.length) return null; break; }
      chain.push(j); cur = j.parent ? A.norm(j.parent).replace(/^models\//, '') : null;
    }
    if (!chain.length && !builtin) return null;
    var m = { textures: {}, elements: null, display: {}, guiLight: null, builtin: builtin, path: path };
    for (var i = chain.length - 1; i >= 0; i--) {
      var c = chain[i];
      if (c.textures) for (var k in c.textures) m.textures[k] = c.textures[k];
      if (c.elements) m.elements = c.elements;
      if (c.display) for (var d in c.display) m.display[d] = c.display[d];
      if (c.gui_light) m.guiLight = c.gui_light;
    }
    return m;
  })();
  modelCache.set(path, p);
  if (modelCache.size > 1500) modelCache.delete(modelCache.keys().next().value);
  return p;
}

/* ------------------------------------------------------------------ item definitions */
function localTime(pattern, d) {
  var p2 = function (n) { return (n < 10 ? '0' : '') + n; };
  return String(pattern || '').replace(/yyyy|MM|dd|HH|mm|ss/g, function (t) {
    return { yyyy: d.getFullYear(), MM: p2(d.getMonth() + 1), dd: p2(d.getDate()), HH: p2(d.getHours()), mm: p2(d.getMinutes()), ss: p2(d.getSeconds()) }[t];
  });
}
function sameCase(a, b) { return A.norm(String(a)) === A.norm(String(b)); }
var colormaps = {};
async function colormapColor(name, temp, down) {
  var tex = colormaps[name] || (colormaps[name] = getTex('textures/colormap/' + name + '.png'));
  tex = await tex;
  if (tex.missing) return null;
  var d = Math.max(0, Math.min(1, down)) * Math.max(0, Math.min(1, temp)), t = Math.max(0, Math.min(1, temp));
  var x = Math.floor((1 - t) * 255), y = Math.floor((1 - d) * 255), px = tex.pixels().data, i = (y * tex.w + x) * 4;
  return (px[i] << 16) | (px[i + 1] << 8) | px[i + 2];
}
async function evalTints(list, ctx) {
  var out = [];
  for (var i = 0; list && i < list.length; i++) {
    var t = list[i], type = A.norm(t.type || ''), c = null;
    if (type === 'constant') c = Array.isArray(t.value) ? (Math.round(t.value[0] * 255) << 16 | Math.round(t.value[1] * 255) << 8 | Math.round(t.value[2] * 255)) : (t.value & 0xFFFFFF);
    else if (type === 'grass') c = await colormapColor('grass', t.temperature === undefined ? 0.8 : t.temperature, t.downfall === undefined ? 0.4 : t.downfall);
    else if (type === 'dye' || type === 'potion' || type === 'firework' || type === 'map_color' || type === 'custom_model_data' || type === 'team') c = t.default !== undefined ? (t.default & 0xFFFFFF) : null;
    if (c === null && type === 'grass') c = TINT.grass;
    out.push(c === null ? undefined : c);
  }
  return out;
}
function condBool(prop, node, ctx) {
  prop = A.norm(prop);
  if (prop === 'has_component' || prop === 'component') return false;
  return false;
}
function selectValue(prop, node, ctx) {
  prop = A.norm(prop);
  switch (prop) {
    case 'display_context': return ctx.display;
    case 'local_time': return localTime(node.pattern || 'yyyy-MM-dd', ctx.time || new Date());
    case 'main_hand': return 'right';
    case 'charge_type': return 'none';
    case 'context_dimension': return 'overworld';
    default: return undefined;
  }
}
function rangeValue(prop, node) {
  prop = A.norm(prop);
  var v = prop === 'count' ? 1 : 0;
  return v * (node.scale === undefined ? 1 : node.scale);
}
/* returns a list of units {kind:'model'|'special', ...} for the default state of an item */
async function evalNode(node, ctx, xf) {
  if (!node || typeof node !== 'object') return [];
  var type = A.norm(node.type || ''), out = [], i;
  var myXf = node.transformation ? mul(xf || m4(), transformationM(node.transformation)) : xf;
  switch (type) {
    case 'model':
      return [{ kind: 'model', model: node.model, tints: await evalTints(node.tints, ctx), xf: myXf }];
    case 'empty': return [];
    case 'composite':
      for (i = 0; i < (node.models || []).length; i++) out = out.concat(await evalNode(node.models[i], ctx, myXf));
      return out;
    case 'condition':
      return evalNode(condBool(node.property, node, ctx) ? node.on_true : node.on_false, ctx, myXf);
    case 'select': {
      var val = selectValue(node.property, node, ctx);
      if (val !== undefined) for (i = 0; i < (node.cases || []).length; i++) {
        var w = node.cases[i].when, list = Array.isArray(w) ? w : [w];
        if (list.some(function (x) { return sameCase(x, val); })) return evalNode(node.cases[i].model, ctx, myXf);
      }
      return node.fallback ? evalNode(node.fallback, ctx, myXf) : [];
    }
    case 'range_dispatch': {
      var rv = rangeValue(node.property, node), pick = null;
      (node.entries || []).forEach(function (e) { if (e.threshold <= rv && (!pick || e.threshold >= pick.threshold)) pick = e; });
      if (pick) return evalNode(pick.model, ctx, myXf);
      return node.fallback ? evalNode(node.fallback, ctx, myXf) : [];
    }
    case 'special':
      return [{ kind: 'special', base: node.base, spec: node.model || {}, xf: myXf }];
    case 'bundle/selected_item':
      return [];
    default:
      return node.fallback ? evalNode(node.fallback, ctx, myXf) : [];
  }
}
async function itemUnits(id, ctx) {
  var def = await A.json('items/' + id + '.json');
  if (!def || !def.model) {
    // no definition (old data or a block id): try the matching model directly
    var m = await loadModel('item/' + id) ? 'item/' + id : (await loadModel('block/' + id) ? 'block/' + id : null);
    return m ? [{ kind: 'model', model: m, tints: [], xf: null }] : [];
  }
  return evalNode(def.model, ctx, null);
}

/* ------------------------------------------------------------------ cubes and part trees (entity style models) */
/* box UV like the game, in "data space" (y up, front at -z, x as in the Mojang model, right arm at -x).
 * cube: {u,v,x,y,z,w,h,d,inflate,mirror}; M maps data space (pixels) to the final space. */
function boxQuads(cube, tex, texW, texH, M, col, mode) {
  var inf = cube.inflate || 0, x0 = cube.x - inf, y0 = cube.y - inf, z0 = cube.z - inf;
  var x1 = cube.x + cube.w + inf, y1 = cube.y + cube.h + inf, z1 = cube.z + cube.d + inf;
  var u = cube.u, v = cube.v, w = cube.w, h = cube.h, d = cube.d, mir = !!cube.mirror;
  var R = [u, v + d, u + d, v + d + h], F = [u + d, v + d, u + d + w, v + d + h], L = [u + d + w, v + d, u + d + w + d, v + d + h], B = [u + d + w + d, v + d, u + d + w + d + w, v + d + h];
  var T = [u + d, v, u + d + w, v + d], Bo = [u + d + w, v, u + d + w + w, v + d];
  // each face: [normal(data), corners TL,BL,BR,TR, region]
  var faces = [
    { n: [0, 0, -1], P: [[x0, y1, z0], [x0, y0, z0], [x1, y0, z0], [x1, y1, z0]], r: F },                       // front
    { n: [0, 0, 1], P: [[x1, y1, z1], [x1, y0, z1], [x0, y0, z1], [x0, y1, z1]], r: B },                        // back
    { n: [-1, 0, 0], P: [[x0, y1, z1], [x0, y0, z1], [x0, y0, z0], [x0, y1, z0]], r: mir ? L : R },             // -x
    { n: [1, 0, 0], P: [[x1, y1, z0], [x1, y0, z0], [x1, y0, z1], [x1, y1, z1]], r: mir ? R : L },              // +x
    { n: [0, 1, 0], P: [[x0, y1, z1], [x0, y1, z0], [x1, y1, z0], [x1, y1, z1]], r: T },                        // top
    { n: [0, -1, 0], P: [[x0, y0, z0], [x0, y0, z1], [x1, y0, z1], [x1, y0, z0]], r: Bo }                       // bottom
  ];
  return faces.map(function (f) {
    var r = f.r, ul = r[0], ur = r[2], vt = r[1], vb = r[3];
    if (mir) { var t = ul; ul = ur; ur = t; }
    var UV = [[ul / texW, vt / texH], [ul / texW, vb / texH], [ur / texW, vb / texH], [ur / texW, vt / texH]];
    var P = f.P.map(function (p) { return xp(M, p[0], p[1], p[2]); });
    var n = norm3(xn(M, f.n[0], f.n[1], f.n[2]));
    return Q(tex, P, UV, col || [1, 1, 1], n, mode);
  });
}
function partQuads(part, parent, ctx, out) {
  if (part.hidden) return;
  var rot = part.rotation || [0, 0, 0], pv = part.pivot || [0, 0, 0];
  var M = mulN(parent, trM(pv[0], pv[1], pv[2]), rzM(rot[2]), ryM(rot[1]), rxM(rot[0]), part.scale ? scM(part.scale, part.scale, part.scale) : m4());
  (part.cubes || []).forEach(function (c) {
    // cube coordinates are given in model space, pivot is already part of M, so move the cube back
    var cc = { u: c.u, v: c.v, x: c.x - pv[0], y: c.y - pv[1], z: c.z - pv[2], w: c.w, h: c.h, d: c.d, inflate: c.inflate, mirror: c.mirror };
    var tex = ctx.texFor(part, c);
    boxQuads(cc, tex, ctx.texW, ctx.texH, M, ctx.col, 0).forEach(function (q) { out.push(q); });
  });
  (part.children || []).forEach(function (ch) { partQuads(ch, M, ctx, out); });
}
/* data space (px, y up, front -z) -> final space (blocks): mirror z so the front looks at +z, scale 1/16 */
var ENT_M = mulN(scM(1 / 16, 1 / 16, -1 / 16));

/* ------------------------------------------------------------------ specials (hand made models in centred block space) */
function cubeQuadsPx(tex, texW, texH, cubes, M, col) {
  var out = [];
  cubes.forEach(function (c) { boxQuads(c, tex, texW, texH, M, col, 0).forEach(function (q) { out.push(q); }); });
  return out;
}
async function getTexOrMissing(p) { return getTex(p); }
var SKULL = {
  skeleton: { tex: 'entity/skeleton/skeleton.png', w: 64, h: 32, hat: false },
  wither_skeleton: { tex: 'entity/skeleton/wither_skeleton.png', w: 64, h: 32, hat: false },
  zombie: { tex: 'entity/zombie/zombie.png', w: 64, h: 64, hat: true },
  creeper: { tex: 'entity/creeper/creeper.png', w: 64, h: 32, hat: false },
  piglin: { tex: 'entity/piglin/piglin.png', w: 64, h: 64, hat: false, piglin: true },
  player: { tex: null, w: 64, h: 64, hat: true },
  dragon: { tex: 'entity/enderdragon/dragon.png', w: 256, h: 256, hat: false, dragon: true }
};
/* Legacy 64x32 skins (like Notch's): the client forces the head opaque and drops the hat layer when it
   has no transparent pixel at all ("legacy skin transparency hack"), otherwise it would be a black box. */
function legacySkin(bmp) {
  if (!bmp || bmp.height !== 32) return bmp;
  var c = document.createElement('canvas'); c.width = bmp.width; c.height = bmp.height;
  var x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(bmp, 0, 0);
  var hat = x.getImageData(32, 0, 32, 16), d = hat.data, solid = true, i;
  for (i = 3; i < d.length; i += 4) if (d[i] < 128) { solid = false; break; }
  if (solid) x.clearRect(32, 0, 32, 16);
  var head = x.getImageData(0, 0, 32, 16), h = head.data;
  for (i = 3; i < h.length; i += 4) h[i] = 255;
  x.putImageData(head, 0, 0);
  return c;
}
/* head: 8x8x8 box standing on the block floor (y -0.5..0), front towards +z */
async function skullQuads(kind, skinBmp) {
  var k = SKULL[kind]; if (!k) return null;
  var tex;
  if (kind === 'player') {
    if (skinBmp) { tex = new Tex('skin', legacySkin(skinBmp), null, false); }
    else tex = await getTex('textures/entity/player/wide/steve.png');
  } else tex = await getTex(texPath(k.tex));
  var tw = k.w, th = k.h;
  if (kind === 'player' && !tex.missing) { tw = tex.w; th = tex.h; }
  var M = mulN(trM(0, -0.5, 0), ENT_M);
  var cubes = [{ u: 0, v: 0, x: -4, y: 0, z: -4, w: 8, h: 8, d: 8 }];
  if (k.piglin) {
    cubes = [{ u: 0, v: 0, x: -5, y: 0, z: -4, w: 10, h: 8, d: 8 }, { u: 31, v: 1, x: -2, y: 0, z: -5, w: 4, h: 4, d: 1 },
      { u: 2, v: 4, x: 2, y: 2, z: -5, w: 1, h: 2, d: 1 }, { u: 2, v: 0, x: -3, y: 2, z: -5, w: 1, h: 2, d: 1 },
      { u: 51, v: 6, x: 5, y: 1, z: -2, w: 1, h: 5, d: 4 }, { u: 39, v: 6, x: -6, y: 1, z: -2, w: 1, h: 5, d: 4 }];
  }
  if (k.dragon) {                           // DragonHeadModel (y flipped to y up, 0.75 scale like the skull renderer)
    var dm = mulN(trM(0, -0.5, 0), ENT_M, scM(0.75, 0.75, 0.75), trM(0, 8, 8));
    var up = function (y, h) { return -y - h; };
    var dcubes = [{ u: 176, v: 44, x: -6, y: up(-1, 5), z: -24, w: 12, h: 5, d: 16 }, { u: 112, v: 30, x: -8, y: up(-8, 16), z: -10, w: 16, h: 16, d: 16 },
      { u: 0, v: 0, x: -5, y: up(-12, 4), z: -4, w: 2, h: 4, d: 6, mirror: true }, { u: 112, v: 0, x: -5, y: up(-3, 2), z: -22, w: 2, h: 2, d: 4, mirror: true },
      { u: 0, v: 0, x: 3, y: up(-12, 4), z: -4, w: 2, h: 4, d: 6 }, { u: 112, v: 0, x: 3, y: up(-3, 2), z: -22, w: 2, h: 2, d: 4 }];
    var res = cubeQuadsPx(tex, tw, th, dcubes, dm);
    return res.concat(cubeQuadsPx(tex, tw, th, [{ u: 176, v: 65, x: -6, y: -8, z: -24, w: 12, h: 4, d: 16 }], dm));
  }
  var out = cubeQuadsPx(tex, tw, th, cubes, M);
  if (k.hat && (kind !== 'player' || !tex.missing)) out = out.concat(cubeQuadsPx(tex, tw, th, [{ u: 32, v: 0, x: -4, y: 0, z: -4, w: 8, h: 8, d: 8, inflate: 0.25 }], M));
  return out;
}
async function chestQuads(textureName) {
  var tex = await getTex('textures/entity/chest/' + A.norm(textureName || 'normal').replace(/^chest\//, '') + '.png');
  var M = mulN(trM(-0.5, -0.5, -0.5), scM(1 / 16, 1 / 16, 1 / 16), trM(8, 0, 8), scM(1, 1, -1));
  // data space for the chest: x/z 0..16 around the block, y up; front (lock) at -z in data space
  var cubes = [
    { u: 0, v: 19, x: -7, y: 0, z: -7, w: 14, h: 10, d: 14 },       // bottom
    { u: 0, v: 0, x: -7, y: 10, z: -7, w: 14, h: 5, d: 14 },        // lid
    { u: 0, v: 0, x: -1, y: 7, z: -8, w: 2, h: 4, d: 1 }            // lock
  ];
  return cubeQuadsPx(tex, 64, 64, cubes, M);
}
async function shulkerQuads(textureName) {
  var tex = await getTex('textures/entity/shulker/' + A.norm(textureName || 'shulker').replace(/^entity\/shulker\//, '') + '.png');
  var M = mulN(trM(-0.5, -0.5, -0.5), scM(1 / 16, 1 / 16, 1 / 16), trM(8, 0, 8), scM(1, 1, -1));
  return cubeQuadsPx(tex, 64, 64, [{ u: 0, v: 28, x: -8, y: 0, z: -8, w: 16, h: 8, d: 16 }, { u: 0, v: 0, x: -8, y: 4, z: -8, w: 16, h: 12, d: 16 }], M);
}
async function bannerQuads(color) {
  var tex = await getTex('textures/entity/banner/banner_base.png'), col = rgb(DYE[A.norm(color || 'white')] !== undefined ? DYE[A.norm(color || 'white')] : 0xFFFFFF);
  var s = 2 / 3 / 16;
  var M = mulN(trM(0, -0.5, 0), scM(s, s, -s), trM(0, 12, 0));
  // y up: bar top at 32 (relative to the pole base), flag hangs from the bar
  var cubes = [{ u: 0, v: 0, x: -10, y: -8, z: -2, w: 20, h: 40, d: 1 }, { u: 0, v: 42, x: -10, y: 30, z: -1, w: 20, h: 2, d: 2 }];
  return cubeQuadsPx(tex, 64, 64, cubes, M, col);
}
async function shieldQuads(patternless) {
  var tex = await getTex('textures/entity/shield/shield_base_nopattern.png');
  if (tex.missing) tex = await getTex('textures/entity/shield/base.png');
  var s = 1 / 16, M = mulN(scM(s, s, -s));
  var cubes = [{ u: 0, v: 0, x: -6, y: -11, z: -2, w: 12, h: 22, d: 1 }, { u: 26, v: 0, x: -1, y: -3, z: -1, w: 2, h: 6, d: 6 }];
  void patternless;
  return cubeQuadsPx(tex, 64, 64, cubes, M);
}
var ARMOR = { leather: 'leather', chainmail: 'chainmail', iron: 'iron', golden: 'gold', diamond: 'diamond', netherite: 'netherite', copper: 'copper', turtle: 'turtle_scute' };
async function helmetQuads(id, dyeColor) {
  var m = /^(leather|chainmail|iron|golden|diamond|netherite|copper|turtle)_helmet$/.exec(id); if (!m) return null;
  var file = 'textures/entity/equipment/humanoid/' + ARMOR[m[1]] + '.png', tex = await getTex(file);
  if (tex.missing) return null;
  var M = mulN(trM(0, -0.5, 0), ENT_M), cubes = [{ u: 0, v: 0, x: -4, y: 0, z: -4, w: 8, h: 8, d: 8, inflate: 1 }];
  var col = m[1] === 'leather' ? rgb(dyeColor === undefined ? TINT.leather : dyeColor) : [1, 1, 1];
  var out = cubeQuadsPx(tex, tex.w, tex.h, cubes, M, col);
  if (m[1] === 'leather') {
    var ov = await getTex('textures/entity/equipment/humanoid/leather_overlay.png');
    if (!ov.missing) out = out.concat(cubeQuadsPx(ov, ov.w, ov.h, cubes, M, [1, 1, 1]));
  }
  return out;
}
function plainSprite(tex, col) {
  var h = 0.5;
  var P = [[-h, h, 0.03125], [-h, -h, 0.03125], [h, -h, 0.03125], [h, h, 0.03125]], UV = [[0, 0], [0, 1], [1, 1], [1, 0]];
  var Pb = [[h, h, -0.03125], [h, -h, -0.03125], [-h, -h, -0.03125], [-h, h, -0.03125]];
  return [Q(tex, P, UV, col || [1, 1, 1], [0, 0, 1]), Q(tex, Pb, UV, col || [1, 1, 1], [0, 0, -1])];
}
async function specialQuads(spec, id, ctx) {
  var t = A.norm(spec.type || '');
  switch (t) {
    case 'chest': case 'trapped_chest': case 'ender_chest': case 'copper_chest':
      return chestQuads(spec.texture || (t === 'ender_chest' ? 'ender' : t === 'trapped_chest' ? 'trapped' : 'normal'));
    case 'shulker_box': return shulkerQuads(spec.texture);
    case 'banner': return bannerQuads(spec.color);
    case 'shield': return shieldQuads();
    case 'player_head': return skullQuads('player', ctx.skin);
    case 'head': return skullQuads(A.norm(spec.kind || 'zombie'), null);
    default: return null;
  }
}

/* ------------------------------------------------------------------ item mesh */
async function buildItem(id, opts) {
  opts = opts || {};
  var context = opts.context || 'gui';
  id = A.norm(String(id || '')).toLowerCase().replace(/[^a-z0-9_/.-]/g, '');
  if (!id) return null;
  var ctx = { display: context, time: MC3D.date || new Date(), skin: opts.skin || null };
  var mb = new MB(), info = { guiLight: null, flat: false, id: id };
  // armor worn on the head renders as the equipment model
  if (context === 'head') {
    var armor = await helmetQuads(id, opts.dye);
    if (armor) { bakeInto(mb, armor, m4()); return finishItem(mb, info, 'world'); }
  }
  var units = await itemUnits(id, ctx);
  if (!units.length) return null;
  var any = false, headPre = context === 'head' ? scM(0.625, 0.625, 0.625) : m4();
  for (var i = 0; i < units.length; i++) {
    var u = units[i], quads = null, disp = null, xf = u.xf || m4();
    if (u.kind === 'model') {
      var model = await loadModel(u.model);
      if (!model) continue;
      if (!info.guiLight) info.guiLight = model.guiLight;
      disp = displayM(model.display[context]);
      if (model.builtin === 'generated' || (!model.elements && model.textures.layer0 !== undefined)) quads = await bakeGenerated(model, u.tints);
      else if (model.elements) quads = await bakeElements(model, u.tints);
      else {
        var rp = resolveRef(model.textures, model.textures.layer0 || model.textures.particle);
        var tex = await getTex(rp ? texPath(rp) : 'textures/item/' + id + '.png');
        if (tex.missing) tex = await getTex('textures/item/' + id + '.png');
        quads = plainSprite(tex);
        info.flat = true;
      }
      bakeInto(mb, quads, mulN(headPre, disp, xf));
      any = true;
    } else {
      var base = u.base ? await loadModel(u.base) : null;
      if (base && !info.guiLight) info.guiLight = base.guiLight;
      disp = displayM(base ? base.display[context] : null);
      var sq = await specialQuads(u.spec, id, ctx);
      if (sq) { var skull = /^(player_head|head)$/.test(A.norm(u.spec.type || '')); bakeInto(mb, sq, mulN(skull && context === 'head' ? scM(1.1875, 1.1875, 1.1875) : headPre, disp)); any = true; continue; }
      if (base) {
        var bq = base.elements ? await bakeElements(base, []) : (base.builtin === 'generated' ? await bakeGenerated(base, []) : null);
        if (!bq) {
          var t2 = await getTex('textures/item/' + id + '.png');
          if (t2.missing) t2 = await getTex('textures/block/' + id + '.png');
          bq = plainSprite(t2); info.flat = true;
        }
        bakeInto(mb, bq, mulN(headPre, disp)); any = true;
      }
    }
  }
  if (!any || !mb.n) return null;
  return finishItem(mb, info, context === 'gui' ? (info.guiLight === 'front' ? 'flat' : 'gui') : 'world');
}
function finishItem(mb, info, light) { mb.finish(); mb.light = light; mb.info = info; return mb; }

/* entity mesh from MCMobs geometry */
async function buildEntity(id) {
  var mobs = window.MCMobs, model = mobs && mobs.get ? mobs.get(String(id || '').toLowerCase()) : null;
  if (!model) return null;
  var base = await getTex(texPath(model.texture)), texW = model.texW || 64, texH = model.texH || 32;
  var layers = [];
  for (var i = 0; model.layers && i < model.layers.length; i++) if (model.layers[i].texture) layers.push({ tex: await getTex(texPath(model.layers[i].texture)), L: model.layers[i] });
  var mb = new MB(), s = (model.scale || 1), yo = (model.yOffset || 0) * 16;
  var pass = function (tex, parts, tw, th) {
    var quads = [], ctx = { texW: tw, texH: th, texFor: function () { return tex; }, col: [1, 1, 1] };
    (parts || []).forEach(function (p) { partQuads(p, mulN(trM(0, yo, 0), scM(s, s, s)), ctx, quads); });
    bakeInto(mb, quads, ENT_M);
  };
  pass(base, model.parts, texW, texH);
  layers.forEach(function (l) { pass(l.tex, l.L.parts || model.parts, l.L.texW || texW, l.L.texH || texH); });
  if (!mb.n) return null;
  mb.finish(); mb.light = 'world'; mb.info = { entity: model };
  return mb;
}

/* ------------------------------------------------------------------ GL renderer (one shared context, copied to the views) */
var VS = 'attribute vec3 aPos;attribute vec2 aUV;attribute vec3 aCol;attribute vec3 aNrm;' +
  'uniform mat4 uMVP;uniform mat3 uNrm;uniform vec3 uL0;uniform vec3 uL1;uniform float uFlat;' +
  'varying vec2 vUV;varying vec3 vCol;' +
  'void main(){vec3 n=normalize(uNrm*aNrm);float l=min(1.0,(max(0.0,dot(uL0,n))+max(0.0,dot(uL1,n)))*0.6+0.4);l=mix(l,1.0,uFlat);vCol=aCol*l;vUV=aUV;gl_Position=uMVP*vec4(aPos,1.0);}';
var FS = 'precision mediump float;uniform sampler2D uTex;uniform vec2 uUVS;uniform vec2 uUVO;uniform float uMode;uniform float uTime;varying vec2 vUV;varying vec3 vCol;' +
  'void main(){' +
  ' if(uMode>0.5){vec2 g=vUV*8.0;float a=0.1745;g=vec2(g.x*cos(a)-g.y*sin(a),g.x*sin(a)+g.y*cos(a));g+=vec2(uTime*0.0004,uTime*0.0007);vec4 c=texture2D(uTex,g);gl_FragColor=vec4(c.rgb*0.75,1.0);return;}' +
  ' vec4 c=texture2D(uTex,vUV*uUVS+uUVO);if(c.a<0.1)discard;gl_FragColor=vec4(c.rgb*vCol,c.a);}';
var GL = null, glFailed = false, glCanvas = null;
function initGL() {
  if (GL || glFailed || MC3D.forceSoftware) return GL;
  try {
    glCanvas = document.createElement('canvas'); glCanvas.width = 256; glCanvas.height = 256;
    var gl = glCanvas.getContext('webgl', { alpha: true, premultipliedAlpha: false, antialias: false, preserveDrawingBuffer: true, depth: true });
    if (!gl) { glFailed = true; return null; }
    var mk = function (type, src) { var s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s)); return s; };
    var pr = gl.createProgram(); gl.attachShader(pr, mk(gl.VERTEX_SHADER, VS)); gl.attachShader(pr, mk(gl.FRAGMENT_SHADER, FS)); gl.linkProgram(pr);
    if (!gl.getProgramParameter(pr, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(pr));
    GL = { gl: gl, pr: pr, loc: {}, u: {} };
    ['aPos', 'aUV', 'aCol', 'aNrm'].forEach(function (a) { GL.loc[a] = gl.getAttribLocation(pr, a); });
    ['uMVP', 'uNrm', 'uL0', 'uL1', 'uFlat', 'uTex', 'uUVS', 'uUVO', 'uMode', 'uTime'].forEach(function (n) { GL.u[n] = gl.getUniformLocation(pr, n); });
    glCanvas.addEventListener('webglcontextlost', function (e) { e.preventDefault(); GL = null; texCache.forEach(function (p) { p.then(function (t) { t.gl = null; t.glCtx = null; }); }); views.forEach(function (v) { v.bufs = null; }); });
    glCanvas.addEventListener('webglcontextrestored', function () { initGL(); views.forEach(function (v) { v.dirty = true; }); });
  } catch (e) { glFailed = true; GL = null; }
  return GL;
}
function glTexture(t) {
  var gl = GL.gl;
  if (t.gl && t.glCtx === gl) return t.gl;
  var tx = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tx);
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, t.bmp);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  var pot = (t.w & (t.w - 1)) === 0 && (t.h & (t.h - 1)) === 0;
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, t.wrap && pot ? gl.REPEAT : gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, t.wrap && pot ? gl.REPEAT : gl.CLAMP_TO_EDGE);
  t.gl = tx; t.glCtx = gl; return tx;
}
function uploadMesh(v) {
  var gl = GL.gl;
  v.bufs = v.mesh.groups.map(function (g) {
    var b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, g.data, gl.STATIC_DRAW); return b;
  });
  v.bufCtx = gl;
}
function freeBufs(v) {
  if (v.bufs && GL && v.bufCtx === GL.gl) v.bufs.forEach(function (b) { GL.gl.deleteBuffer(b); });
  v.bufs = null;
}
function mat3(m) { return new Float32Array([m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]]); }
var LA = norm3([0.2, 1.0, -0.7]), LB = norm3([-0.2, 1.0, 0.7]);
function ortho(w, h, d) { var m = m4(); m[0] = 1 / w; m[5] = 1 / h; m[10] = -1 / d; return m; }

var glintTex = null;
function drawGL(v, W, H, now) {
  var G = GL, gl = G.gl, mesh = v.mesh;
  if (glCanvas.width < W || glCanvas.height < H) { glCanvas.width = Math.max(glCanvas.width, W); glCanvas.height = Math.max(glCanvas.height, H); }
  if (!v.bufs || v.bufCtx !== gl) { freeBufs(v); uploadMesh(v); }
  gl.viewport(0, 0, W, H); gl.scissor(0, 0, W, H); gl.enable(gl.SCISSOR_TEST);
  gl.clearColor(0, 0, 0, 0); gl.clearDepth(1); gl.disable(gl.BLEND); gl.depthMask(true); gl.enable(gl.DEPTH_TEST); gl.depthFunc(gl.LEQUAL);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.useProgram(G.pr);
  var P = v.proj, V = v.viewM, M = v.modelM, mv = mul(V, M), mvp = mul(P, mv);
  gl.uniformMatrix4fv(G.u.uMVP, false, mvp);
  var nm = mv;
  gl.uniformMatrix3fv(G.u.uNrm, false, mat3(nm));
  var l0 = LA, l1 = LB;
  if (mesh.light === 'world') { l0 = norm3(xn(V, LA[0], LA[1], LA[2])); l1 = norm3(xn(V, LB[0], LB[1], LB[2])); }
  gl.uniform3fv(G.u.uL0, l0); gl.uniform3fv(G.u.uL1, l1);
  gl.uniform1f(G.u.uFlat, mesh.light === 'flat' ? 1 : 0); gl.uniform1f(G.u.uMode, 0); gl.uniform1f(G.u.uTime, now);
  gl.enable(gl.CULL_FACE); gl.cullFace(gl.BACK); gl.frontFace(gl.CCW);
  gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  gl.activeTexture(gl.TEXTURE0); gl.uniform1i(G.u.uTex, 0);
  var stride = 44, bindAttrs = function () {
    gl.enableVertexAttribArray(G.loc.aPos); gl.vertexAttribPointer(G.loc.aPos, 3, gl.FLOAT, false, stride, 0);
    gl.enableVertexAttribArray(G.loc.aUV); gl.vertexAttribPointer(G.loc.aUV, 2, gl.FLOAT, false, stride, 12);
    gl.enableVertexAttribArray(G.loc.aCol); gl.vertexAttribPointer(G.loc.aCol, 3, gl.FLOAT, false, stride, 20);
    gl.enableVertexAttribArray(G.loc.aNrm); gl.vertexAttribPointer(G.loc.aNrm, 3, gl.FLOAT, false, stride, 32);
  };
  mesh.groups.forEach(function (g, i) {
    var t = g.tex, f = t.frameAt(now);
    gl.bindTexture(gl.TEXTURE_2D, glTexture(t));
    gl.uniform2f(G.u.uUVS, t.fw / t.w, t.fh / t.h); gl.uniform2f(G.u.uUVO, 0, f * t.fh / t.h);
    gl.bindBuffer(gl.ARRAY_BUFFER, v.bufs[i]); bindAttrs();
    gl.drawArrays(gl.TRIANGLES, 0, g.count);
  });
  if (v.glint && glintTex && !glintTex.missing) {
    gl.depthFunc(gl.EQUAL); gl.depthMask(false); gl.blendFunc(gl.SRC_COLOR, gl.ONE); gl.uniform1f(G.u.uMode, 1);
    glintTex.wrap = true; if (glintTex.gl && glintTex.glCtx === gl && !glintTex._wrapSet) { freeTex(glintTex); } glintTex._wrapSet = true;
    gl.bindTexture(gl.TEXTURE_2D, glTexture(glintTex));
    mesh.groups.forEach(function (g, i) { gl.bindBuffer(gl.ARRAY_BUFFER, v.bufs[i]); bindAttrs(); gl.drawArrays(gl.TRIANGLES, 0, g.count); });
  }
  return glCanvas;
}

/* ------------------------------------------------------------------ software fallback */
function drawSoft(v, W, H, now) {
  var c = v.soft || (v.soft = document.createElement('canvas'));
  c.width = W; c.height = H;
  var x = c.getContext('2d'), img = x.createImageData(W, H), data = img.data, zb = new Float32Array(W * H).fill(1e9);
  var mv = mul(v.viewM, v.modelM), mvp = mul(v.proj, mv), mesh = v.mesh;
  var l0 = LA, l1 = LB;
  if (mesh.light === 'world') { l0 = norm3(xn(v.viewM, LA[0], LA[1], LA[2])); l1 = norm3(xn(v.viewM, LB[0], LB[1], LB[2])); }
  mesh.groups.forEach(function (g) {
    var t = g.tex, px = t.pixels(), fr = t.frameAt(now), d = g.data, n = g.count, sx = [0, 0, 0], sy = [0, 0, 0], sz = [0, 0, 0], uu = [0, 0, 0], vv = [0, 0, 0], cc = [[0, 0, 0], [0, 0, 0], [0, 0, 0]];
    for (var i = 0; i + 2 < n; i += 3) {
      for (var k = 0; k < 3; k++) {
        var o = (i + k) * 11, p = xp(mvp, d[o], d[o + 1], d[o + 2]);
        sx[k] = (p[0] * 0.5 + 0.5) * W; sy[k] = (1 - (p[1] * 0.5 + 0.5)) * H; sz[k] = p[2];
        uu[k] = d[o + 3]; vv[k] = d[o + 4];
        var nn = norm3(xn(mv, d[o + 8], d[o + 9], d[o + 10]));
        var l = Math.min(1, (Math.max(0, nn[0] * l0[0] + nn[1] * l0[1] + nn[2] * l0[2]) + Math.max(0, nn[0] * l1[0] + nn[1] * l1[1] + nn[2] * l1[2])) * 0.6 + 0.4);
        if (mesh.light === 'flat') l = 1;
        cc[k][0] = d[o + 5] * l; cc[k][1] = d[o + 6] * l; cc[k][2] = d[o + 7] * l;
      }
      var minx = Math.max(0, Math.floor(Math.min(sx[0], sx[1], sx[2]))), maxx = Math.min(W - 1, Math.ceil(Math.max(sx[0], sx[1], sx[2])));
      var miny = Math.max(0, Math.floor(Math.min(sy[0], sy[1], sy[2]))), maxy = Math.min(H - 1, Math.ceil(Math.max(sy[0], sy[1], sy[2])));
      var den = (sy[1] - sy[2]) * (sx[0] - sx[2]) + (sx[2] - sx[1]) * (sy[0] - sy[2]);
      if (Math.abs(den) < 1e-9) continue;
      for (var yy = miny; yy <= maxy; yy++) for (var xx = minx; xx <= maxx; xx++) {
        var qx = xx + 0.5, qy = yy + 0.5;
        var a = ((sy[1] - sy[2]) * (qx - sx[2]) + (sx[2] - sx[1]) * (qy - sy[2])) / den, b = ((sy[2] - sy[0]) * (qx - sx[2]) + (sx[0] - sx[2]) * (qy - sy[2])) / den, cw = 1 - a - b;
        if (a < -1e-4 || b < -1e-4 || cw < -1e-4) continue;
        if (den > 0) continue;                                           // back face (front faces have den < 0 with screen y pointing down)
        var z = a * sz[0] + b * sz[1] + cw * sz[2], zi = yy * W + xx;
        if (z > zb[zi] + 1e-6) continue;
        var u = a * uu[0] + b * uu[1] + cw * uu[2], vq = a * vv[0] + b * vv[1] + cw * vv[2];
        var tx = Math.min(t.fw - 1, Math.max(0, Math.floor(u * t.fw))), ty = Math.min(t.fh - 1, Math.max(0, Math.floor(vq * t.fh))) + fr * t.fh;
        var ti = (ty * t.w + tx) * 4;
        if (px.data[ti + 3] < 26) continue;
        zb[zi] = z;
        var di = zi * 4;
        data[di] = px.data[ti] * (a * cc[0][0] + b * cc[1][0] + cw * cc[2][0]); data[di + 1] = px.data[ti + 1] * (a * cc[0][1] + b * cc[1][1] + cw * cc[2][1]);
        data[di + 2] = px.data[ti + 2] * (a * cc[0][2] + b * cc[1][2] + cw * cc[2][2]); data[di + 3] = px.data[ti + 3];
      }
    }
  });
  x.putImageData(img, 0, 0);
  return c;
}

/* ------------------------------------------------------------------ views */
var views = new Set(), rafId = 0, T0 = performance.now();
function MC3D() {}
function ticks(now) { return (now - T0) / 50; }
function layout(v, W, H) {
  var o = v.opts, cam = v.cam, b = v.bounds;
  var ang = o.spin ? ticks(v.now) / 20 / D2R : 0, bob = o.bob ? Math.sin(ticks(v.now) / 10) * 0.1 + 0.1 : 0;
  v.modelM = mulN(trM(0, bob, 0), ryM(ang), v.baseM);
  var asp = W / H, zoom = cam.zoom || 1, half, cx = 0, cy = 0, cz = 0, rot = mul(rxM(cam.pitch || 0), ryM(cam.yaw || 0));
  var mid = [(b.max[0] + b.min[0]) / 2, (b.max[1] + b.min[1]) / 2, (b.max[2] + b.min[2]) / 2];
  var offX = 0, offY = 0;
  if (o.fixedFrame) {                      // same size for every item (inventory slot, dropped item, worn on a head)
    half = o.fixedFrame; if (o.fixedFrame !== 0.5 || o.centre) cy = mid[1];
  } else if (o.interactive) {              // stable sphere around the model so orbiting never changes the size
    var R = 0;
    for (var i = 0; i < 8; i++) { var dx = (i & 1 ? b.max[0] : b.min[0]) - mid[0], dy = (i & 2 ? b.max[1] : b.min[1]) - mid[1], dz = (i & 4 ? b.max[2] : b.min[2]) - mid[2]; R = Math.max(R, Math.sqrt(dx * dx + dy * dy + dz * dz)); }
    half = Math.max(R, R / asp) * 1.06; cx = mid[0]; cy = mid[1]; cz = mid[2];
  } else {                                 // tight fit of the bounding box as seen from the camera
    var mn = [1e9, 1e9], mx = [-1e9, -1e9];
    for (var j = 0; j < 8; j++) {
      var p = xp(rot, (j & 1 ? b.max[0] : b.min[0]) - mid[0], (j & 2 ? b.max[1] : b.min[1]) - mid[1], (j & 4 ? b.max[2] : b.min[2]) - mid[2]);
      mn[0] = Math.min(mn[0], p[0]); mx[0] = Math.max(mx[0], p[0]); mn[1] = Math.min(mn[1], p[1]); mx[1] = Math.max(mx[1], p[1]);
    }
    half = Math.max((mx[0] - mn[0]) / 2 / asp, (mx[1] - mn[1]) / 2, 0.0001) * 1.08; cx = mid[0]; cy = mid[1]; cz = mid[2];
    offX = (mx[0] + mn[0]) / 2; offY = (mx[1] + mn[1]) / 2; cx = cy = cz = 0; offX = -offX; offY = -offY;
    v.viewM = mulN(trM(offX, offY, 0), rot, trM(-mid[0], -mid[1], -mid[2]));
  }
  var halfH = half / zoom, halfW = halfH * asp, depth = (v.radAll + 4) * 2;
  v.proj = ortho(halfW, halfH, depth);
  if (o.fixedFrame || o.interactive) v.viewM = mulN(rot, trM(-cx, -cy, -cz));
}
function analyse(v) {
  var m = v.mesh, M = v.baseM, mn = [1e9, 1e9, 1e9], mx = [-1e9, -1e9, -1e9], rxz = 0, rall = 0;
  m.groups.forEach(function (g) {
    for (var i = 0; i < g.count; i++) {
      var o = i * 11, p = xp(M, g.data[o], g.data[o + 1], g.data[o + 2]);
      for (var a = 0; a < 3; a++) { if (p[a] < mn[a]) mn[a] = p[a]; if (p[a] > mx[a]) mx[a] = p[a]; }
      rxz = Math.max(rxz, Math.sqrt(p[0] * p[0] + p[2] * p[2])); rall = Math.max(rall, Math.sqrt(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]));
    }
  });
  v.bounds = { min: mn, max: mx }; v.radXZ = rxz; v.radAll = rall;
}
function renderView(v, now) {
  if (!v.mesh || !v.canvas.isConnected && !v.offscreen) return;
  var dpr = Math.min(2, window.devicePixelRatio || 1);
  var W = Math.max(8, Math.round(v.w * dpr)), H = Math.max(8, Math.round(v.h * dpr));
  if (v.canvas.width !== W || v.canvas.height !== H) { v.canvas.width = W; v.canvas.height = H; }
  v.now = now; layout(v, W, H);
  var src = null;
  if (initGL()) {
    try { src = drawGL(v, W, H, now); } catch (e) { glFailed = true; GL = null; src = null; }
  }
  var x = v.ctx;
  x.clearRect(0, 0, W, H);
  if (src) x.drawImage(src, 0, src.height - H, W, H, 0, 0, W, H);
  else x.drawImage(drawSoft(v, W, H, now), 0, 0);
  v.dirty = false;
}
function isLive(v) {
  if (!v.mesh) return false;
  if (v.opts.spin || v.glint || v.pointer) return true;
  for (var i = 0; i < v.mesh.groups.length; i++) if (v.mesh.groups[i].tex.anim) return true;
  return false;
}
function loop(now) {
  rafId = 0; var any = false;
  views.forEach(function (v) {
    if (!v.canvas.isConnected) return;
    if (v.paused && !v.dirty) return;
    if (!isLive(v) && !v.dirty) return;
    if (document.hidden) return;
    var r = v.canvas.getBoundingClientRect();
    if (r.bottom < -50 || r.top > innerHeight + 50) { return; }
    renderView(v, now); any = true;
  });
  void any;
  schedule();
}
function schedule() { if (!rafId && views.size) rafId = requestAnimationFrame(loop); }

function View(canvas, options) {
  this.canvas = canvas; this.ctx = canvas.getContext('2d');
  this.opts = Object.assign({ spin: false, bob: false, interactive: false, width: canvas.clientWidth || 64, height: canvas.clientHeight || 64 }, options || {});
  this.w = this.opts.width; this.h = this.opts.height;
  this.cam = { yaw: this.opts.yaw || 0, pitch: this.opts.pitch || 0, zoom: 1 };
  this.mesh = null; this.baseM = m4(); this.token = 0; this.dirty = false; this.paused = false; this.glint = false; this.pointer = false;
  this.state = 'empty'; this.last = null; this.now = performance.now();
  views.add(this); schedule();
  if (this.opts.interactive) bindOrbit(this);
}
function bindOrbit(v) {
  var c = v.canvas, down = null;
  c.style.touchAction = 'none'; c.style.cursor = 'grab';
  c.addEventListener('pointerdown', function (e) { down = { x: e.clientX, y: e.clientY, yaw: v.cam.yaw, pitch: v.cam.pitch }; v.pointer = true; try { c.setPointerCapture(e.pointerId); } catch (x) { /* ignore */ } c.style.cursor = 'grabbing'; });
  c.addEventListener('pointermove', function (e) { if (!down) return; v.cam.yaw = down.yaw + (e.clientX - down.x) * 0.6; v.cam.pitch = Math.max(-89, Math.min(89, down.pitch + (e.clientY - down.y) * 0.6)); v.dirty = true; });
  var end = function () { down = null; v.pointer = false; c.style.cursor = 'grab'; };
  c.addEventListener('pointerup', end); c.addEventListener('pointercancel', end);
  c.addEventListener('wheel', function (e) { e.preventDefault(); v.cam.zoom = Math.max(0.5, Math.min(6, v.cam.zoom * Math.exp(-e.deltaY * 0.0015))); v.dirty = true; }, { passive: false });
  c.addEventListener('keydown', function (e) {
    var k = e.key, st = 8;
    if (k === 'ArrowLeft') v.cam.yaw -= st; else if (k === 'ArrowRight') v.cam.yaw += st; else if (k === 'ArrowUp') v.cam.pitch = Math.max(-89, v.cam.pitch - st); else if (k === 'ArrowDown') v.cam.pitch = Math.min(89, v.cam.pitch + st);
    else if (k === '+' || k === '=') v.cam.zoom = Math.min(6, v.cam.zoom * 1.2); else if (k === '-') v.cam.zoom = Math.max(0.5, v.cam.zoom / 1.2); else return;
    e.preventDefault(); v.dirty = true;
  });
}
View.prototype._set = async function (builder, spec, baseM) {
  var tok = ++this.token, self = this;
  this.last = { b: builder, s: spec, m: baseM };
  var mesh = null;
  try { mesh = await builder(); } catch (e) { mesh = null; }
  if (tok !== this.token) return false;
  freeBufs(this);
  this.mesh = mesh;
  if (!mesh) { this.state = 'missing'; this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height); return false; }
  this.baseM = baseM || m4(); analyse(this); this.state = 'ready'; this.dirty = true;
  if (!glintTex && this.glint) loadGlint();
  schedule(); void self;
  return true;
};
function loadGlint() { if (glintTex === null) { glintTex = false; getTex('textures/misc/enchanted_glint_item.png').then(function (t) { glintTex = t; views.forEach(function (v) { v.dirty = true; }); }); } }
/* spec: {id|material, context:'gui'|'ground'|'head'|'fixed', enchanted:bool, skin:'name'|base64, spin, bob} */
View.prototype.setItem = function (spec) {
  spec = spec || {};
  var context = spec.context || 'ground', id = String(spec.id || spec.material || '').toLowerCase();
  this.glint = !!spec.enchanted; if (this.glint) loadGlint();
  if (spec.spin !== undefined) this.opts.spin = !!spec.spin;
  if (spec.bob !== undefined) this.opts.bob = !!spec.bob;
  if (spec.fixedFrame !== undefined) this.opts.fixedFrame = spec.fixedFrame; else this.opts.fixedFrame = context === 'gui' ? 0.5 : context === 'ground' ? 0.3 : context === 'head' ? 0.42 : 0;
  var wantSkin = /^player_head$|^player_wall_head$/.test(id);
  return this._set(async function () {
    var skin = null;
    if (wantSkin && spec.skin) skin = await A.skin(spec.skin);
    return buildItem(id, { context: context, skin: skin, dye: spec.dye });
  }, spec, m4());
};
View.prototype.setBlock = function (id, o) { return this.setItem(Object.assign({ id: id, context: 'gui' }, o || {})); };
View.prototype.setHead = function (spec) { spec = Object.assign({}, spec || {}); spec.context = 'head'; return this.setItem(spec); };
View.prototype.setEntity = function (id, options) {
  options = options || {};
  var self = this; this.glint = false; this.opts.spin = !!options.spin; this.opts.fixedFrame = 0;
  return this._set(function () { return buildEntity(id); }, { entity: id }, m4()).then(function (ok) { if (ok) self.cam.yaw = options.yaw === undefined ? self.cam.yaw : options.yaw; return ok; });
};
View.prototype.setCamera = function (c) { if (c) { if (c.yaw !== undefined) this.cam.yaw = c.yaw; if (c.pitch !== undefined) this.cam.pitch = c.pitch; if (c.zoom !== undefined) this.cam.zoom = c.zoom; } this.dirty = true; schedule(); };
View.prototype.resize = function (w, h) { this.w = w; this.h = h; this.dirty = true; schedule(); };
View.prototype.render = function (t) { renderView(this, t === undefined ? performance.now() : t); };
View.prototype.pause = function (p) { this.paused = !!p; };
View.prototype.reload = function () { if (this.last) { var l = this.last; this._set(l.b, l.s, l.m); } };
View.prototype.dispose = function () { views.delete(this); this.token++; freeBufs(this); this.mesh = null; };

MC3D.view = function (canvas, options) { return new View(canvas, options); };
MC3D.forceSoftware = false;
MC3D.date = null;
MC3D.hasWebGL = function () { return !!initGL(); };
/* a canvas that fills in once the asset is rendered: kind 'item'|'block'|'head'|'entity' */
MC3D.thumb = function (kind, spec, size) {
  var c = document.createElement('canvas'); c.width = c.height = size || 40; c.style.width = c.style.height = (size || 40) + 'px';
  var v = new View(c, { width: size || 40, height: size || 40 });
  v.thumb = true;
  var done = function (ok) { c.dataset.state = ok ? 'ready' : 'missing'; if (ok) { v.render(); v.paused = true; } };
  var pr = kind === 'entity' ? v.setEntity(spec.id || spec, { yaw: 25 }) : v.setItem(Object.assign({ context: 'gui' }, typeof spec === 'string' ? { id: spec } : spec, kind === 'head' ? { context: 'head' } : {}));
  c.mcDone = pr.then(function (ok) { done(ok); return ok; });
  c.mcView = v;
  return c;
};
MC3D.stats = function () { return { views: views.size, textures: texCache.size, webgl: !!GL, software: glFailed }; };
MC3D.evalItem = function (id, ctx) { return itemUnits(String(id).toLowerCase(), Object.assign({ display: 'gui' }, ctx || {})); };
MC3D.loadModel = loadModel;
MC3D._t = { mul: mul, rxM: rxM, ryM: ryM, displayM: displayM, defaultUV: defaultUV, uvCorners: uvCorners, faceCorners: faceCorners, elementRotation: elementRotation };

A.onchange(function (s) {
  if (s.state === 'ready') {
    texCache.forEach(function (p) { p.then(function (t) { freeTex(t); }); }); texCache.clear(); modelCache.clear(); colormaps = {};
    views.forEach(function (v) { v.reload(); });
  }
});
window.MC3D = MC3D;
})();
