/* Hologram editor. Vanilla JS, no external requests. Talks to ./api/ (see docs/EDITOR-API.md). */
(function () {
'use strict';

/* ===================== utilities ===================== */
const $ = (s, r) => (r || document).querySelector(s);
const $$ = (s, r) => Array.from((r || document).querySelectorAll(s));
const NS = 'http://www.w3.org/2000/svg';
const CLICKS = ['LEFT', 'RIGHT', 'SHIFT_LEFT', 'SHIFT_RIGHT'];

function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  if (attrs) {
    for (const k of Object.keys(attrs)) {
      const v = attrs[k];
      if (v === undefined || v === null || v === false) continue;
      if (k === 'class') el.className = v;
      else if (k === 'style') { if (typeof v === 'string') el.style.cssText = v; else Object.assign(el.style, v); }
      else if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
      else if (k === 'value' || k === 'checked' || k === 'disabled' || k === 'selected' || k === 'readOnly' || k === 'draggable') el[k] = v;
      else if (v === true) el.setAttribute(k, '');
      else el.setAttribute(k, String(v));
    }
  }
  addKids(el, kids);
  return el;
}
function addKids(el, kids) {
  for (const k of kids) {
    if (k === null || k === undefined || k === false) continue;
    if (Array.isArray(k)) addKids(el, k);
    else if (k instanceof Node) el.appendChild(k);
    else el.appendChild(document.createTextNode(String(k)));
  }
}
function clear(el) { while (el.firstChild) el.removeChild(el.firstChild); return el; }
function svgEl(tag, attrs, ...kids) {
  const el = document.createElementNS(NS, tag);
  for (const k of Object.keys(attrs || {})) el.setAttribute(k, String(attrs[k]));
  for (const c of kids) if (c) el.appendChild(c);
  return el;
}
const ICONS = {
  plus: ['M12 5v14', 'M5 12h14'], x: ['M6 6l12 12', 'M18 6L6 18'], search: ['M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14z', 'M21 21l-4.3-4.3'],
  undo: ['M9 14L4 9l5-5', 'M4 9h10a6 6 0 0 1 0 12h-3'], redo: ['M15 14l5-5-5-5', 'M20 9H10a6 6 0 0 0 0 12h3'],
  sun: ['M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z', 'M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4'],
  moon: ['M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z'], help: ['M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z', 'M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1 .9-1 1.7', 'M12 17h.01'],
  check: ['M5 12l5 5L20 7'], chev: ['M6 9l6 6 6-6'], more: ['M5 12h.01M12 12h.01M19 12h.01'],
  trash: ['M4 7h16', 'M9 7V4h6v3', 'M6 7l1 13h10l1-13'], copy: ['M9 9h11v11H9z', 'M5 15V4h11'],
  edit: ['M4 20h4L19 9l-4-4L4 16z'], grip: ['M9 6h.01M9 12h.01M9 18h.01M15 6h.01M15 12h.01M15 18h.01'],
  up: ['M12 19V5', 'M5 12l7-7 7 7'], down: ['M12 5v14', 'M19 12l-7 7-7-7'], left: ['M19 12H5', 'M12 5l-7 7 7 7'], right: ['M5 12h14', 'M12 5l7 7-7 7'],
  text: ['M5 6V4h14v2', 'M12 4v16', 'M9 20h6'], image: ['M4 4h16v16H4z', 'M4 16l5-5 4 4 3-3 4 4', 'M9 8h.01'],
  head: ['M5 5h14v14H5z', 'M9 10h.01M15 10h.01', 'M9 15h6'], mob: ['M6 4h12v8H6z', 'M8 12v8M16 12v8M10 8h.01M14 8h.01'],
  eye: ['M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z', 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z'],
  pin: ['M12 21s7-6 7-12a7 7 0 1 0-14 0c0 6 7 12 7 12z', 'M12 7a2 2 0 1 0 0 4 2 2 0 0 0 0-4z'],
  tp: ['M12 2v6M12 16v6M2 12h6M16 12h6', 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z'],
  download: ['M12 4v12', 'M7 11l5 5 5-5', 'M4 20h16'], upload: ['M12 16V4', 'M7 9l5-5 5 5', 'M4 20h16'],
  lock: ['M6 11h12v10H6z', 'M8 11V7a4 4 0 0 1 8 0v4'], page: ['M6 3h9l4 4v14H6z', 'M15 3v4h4'],
  warn: ['M12 3l10 18H2z', 'M12 10v5M12 18h.01'], list: ['M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01'],
  palette: ['M12 3a9 9 0 0 0 0 18c1.5 0 2-1 1.5-2s0-2 1.5-2h2a4 4 0 0 0 4-4c0-5-4-10-9-10z', 'M7.5 11h.01M10 7h.01M15 7h.01'],
  grad: ['M3 5h18v14H3z', 'M3 12h18'], wave: ['M2 12c2-6 4-6 6 0s4 6 6 0 4-6 6 0'], bolt: ['M13 2L4 14h7l-1 8 9-12h-7z'],
  bracket: ['M9 4H6v16h3', 'M15 4h3v16h-3'], user: ['M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8z', 'M4 21a8 8 0 0 1 16 0'],
  folder: ['M3 6h6l2 2h10v11H3z'], toggle: ['M3 8h18v8H3z', 'M8 12h.01'], layers: ['M12 3l9 5-9 5-9-5z', 'M3 13l9 5 9-5'],
  pause: ['M9 5v14', 'M15 5v14'], play: ['M8 5l11 7-11 7z'], monitor: ['M3 5h18v12H3z', 'M8 21h8', 'M12 17v4'], menu: ['M4 7h16', 'M4 12h16', 'M4 17h16'],
  moved: ['M7 17L17 7', 'M8 7h9v9']
};
function icon(name, size) {
  const s = svgEl('svg', { viewBox: '0 0 24 24', class: 'ic', 'aria-hidden': 'true' });
  for (const d of (ICONS[name] || [])) s.appendChild(svgEl('path', { d }));
  if (size) { s.style.width = size / 16 + 'rem'; s.style.height = size / 16 + 'rem'; }
  if (name === 'more' || name === 'grip') s.style.strokeWidth = '2.6';
  return s;
}
const clone = o => JSON.parse(JSON.stringify(o));
function stable(o) {
  if (Array.isArray(o)) return '[' + o.map(stable).join(',') + ']';
  if (o && typeof o === 'object') return '{' + Object.keys(o).sort().map(k => JSON.stringify(k) + ':' + stable(o[k])).join(',') + '}';
  return JSON.stringify(o);
}
const eq = (a, b) => stable(a) === stable(b);
const smoothB = () => (window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth');
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const fmtNum = v => { if (typeof v !== 'number' || !isFinite(v)) return String(v); return String(Math.round(v * 10000) / 10000); };
function debounce(fn, ms) { let t = 0; const d = (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; d.flush = () => { clearTimeout(t); }; return d; }

/* path access: "pages[0].lines[2].height" */
function tokens(path) { const t = []; path.replace(/([^.\[\]]+)|\[(\d+)\]/g, (m, a, b) => { t.push(a !== undefined ? a : Number(b)); return m; }); return t; }
function getp(o, path) { let c = o; for (const k of tokens(path)) { if (c === undefined || c === null) return undefined; c = c[k]; } return c; }
function setp(o, path, v) { const t = tokens(path); let c = o; for (let i = 0; i < t.length - 1; i++) c = c[t[i]]; c[t[t.length - 1]] = v; }

/* ===================== minecraft data ===================== */
const MC_COLORS = [
  ['0', 'Black', '#000000'], ['1', 'Dark Blue', '#0000aa'], ['2', 'Dark Green', '#00aa00'], ['3', 'Dark Aqua', '#00aaaa'],
  ['4', 'Dark Red', '#aa0000'], ['5', 'Dark Purple', '#aa00aa'], ['6', 'Gold', '#ffaa00'], ['7', 'Gray', '#aaaaaa'],
  ['8', 'Dark Gray', '#555555'], ['9', 'Blue', '#5555ff'], ['a', 'Green', '#55ff55'], ['b', 'Aqua', '#55ffff'],
  ['c', 'Red', '#ff5555'], ['d', 'Light Purple', '#ff55ff'], ['e', 'Yellow', '#ffff55'], ['f', 'White', '#ffffff']
];
const COLOR_HEX = {}; MC_COLORS.forEach(c => { COLOR_HEX[c[0]] = c[2]; });
const MATERIALS = ('STONE GRANITE DIORITE ANDESITE GRASS_BLOCK DIRT COBBLESTONE OAK_PLANKS SPRUCE_PLANKS BIRCH_PLANKS JUNGLE_PLANKS ACACIA_PLANKS DARK_OAK_PLANKS CHERRY_PLANKS SAND RED_SAND GRAVEL OAK_LOG SPRUCE_LOG BIRCH_LOG OAK_LEAVES GLASS GLASS_PANE SANDSTONE LAPIS_BLOCK GOLD_BLOCK IRON_BLOCK DIAMOND_BLOCK EMERALD_BLOCK NETHERITE_BLOCK COAL_BLOCK REDSTONE_BLOCK COPPER_BLOCK BRICKS BOOKSHELF OBSIDIAN CRYING_OBSIDIAN BEDROCK TNT NETHERRACK SOUL_SAND GLOWSTONE END_STONE PURPUR_BLOCK PRISMARINE SEA_LANTERN QUARTZ_BLOCK SNOW_BLOCK ICE PACKED_ICE BLUE_ICE CLAY MAGMA_BLOCK SHROOMLIGHT SPONGE HAY_BLOCK SLIME_BLOCK HONEY_BLOCK BEACON CHEST ENDER_CHEST TRAPPED_CHEST BARREL SHULKER_BOX CRAFTING_TABLE FURNACE BLAST_FURNACE SMOKER ANVIL ENCHANTING_TABLE BREWING_STAND CAULDRON GRINDSTONE LECTERN LOOM STONECUTTER SMITHING_TABLE CARTOGRAPHY_TABLE FLETCHING_TABLE COMPOSTER JUKEBOX NOTE_BLOCK SPAWNER END_PORTAL_FRAME DRAGON_EGG DRAGON_HEAD PLAYER_HEAD ZOMBIE_HEAD SKELETON_SKULL CREEPER_HEAD WITHER_SKELETON_SKULL CARVED_PUMPKIN JACK_O_LANTERN PUMPKIN MELON LANTERN SOUL_LANTERN TORCH SOUL_TORCH CAMPFIRE END_ROD CHAIN LADDER OAK_SIGN OAK_DOOR IRON_DOOR OAK_TRAPDOOR LEVER STONE_BUTTON REDSTONE_TORCH REDSTONE REPEATER COMPARATOR PISTON STICKY_PISTON HOPPER DROPPER DISPENSER OBSERVER RAIL POWERED_RAIL MINECART OAK_BOAT SADDLE LEAD NAME_TAG COMPASS CLOCK MAP FILLED_MAP SPYGLASS BUCKET WATER_BUCKET LAVA_BUCKET MILK_BUCKET FISHING_ROD FLINT_AND_STEEL SHEARS BRUSH ELYTRA TOTEM_OF_UNDYING TRIDENT SHIELD BOW CROSSBOW ARROW SPECTRAL_ARROW WOODEN_SWORD STONE_SWORD IRON_SWORD GOLDEN_SWORD DIAMOND_SWORD NETHERITE_SWORD WOODEN_AXE IRON_AXE DIAMOND_AXE NETHERITE_AXE WOODEN_PICKAXE IRON_PICKAXE DIAMOND_PICKAXE NETHERITE_PICKAXE IRON_SHOVEL DIAMOND_SHOVEL IRON_HOE DIAMOND_HOE MACE LEATHER_HELMET LEATHER_CHESTPLATE LEATHER_LEGGINGS LEATHER_BOOTS CHAINMAIL_HELMET IRON_HELMET IRON_CHESTPLATE IRON_LEGGINGS IRON_BOOTS GOLDEN_HELMET DIAMOND_HELMET DIAMOND_CHESTPLATE DIAMOND_LEGGINGS DIAMOND_BOOTS NETHERITE_HELMET NETHERITE_CHESTPLATE NETHERITE_LEGGINGS NETHERITE_BOOTS TURTLE_HELMET COAL CHARCOAL IRON_INGOT GOLD_INGOT COPPER_INGOT NETHERITE_INGOT NETHERITE_SCRAP DIAMOND EMERALD LAPIS_LAZULI QUARTZ AMETHYST_SHARD PRISMARINE_SHARD NETHER_STAR ECHO_SHARD RAW_IRON RAW_GOLD RAW_COPPER STICK STRING FEATHER GUNPOWDER FLINT BONE BONE_MEAL SLIME_BALL ENDER_PEARL ENDER_EYE BLAZE_ROD BLAZE_POWDER GHAST_TEAR MAGMA_CREAM SUGAR PAPER BOOK ENCHANTED_BOOK WRITABLE_BOOK WRITTEN_BOOK EXPERIENCE_BOTTLE POTION SPLASH_POTION LINGERING_POTION GLASS_BOTTLE HONEY_BOTTLE APPLE GOLDEN_APPLE ENCHANTED_GOLDEN_APPLE BREAD COOKIE CAKE PUMPKIN_PIE CARROT GOLDEN_CARROT POTATO BAKED_POTATO BEETROOT WHEAT WHEAT_SEEDS MELON_SLICE SWEET_BERRIES GLOW_BERRIES COOKED_BEEF COOKED_PORKCHOP COOKED_CHICKEN COOKED_SALMON COOKED_COD BEEF PORKCHOP CHICKEN SALMON COD ROTTEN_FLESH SPIDER_EYE EGG MILK_BUCKET MUSHROOM_STEW RABBIT_STEW SUSPICIOUS_STEW DRIED_KELP POISONOUS_POTATO RED_DYE BLUE_DYE GREEN_DYE YELLOW_DYE WHITE_DYE BLACK_DYE RED_WOOL WHITE_WOOL BLACK_WOOL BLUE_WOOL RED_BED WHITE_BANNER RED_BANNER OMINOUS_BANNER FLOWER_BANNER_PATTERN CREEPER_BANNER_PATTERN MOJANG_BANNER_PATTERN DANDELION POPPY BLUE_ORCHID ALLIUM CORNFLOWER ROSE_BUSH SUNFLOWER LILAC PEONY LILY_OF_THE_VALLEY WITHER_ROSE TORCHFLOWER PITCHER_PLANT OAK_SAPLING CHERRY_SAPLING AZALEA FLOWERING_AZALEA FERN GRASS SEAGRASS KELP VINE LILY_PAD BAMBOO CACTUS SUGAR_CANE SWEET_BERRY_BUSH MOSS_BLOCK DEEPSLATE COBBLED_DEEPSLATE TUFF CALCITE DRIPSTONE_BLOCK AMETHYST_BLOCK AMETHYST_CLUSTER SCULK SCULK_SENSOR SCULK_SHRIEKER SCULK_CATALYST REINFORCED_DEEPSLATE COPPER_ORE IRON_ORE GOLD_ORE DIAMOND_ORE EMERALD_ORE LAPIS_ORE REDSTONE_ORE COAL_ORE ANCIENT_DEBRIS NETHER_GOLD_ORE NETHER_QUARTZ_ORE GILDED_BLACKSTONE BLACKSTONE BASALT WARPED_NYLIUM CRIMSON_NYLIUM WARPED_FUNGUS CRIMSON_FUNGUS RESPAWN_ANCHOR LODESTONE CONDUIT HEART_OF_THE_SEA NAUTILUS_SHELL TRIAL_SPAWNER VAULT OMINOUS_TRIAL_KEY TRIAL_KEY HEAVY_CORE WIND_CHARGE BREEZE_ROD BARRIER LIGHT STRUCTURE_VOID COMMAND_BLOCK STRUCTURE_BLOCK JIGSAW DEBUG_STICK KNOWLEDGE_BOOK MUSIC_DISC_CAT MUSIC_DISC_PIGSTEP DISC_FRAGMENT_5 GOAT_HORN SPAWN_EGG ZOMBIE_SPAWN_EGG CREEPER_SPAWN_EGG VILLAGER_SPAWN_EGG').split(/\s+/).filter((v, i, a) => v && a.indexOf(v) === i);
const SOUNDS = ['ENTITY_EXPERIENCE_ORB_PICKUP', 'UI_BUTTON_CLICK', 'ENTITY_PLAYER_LEVELUP', 'ENTITY_VILLAGER_YES', 'ENTITY_VILLAGER_NO', 'BLOCK_NOTE_BLOCK_PLING', 'BLOCK_NOTE_BLOCK_BELL', 'ENTITY_ENDERMAN_TELEPORT', 'ENTITY_ARROW_HIT_PLAYER', 'BLOCK_CHEST_OPEN', 'BLOCK_CHEST_CLOSE', 'BLOCK_ANVIL_USE', 'ENTITY_FIREWORK_ROCKET_LAUNCH', 'ENTITY_GENERIC_EXPLODE', 'BLOCK_PORTAL_TRAVEL', 'ITEM_ARMOR_EQUIP_DIAMOND', 'ENTITY_CAT_AMBIENT', 'ENTITY_ITEM_PICKUP', 'BLOCK_BEACON_ACTIVATE', 'ENTITY_WITHER_SPAWN', 'UI_TOAST_CHALLENGE_COMPLETE', 'ENTITY_ZOMBIE_VILLAGER_CURE'];
const PAPI_SAMPLES = { player_name: 'Steve', player_displayname: 'Steve', server_online: '12', server_max_players: '100', player_ping: '42', player_health: '20', player_level: '30', server_tps: '20.0', vault_eco_balance: '1,250.00', player_world: 'world' };
const FLAG_HELP = {
  DISABLE_UPDATING: 'Stops refreshing placeholders and animations.',
  DISABLE_PLACEHOLDERS: 'Placeholders are shown as written.',
  DISABLE_ANIMATIONS: 'Animation tags are not animated.',
  DISABLE_ACTIONS: 'Clicks do not run any actions.'
};
const ACTION_HELP = {
  MESSAGE: 'Sends a chat message to the player. Supports colour codes and placeholders.',
  COMMAND: 'The player runs this. Starting with / runs a command, otherwise it is said in chat.',
  CONSOLE: 'The server console runs this command. Use {player} for the clicker.',
  CONNECT: 'Sends the player to another server on the proxy.',
  TELEPORT: 'Teleports the player. World is optional, yaw and pitch are optional.',
  SOUND: 'Plays a sound for the player. Volume and pitch must be given together.',
  PERMISSION: 'Stops the chain of actions unless the player has this permission.',
  NEXT_PAGE: 'Shows the next page for this player. Optional hologram name.',
  PREV_PAGE: 'Shows the previous page for this player. Optional hologram name.',
  PAGE: 'Shows the given page (1-based). Optional hologram name.',
  NONE: 'Does nothing.'
};

/* ===================== text engine (mirrors src/text/color.rs and src/model/animation) ===================== */
const isHex = c => /^[0-9a-fA-F]$/.test(c || '');
const isColorCode = c => !!c && (isHex(c) || c === 'r' || c === 'R');
const isFormatCode = c => !!c && 'lnokm'.indexOf(c.toLowerCase()) >= 0;
const SPECIALS = ['l', 'n', 'o', 'k', 'm'];
function hex6(ch, at) {
  if (at + 6 > ch.length) return null;
  let v = 0;
  for (let i = 0; i < 6; i++) { if (!isHex(ch[at + i])) return null; v = v * 16 + parseInt(ch[at + i], 16); }
  return v;
}
const pushRgb = (rgb) => '&#' + [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255].map(x => x.toString(16).padStart(2, '0')).join('');
function parseTag(ch, i, closing) {
  if (ch[i] !== '<' && ch[i] !== '{') return null;
  let p = i + 1;
  if (closing) { if (ch[p] !== '/') return null; p++; }
  if (ch[p] !== '#') return null;
  p++;
  const rgb = hex6(ch, p); if (rgb === null) return null;
  p += 6;
  if (ch[p] !== '>' && ch[p] !== '}') return null;
  return [rgb, p + 1 - i];
}
function stripBody(body) {
  const plain = []; const found = [false, false, false, false, false];
  let i = 0;
  while (i < body.length) {
    const c = body[i];
    if (c === '&' && i + 1 < body.length) {
      const n = body[i + 1];
      if (n === '#' && hex6(body, i + 2) !== null) { i += 8; continue; }
      if (isColorCode(n) || n === 'u' || n === 'U') { i += 2; continue; }
      if (isFormatCode(n)) { const p = SPECIALS.indexOf(n.toLowerCase()); if (p >= 0) found[p] = true; i += 2; continue; }
    }
    plain.push(c); i++;
  }
  let sp = '';
  found.forEach((on, k) => { if (on) sp += '&' + SPECIALS[k]; });
  return [plain, sp];
}
function emitColored(plain, sp, colorOf) { let o = ''; plain.forEach((c, i) => { o += pushRgb(colorOf(i)) + sp + c; }); return o; }
function lerpc(a, b, i, n) { if (n <= 1) return a; return clamp(Math.round(a + (b - a) * i / (n - 1)), 0, 255); }
function gradColor(s, e, i, n) {
  const ch = sh => lerpc((s >> sh) & 255, (e >> sh) & 255, i, n);
  return (ch(16) << 16) | (ch(8) << 8) | ch(0);
}
function hueRgb(hh) {
  hh = ((hh % 1) + 1) % 1 * 6;
  const x = 1 - Math.abs(hh % 2 - 1);
  let r, g, b;
  switch (Math.floor(hh)) { case 0: [r, g, b] = [1, x, 0]; break; case 1: [r, g, b] = [x, 1, 0]; break; case 2: [r, g, b] = [0, 1, x]; break; case 3: [r, g, b] = [0, x, 1]; break; case 4: [r, g, b] = [x, 0, 1]; break; default: [r, g, b] = [1, 0, x]; }
  const q = v => clamp(Math.round(v * 255), 0, 255);
  return (q(r) << 16) | (q(g) << 8) | q(b);
}
function gradients(ch) {
  const n = ch.length; let out = ''; let i = 0;
  while (i < n) {
    const st = parseTag(ch, i, false);
    if (st) {
      let j = i + st[1], matched = null;
      while (j < n) {
        const en = parseTag(ch, j, true);
        if (en) { matched = en; break; }
        if (parseTag(ch, j, false)) break;
        j++;
      }
      if (matched) {
        const [plain, sp] = stripBody(ch.slice(i + st[1], j));
        out += emitColored(plain, sp, k => gradColor(st[0], matched[0], k, plain.length));
        i = j + matched[1]; continue;
      }
    }
    out += ch[i]; i++;
  }
  return out;
}
function solid(ch) {
  const n = ch.length; let out = ''; let i = 0;
  while (i < n) {
    const c = ch[i];
    const t = parseTag(ch, i, false);
    if (t) { out += pushRgb(t[0]); i += t[1]; continue; }
    if (c === '#' || ((c === '&' || c === '\u00a7') && ch[i + 1] === '#')) {
      const hp = c === '#' ? i + 1 : i + 2;
      const afterSlash = c === '#' && i > 0 && ch[i - 1] === '/';
      const v = afterSlash ? null : hex6(ch, hp);
      if (v !== null) { out += pushRgb(v); i = hp + 6; continue; }
    }
    out += c; i++;
  }
  return out;
}
function matchCi(ch, at, word) { for (let k = 0; k < word.length; k++) { const c = ch[at + k]; if (!c || c.toLowerCase() !== word[k].toLowerCase()) return false; } return true; }
function parseRainbowOpen(ch, i) {
  if (ch[i] !== '<' || !matchCi(ch, i + 1, 'RAINBOW')) return null;
  let p = i + 8; if (ch[p] === ':') p++;
  const from = p; let v = 0;
  while (p < ch.length && /\d/.test(ch[p])) { if (p - from >= 3) return null; v = v * 10 + Number(ch[p]); p++; }
  if (ch[p] !== '>') return null;
  return [v, p + 1 - i];
}
function rainbowTags(ch) {
  const n = ch.length; let out = ''; let i = 0, none = false;
  while (i < n) {
    const o = !none ? parseRainbowOpen(ch, i) : null;
    if (o) {
      const bs = i + o[1]; let close = -1;
      for (let j = bs; j < n; j++) if (ch[j] === '<' && matchCi(ch, j, '</RAINBOW>')) { close = j; break; }
      none = close < 0;
      if (close >= 0) {
        const [plain, sp] = stripBody(ch.slice(bs, close));
        const len = Math.max(plain.length, 1), base = o[0] / 360;
        out += emitColored(plain, sp, k => hueRgb(base + k / len));
        i = close + 10; continue;
      }
    }
    out += ch[i]; i++;
  }
  return out;
}
function animatedRainbow(ch, tick) {
  const n = ch.length; let out = ''; const shift = (tick % 60) / 60; let i = 0;
  while (i < n) {
    if (ch[i] === '&' && ch[i + 1] && ch[i + 1].toLowerCase() === 'u') {
      const from = i + 2; let j = from;
      while (j < n) { if (ch[j] === '&' && ch[j + 1] && (isColorCode(ch[j + 1]) || ch[j + 1] === '#' || ch[j + 1].toLowerCase() === 'u')) break; j++; }
      const [plain, sp] = stripBody(ch.slice(from, j));
      out += emitColored(plain, sp, k => hueRgb(shift + k * 0.04));
      i = j; continue;
    }
    out += ch[i]; i++;
  }
  return out;
}
function colorPass(text, tick) {
  let t = text.replace(/\u00a7(?=[0-9a-fk-orA-FK-ORuU#])/g, '&');
  let ch = Array.from(t);
  t = gradients(ch); ch = Array.from(t);
  t = solid(ch); ch = Array.from(t);
  t = rainbowTags(ch); ch = Array.from(t);
  t = animatedRainbow(ch, tick);
  return t;
}
/* legacy text to runs */
function legacyRuns(text) {
  const runs = []; let st = { color: null, b: false, i: false, u: false, s: false, k: false }; let buf = '';
  const flush = () => { if (buf) { runs.push(Object.assign({ t: buf }, st)); buf = ''; } };
  const ch = Array.from(text);
  for (let i = 0; i < ch.length; i++) {
    const c = ch[i];
    if (c === '&' && i + 1 < ch.length) {
      const n = ch[i + 1];
      if (n === '#' && hex6(ch, i + 2) !== null) { flush(); st = { color: '#' + ch.slice(i + 2, i + 8).join('').toLowerCase(), b: false, i: false, u: false, s: false, k: false }; i += 7; continue; }
      const nl = n.toLowerCase();
      if (/[0-9a-f]/.test(nl)) { flush(); st = { color: COLOR_HEX[nl], b: false, i: false, u: false, s: false, k: false }; i++; continue; }
      if (nl === 'r') { flush(); st = { color: null, b: false, i: false, u: false, s: false, k: false }; i++; continue; }
      if ('lonmk'.indexOf(nl) >= 0) { flush(); st = Object.assign({}, st); if (nl === 'l') st.b = true; else if (nl === 'o') st.i = true; else if (nl === 'n') st.u = true; else if (nl === 'm') st.s = true; else st.k = true; i++; continue; }
    }
    buf += c;
  }
  flush();
  return runs;
}
/* animations */
const ANIM_TIMING = { colors: [4, 0], wave: [2, 40], burn: [2, 40], typewriter: [3, 20], scroll: [3, 0] };
function canonAnim(n) { n = n.toLowerCase(); if (n === 'colours') return 'colors'; return ANIM_TIMING[n] ? n : null; }
function stripLegacy(t) { return t.replace(/[&\u00a7][0-9a-fA-Fk-oK-OrR]/g, ''); }
function extractSpecial(t) { let o = ''; const re = /[&\u00a7]([k-oK-O])/g; let m; while ((m = re.exec(t))) o += m[0]; return o; }
function slice(chars, a, b) { const e = Math.min(b, chars.length); const s = Math.min(a, e); return chars.slice(s, e).join(''); }
function animFrame(name, body, args, tick) {
  const n = canonAnim(name); if (!n) return null;
  const chars = Array.from(stripLegacy(body)); const sp = extractSpecial(body); const len = chars.length;
  const [speed, pause] = ANIM_TIMING[n];
  const defColors = ['&c', '&6', '&e', '&a', '&b', '&d'];
  const list = args.length ? args : defColors;
  const maxStep = n === 'colors' ? list.length : n === 'wave' ? len + Math.floor(len / 4) : len;
  const step0 = Math.floor(tick / speed);
  const period = Math.max(maxStep + Math.floor(pause / speed), 1);
  const step = Math.min(step0 % period, maxStep);
  switch (n) {
    case 'colors': return (list[Math.min(step, list.length - 1)] || '') + body;
    case 'wave': {
      const size = Math.floor(len / 4), i1 = Math.max(step - size, 0), i2 = step;
      const p = args[0] !== undefined ? args[0] : '&7', s2 = args[1] !== undefined ? args[1] : '&f';
      const start = i1 === 0 ? '' : slice(chars, 0, i1);
      const mid = len > i2 ? slice(chars, i1, i2) : slice(chars, i1, len);
      const end = len > i2 ? slice(chars, i2, len) : '';
      return p + sp + start + s2 + sp + mid + p + sp + end;
    }
    case 'burn': {
      const after = args[0] !== undefined ? args[0] : '&7', before = args[1] !== undefined ? args[1] : '&f';
      return before + sp + slice(chars, 0, step) + after + sp + slice(chars, step, len);
    }
    case 'typewriter': return sp + slice(chars, 0, step);
    default: {
      const size = Math.floor(len / 3) * 2, i2 = step + size;
      if (i2 > len) return sp + slice(chars, step, len) + ' ' + sp + slice(chars, 0, i2 - len);
      return sp + slice(chars, step, i2);
    }
  }
}
function splitArgs(s) { const p = s.split(','); while (p.length && p[p.length - 1] === '') p.pop(); return p.length ? p : (s === '' ? [''] : []); }
function findAnimTag(text, from) {
  const re = /[<{]#?ANIM:(\w+)/g; re.lastIndex = from;
  let m;
  while ((m = re.exec(text))) {
    const start = m.index; let j = start + m[0].length;
    let args = null, bodyStart = -1;
    if (text[j] === '>' || text[j] === '}') { bodyStart = j + 1; }
    else if (text[j] === ':') {
      let end = text.length;
      for (let q = j + 1; q < text.length; q++) { if (/\s/.test(text[q]) || (text[q] === '<' || text[q] === '{') && /^[<{](\/?#?ANIM)/.test(text.slice(q, q + 7))) { end = q; break; } }
      for (let p = end - 1; p > j + 1; p--) if (text[p] === '>' || text[p] === '}') { args = text.slice(j + 1, p); bodyStart = p + 1; break; }
    }
    if (bodyStart < 0) continue;
    let depth = 1, q = bodyStart; const re2 = /[<{](\/?)#?ANIM(?::\w+|[>}])/g; re2.lastIndex = bodyStart; let m2, close = -1, closeEnd = -1;
    while ((m2 = re2.exec(text))) {
      if (m2[1] === '/') {
        const e = text.indexOf(text[m2.index] === '<' ? '>' : '}', m2.index);
        if (e < 0) break;
        depth--; if (depth === 0) { close = m2.index; closeEnd = e + 1; break; }
      } else depth++;
    }
    if (close < 0) continue;
    return { start, end: closeEnd, name: m[1], args, body: text.slice(bodyStart, close) };
  }
  return null;
}
function expandAnims(text, tick, depth) {
  if (depth > 4) return text;
  let out = '', pos = 0;
  for (;;) {
    const t = findAnimTag(text, pos);
    if (!t) break;
    out += text.slice(pos, t.start);
    const body = expandAnims(t.body, tick, depth + 1);
    const frame = animFrame(t.name, body, t.args === null ? [] : splitArgs(t.args), tick);
    out += frame === null ? body : frame;
    pos = t.end;
  }
  return out + text.slice(pos);
}
function hasAnim(text) { return !!findAnimTag(text, 0); }
function hasMotion(text) { return hasAnim(text) || /&[uUkK]/.test(text); }
function applyReplacements(text, rep) {
  for (const k of Object.keys(rep || {})) if (k) text = text.split(k).join(rep[k]);
  return text;
}
function applyBuiltins(text, ctx) {
  return text.replace(/\{(player|pages|page)\}/g, (m, k) => k === 'player' ? ctx.player : k === 'page' ? String(ctx.page) : String(ctx.pages))
    .replace(/%([A-Za-z0-9_]+)%/g, (m, k) => PAPI_SAMPLES[k] !== undefined ? PAPI_SAMPLES[k] : m);
}
const OBF = 'abcdefghijklmnopqrstuvwxyz0123456789#$%&?!';
function obfText(t, tick) { let o = ''; let seed = tick * 7919; for (const c of Array.from(t)) { seed = (seed * 1103515245 + 12345) & 0x7fffffff; o += c === ' ' ? ' ' : OBF[seed % OBF.length]; } return o; }
/* returns DOM node for a text line */
function renderMc(content, ctx) {
  const wrap = h('span', { class: 'mc' });
  if (ctx.raw) { wrap.classList.add('raw'); wrap.textContent = content; return wrap; }
  let t = applyReplacements(content, ctx.replacements);
  t = applyBuiltins(t, ctx);
  t = expandAnims(t, ctx.tick, 0);
  t = colorPass(t, ctx.tick);
  const runs = legacyRuns(t);
  if (!runs.length) { wrap.appendChild(h('span', null, ' ')); return wrap; }
  for (const r of runs) {
    const cls = [r.b ? 'b' : '', r.i ? 'i' : '', r.u ? 'u' : '', r.s ? 's' : ''].filter(Boolean).join(' ');
    const sp = h('span', { class: cls || null, style: { color: r.color || '#ffffff' } }, r.k ? obfText(r.t, ctx.tick) : r.t);
    wrap.appendChild(sp);
  }
  return wrap;
}

/* ===================== item content ===================== */
const LINE_TYPES = [['#ICON:', 'icon'], ['#SMALLHEAD:', 'smallhead'], ['#HEAD:', 'head'], ['#ENTITY:', 'entity']];
function lineType(content) {
  const up = (content || '').trimStart().toUpperCase();
  for (const [p, t] of LINE_TYPES) if (up.startsWith(p)) return t;
  return 'text';
}
function prefixOf(type) { return { icon: '#ICON:', head: '#HEAD:', smallhead: '#SMALLHEAD:', entity: '#ENTITY:' }[type] || ''; }
function lineBody(content) { const t = (content || '').trimStart(); const i = t.indexOf(':'); return t.slice(i + 1).trim(); }
function parseItem(body) {
  let s = body, enchanted = false, nbt = '', head = '';
  if (/(^|\s)!ENCHANTED\b/i.test(s)) { enchanted = true; s = s.replace(/(^|\s)!ENCHANTED\b/i, ' '); }
  const grab = (open, close) => {
    const i = s.indexOf(open); if (i < 0) return '';
    let d = 0;
    for (let k = i; k < s.length; k++) { if (s[k] === open) d++; else if (s[k] === close) { d--; if (d === 0) { const r = s.slice(i + 1, k); s = s.slice(0, i) + ' ' + s.slice(k + 1); return r; } } }
    return '';
  };
  const hi = s.indexOf('('), ni = s.indexOf('{');
  if (hi >= 0 && (ni < 0 || hi < ni)) { head = grab('(', ')').trim(); nbt = grab('{', '}'); } else { nbt = grab('{', '}'); head = grab('(', ')').trim(); }
  return { material: s.trim().replace(/\s+/g, ' '), head, nbt, enchanted };
}
function buildItem(type, it) {
  let s = prefixOf(type) + ' ' + (it.material || '');
  if (it.head) s += ' (' + it.head + ')';
  if (it.nbt) s += ' {' + it.nbt + '}';
  if (it.enchanted) s += ' !ENCHANTED';
  return s;
}
function headKind(v) {
  if (!v) return 'none';
  if (/^\{player\}$/i.test(v) || /^%.*%$/.test(v)) return 'viewer / placeholder';
  if (/^HEADDATABASE_/i.test(v)) return 'HeadDatabase id';
  if (/^[A-Za-z0-9+\/=_-]{60,}$/.test(v)) return 'Base64 texture';
  if (/^https?:/i.test(v)) return 'texture URL';
  if (/^[0-9a-f-]{32,36}$/i.test(v)) return 'UUID';
  return 'player name';
}
function hashHue(s) { let x = 0; for (const c of s) x = (x * 31 + c.charCodeAt(0)) >>> 0; return x % 360; }

/* ===================== YAML (DecentHolograms hologram schema) ===================== */
function yq(s) { return JSON.stringify(String(s)); }
function yNum(v) { if (typeof v !== 'number') return String(v); return Number.isInteger(v) ? v.toFixed(1) : String(v); }
function toYaml(hg) {
  const L = [];
  const l = hg.location || {};
  L.push('location: ' + [l.world, fmtNum(l.x), fmtNum(l.y), fmtNum(l.z)].join(':'));
  L.push('enabled: ' + !!hg.enabled);
  if (hg.permission) L.push('permission: ' + yq(hg.permission));
  if (hg.flags && hg.flags.length) L.push('flags: [' + hg.flags.join(', ') + ']');
  L.push('display-range: ' + hg.displayRange);
  L.push('update-range: ' + hg.updateRange);
  L.push('update-interval: ' + hg.updateInterval);
  L.push('facing: ' + yNum(hg.facing));
  L.push('down-origin: ' + !!hg.downOrigin);
  L.push('pages:');
  for (const p of hg.pages) {
    L.push('- lines:');
    for (const ln of p.lines) {
      L.push('  - content: ' + yq(ln.content));
      L.push('    height: ' + yNum(ln.height));
      L.push('    offsetX: ' + yNum(ln.offsetX || 0));
      L.push('    offsetZ: ' + yNum(ln.offsetZ || 0));
      if (ln.permission) L.push('    permission: ' + yq(ln.permission));
      if (ln.flags && ln.flags.length) L.push('    flags: [' + ln.flags.join(', ') + ']');
    }
    L.push('  actions:');
    for (const c of CLICKS) {
      const a = (p.actions && p.actions[c]) || [];
      if (!a.length) continue;
      L.push('    ' + c + ':');
      for (const x of a) L.push('    - ' + yq(x.arg !== '' && x.arg !== undefined ? x.type + ':' + x.arg : x.type));
    }
  }
  return L.join('\n') + '\n';
}
function yScalar(s) {
  s = s.trim();
  if (s === '' || s === '~' || s === 'null') return null;
  if (s[0] === '"') { try { return JSON.parse(s); } catch (e) { return s.slice(1, -1); } }
  if (s[0] === "'") return s.slice(1, s.lastIndexOf("'")).replace(/''/g, "'");
  if (s[0] === '[') return yFlow(s);
  if (s === '{}') return {};
  if (s === 'true') return true;
  if (s === 'false') return false;
  if (/^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$/.test(s)) return Number(s);
  return s;
}
function yFlow(s) {
  const inner = s.trim().replace(/^\[/, '').replace(/\]$/, '');
  const out = []; let cur = '', q = '';
  for (const c of inner) {
    if (q) { cur += c; if (c === q) q = ''; } else if (c === '"' || c === "'") { q = c; cur += c; } else if (c === ',') { out.push(cur); cur = ''; } else cur += c;
  }
  if (cur.trim() !== '') out.push(cur);
  return out.map(yScalar);
}
function stripComment(s) {
  let q = '';
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (q) { if (c === '\\' && q === '"') i++; else if (c === q) q = ''; } else if (c === '"' || c === "'") { if (i === 0 || /[\s:\[,-]/.test(s[i - 1])) q = c; } else if (c === '#' && (i === 0 || /\s/.test(s[i - 1]))) return s.slice(0, i);
  }
  return s;
}
function parseYaml(text) {
  const lines = [];
  text.replace(/\r/g, '').split('\n').forEach(raw => {
    const noc = stripComment(raw).replace(/\s+$/, '');
    if (!noc.trim()) return;
    lines.push({ ind: noc.match(/^ */)[0].length, t: noc.trim() });
  });
  let pos = 0;
  const keyRe = /^("[^"]*"|'[^']*'|[^\s"'\[{\-][^:]*|-?[^\s:]+):(\s+(.*))?$/;
  function block(ind) {
    if (pos >= lines.length) return null;
    if (lines[pos].t === '-' || lines[pos].t.startsWith('- ')) return list(lines[pos].ind);
    return map(ind);
  }
  function list(ind) {
    const arr = [];
    while (pos < lines.length && lines[pos].ind === ind && (lines[pos].t === '-' || lines[pos].t.startsWith('- '))) {
      const rest = lines[pos].t.slice(1).trim();
      if (!rest) { pos++; arr.push(pos < lines.length && lines[pos].ind > ind ? block(lines[pos].ind) : null); continue; }
      if (keyRe.test(rest) && rest[0] !== '"' && rest[0] !== "'" || /^("[^"]*"|'[^']*'):(\s|$)/.test(rest)) {
        const off = lines[pos].t.indexOf(rest);
        lines[pos] = { ind: ind + off, t: rest };
        arr.push(map(ind + off));
      } else { pos++; arr.push(yScalar(rest)); }
    }
    return arr;
  }
  function map(ind) {
    const o = {};
    while (pos < lines.length && lines[pos].ind === ind && !(lines[pos].t === '-' || lines[pos].t.startsWith('- '))) {
      const m = keyRe.exec(lines[pos].t);
      if (!m) throw new Error('Cannot read line: ' + lines[pos].t);
      let key = m[1]; if (/^["']/.test(key)) key = yScalar(key);
      const val = (m[3] || '').trim();
      pos++;
      if (val) o[key] = yScalar(val);
      else if (pos < lines.length && (lines[pos].ind > ind || (lines[pos].ind === ind && (lines[pos].t === '-' || lines[pos].t.startsWith('- '))))) o[key] = block(lines[pos].ind);
      else o[key] = null;
    }
    return o;
  }
  const r = block(lines.length ? lines[0].ind : 0);
  if (pos < lines.length) throw new Error('Unexpected content near: ' + lines[pos].t);
  return r;
}
function yamlToHologram(text, name, defs) {
  const y = parseYaml(text);
  if (!y || typeof y !== 'object' || Array.isArray(y)) throw new Error('Not a hologram file.');
  if (!y.pages && y.lines) throw new Error('Old format with a top-level lines section is not supported; use a current file.');
  const loc = String(y.location || '').split(':');
  if (loc.length < 4) throw new Error('location must look like world:x:y:z');
  const nums = loc.slice(-3).map(Number);
  if (nums.some(n => !isFinite(n))) throw new Error('location has a bad coordinate');
  const num = (v, d) => (typeof v === 'number' ? v : d);
  const hg = {
    name, enabled: y.enabled !== false, location: { world: loc.slice(0, -3).join(':'), x: nums[0], y: nums[1], z: nums[2] },
    facing: num(y.facing, 0), downOrigin: y['down-origin'] === true,
    displayRange: num(y['display-range'], defs.displayRange), updateRange: num(y['update-range'], defs.updateRange), updateInterval: num(y['update-interval'], defs.updateInterval),
    permission: y.permission ? String(y.permission) : '', flags: Array.isArray(y.flags) ? y.flags.map(String) : [], pages: []
  };
  if (!Array.isArray(y.pages) || !y.pages.length) throw new Error('The file has no pages.');
  for (const p of y.pages) {
    const page = { lines: [], actions: { LEFT: [], RIGHT: [], SHIFT_LEFT: [], SHIFT_RIGHT: [] } };
    for (const ln of (p && p.lines) || []) {
      const content = typeof ln === 'string' ? ln : String(ln.content === null || ln.content === undefined ? '' : ln.content);
      const t = lineType(content);
      page.lines.push({ content, height: num(ln.height, defs.height[t] || defs.height.text), offsetX: num(ln.offsetX, 0), offsetZ: num(ln.offsetZ, 0), permission: ln.permission ? String(ln.permission) : '', flags: Array.isArray(ln.flags) ? ln.flags.map(String) : [] });
    }
    const acts = (p && p.actions) || {};
    for (const c of CLICKS) for (const s of (Array.isArray(acts[c]) ? acts[c] : [])) {
      const str = String(s), i = str.indexOf(':');
      page.actions[c].push(i < 0 ? { type: str.toUpperCase(), arg: '' } : { type: str.slice(0, i).toUpperCase(), arg: str.slice(i + 1) });
    }
    hg.pages.push(page);
  }
  return hg;
}

/* ===================== state ===================== */
/* Every address is relative to this page, so it works below any sub-path of Soul2Web (/p/<id>/ or /editor/<id>/...). */
const SKEY = 'dh-editor:' + location.pathname.replace(/[^/]*$/, '');
const S = {
  st: null, orig: {}, revision: 0, drafts: {}, sel: null, page: 0, newCounter: 0,
  q: '', chip: 'all', checked: new Set(), closedWorlds: {},
  undo: [], redo: [], lastKey: '', lastT: 0,
  val: {}, net: { ok: true, attempt: 0, msg: '' }, applying: false, closed: false, loaded: false,
  raw: false, paused: !!(window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches), tick: 0, lastResults: null, pollQueue: [], openLines: {}, hlLine: -1, skip: {}
};
const api = {
  async call(method, path, body, opt) {
    const init = { method, headers: {}, cache: 'no-store', credentials: 'same-origin' };
    if (body !== undefined) { init.headers['Content-Type'] = 'application/json'; init.body = JSON.stringify(body); }
    if (opt && opt.signal) init.signal = opt.signal;
    const res = await fetch('api/' + path, init);
    /* the login belongs to Soul2Web: when it ends, the API answers 401/403 or a login page instead of JSON */
    const ended = () => { closedScreen('Your session ended.'); return new Error('session'); };
    if (res.status === 401 || res.status === 403 || res.redirected) throw ended();
    if (res.ok && !/json/i.test(res.headers.get('Content-Type') || '') && res.status !== 204) throw ended();
    if (res.status === 429) { const e = new Error('Too many requests'); e.retry = Number(res.headers.get('Retry-After')) || 5; throw e; }
    let data = null;
    const txt = await res.text();
    if (txt) { try { data = JSON.parse(txt); } catch (e) { data = null; } }
    if (res.status === 404) { const e = new Error('Not found'); e.status = 404; throw e; }
    if (res.status === 502 || res.status === 503 || res.status === 504) { const e = new Error('The server is busy or the plugin is not answering'); e.status = res.status; throw e; }
    if (!res.ok) { const e = new Error((data && data.message) || ('HTTP ' + res.status)); e.status = res.status; e.data = data; throw e; }
    return data;
  }
};

/* ---- model helpers ---- */
function normH(hg) {
  hg = clone(hg);
  hg.flags = hg.flags || []; hg.permission = hg.permission || '';
  hg.location = hg.location || { world: '', x: 0, y: 0, z: 0 };
  hg.pages = (hg.pages && hg.pages.length ? hg.pages : [{ lines: [], actions: {} }]);
  for (const p of hg.pages) {
    p.lines = p.lines || [];
    for (const l of p.lines) { l.offsetX = l.offsetX || 0; l.offsetZ = l.offsetZ || 0; l.permission = l.permission || ''; l.flags = l.flags || []; }
    p.actions = p.actions || {};
    for (const c of CLICKS) p.actions[c] = (p.actions[c] || []).map(a => ({ type: a.type, arg: a.arg === undefined || a.arg === null ? '' : String(a.arg) }));
  }
  return hg;
}
const nameOf = e => e.h.name;
function withoutRev(hg) { const c = clone(hg); delete c.revision; return c; }
function sameContent(a, b, ignoreName) {
  const x = withoutRev(a), y = withoutRev(b);
  if (ignoreName) { delete x.name; delete y.name; }
  return eq(x, y);
}
function entryChanged(e) { return e.deleted || e.isNew || !sameContent(e.h, e.base, false); }
function entryId(name) { return 'h:' + name; }
function getEntry(id) { return S.drafts[id] || null; }
function workH(id) {
  const e = S.drafts[id]; if (e) return e.h;
  if (id && id.startsWith('h:')) return S.orig[id.slice(2)] || null;
  return null;
}
function baseH(id) { const e = S.drafts[id]; return e ? e.base : (id && id.startsWith('h:') ? S.orig[id.slice(2)] || null : null); }
function ensureEntry(id) {
  if (S.drafts[id]) return S.drafts[id];
  const name = id.slice(2), o = S.orig[name];
  const e = { id, origName: name, baseRev: o.revision, base: clone(o), h: clone(o), deleted: false, isNew: false, error: null, conflict: null };
  S.drafts[id] = e; return e;
}
function prune() {
  for (const id of Object.keys(S.drafts)) { if (!entryChanged(S.drafts[id])) { delete S.drafts[id]; delete S.val[id]; } }
  if (S.sel && !workH(S.sel)) S.sel = null;
}
function changedEntries() { return Object.values(S.drafts).filter(entryChanged); }
function allNames(exceptId) {
  const set = new Set();
  for (const n of Object.keys(S.orig)) { const id = entryId(n); if (id !== exceptId && !(S.drafts[id] && S.drafts[id].h.name !== n)) set.add(n.toLowerCase()); }
  for (const e of Object.values(S.drafts)) if (e.id !== exceptId && !e.deleted) set.add(e.h.name.toLowerCase());
  return set;
}
function listItems() {
  const out = [];
  for (const n of Object.keys(S.orig)) { const id = entryId(n); out.push({ id, h: workH(id), e: S.drafts[id] || null }); }
  for (const e of Object.values(S.drafts)) if (e.isNew) out.push({ id: e.id, h: e.h, e });
  return out;
}
function snapshot() { return JSON.stringify({ d: S.drafts, sel: S.sel, page: S.page, n: S.newCounter }); }
function restore(s) { const o = JSON.parse(s); S.drafts = o.d; S.sel = o.sel; S.page = o.page; S.newCounter = o.n; }
function pushUndo(key) {
  const now = Date.now();
  if (key && key === S.lastKey && now - S.lastT < 1500) { S.lastT = now; return; }
  S.undo.push(snapshot()); if (S.undo.length > 300) S.undo.shift();
  S.redo = []; S.lastKey = key || ''; S.lastT = now;
}
function undo() {
  if (!S.undo.length) return;
  S.redo.push(snapshot()); restore(S.undo.pop()); S.lastKey = '';
  afterChange({ full: true, noPush: true });
}
function redo() {
  if (!S.redo.length) return;
  S.undo.push(snapshot()); restore(S.redo.pop()); S.lastKey = '';
  afterChange({ full: true, noPush: true });
}
/* mutate a hologram draft */
function mutate(id, fn, o) {
  o = o || {};
  pushUndo(o.key);
  const e = ensureEntry(id);
  fn(e.h, e);
  if (e.error && !o.keepError) e.error = null;
  afterChange(o);
}
/* arbitrary change of the drafts */
function transact(fn, o) { o = o || {}; pushUndo(o.key); fn(); afterChange(o); }
function afterChange(o) {
  o = o || {};
  prune(); saveDrafts();
  if (S.page >= pagesOf(S.sel)) S.page = Math.max(0, pagesOf(S.sel) - 1);
  validateSoon();
  if (o.full) renderAll(); else refreshLight();
}
function pagesOf(id) { const x = id && workH(id); return x ? x.pages.length : 0; }
const saveDrafts = debounce(() => {
  try {
    const keep = {};
    for (const [k, e] of Object.entries(S.drafts)) if (entryChanged(e)) keep[k] = e;
    if (Object.keys(keep).length) sessionStorage.setItem(SKEY, JSON.stringify({ d: keep, n: S.newCounter, sel: S.sel }));
    else sessionStorage.removeItem(SKEY);
  } catch (e) { /* storage full or disabled */ }
}, 300);
function restoreDrafts() {
  try {
    const raw = sessionStorage.getItem(SKEY); if (!raw) return 0;
    const o = JSON.parse(raw); let n = 0;
    S.newCounter = o.n || 0;
    for (const [k, e] of Object.entries(o.d || {})) {
      if (e.origName && !S.orig[e.origName] && !e.isNew) { e.conflict = { missing: true }; }
      S.drafts[k] = e; n++;
    }
    if (o.sel && workH(o.sel)) S.sel = o.sel;
    return n;
  } catch (e) { return 0; }
}
function checkConflicts() {
  for (const e of Object.values(S.drafts)) {
    if (e.isNew || !e.origName) continue;
    const cur = S.orig[e.origName];
    if (!cur) e.conflict = { missing: true };
    else if (cur.revision !== e.baseRev) e.conflict = { theirs: clone(cur) };
    else e.conflict = null;
  }
}

/* ---- validation ---- */
const LIMIT_FALLBACK = { maxName: 128, coordinate: 30000000, displayRange: [1, 64], updateRange: [1, 64], updateInterval: [1, 1200], lineHeight: [0, 2.5], lineOffset: [-2.5, 2.5], clickCooldown: [1, 300], maxPages: 100, maxLines: 200, maxActions: 64, maxContent: 4096, maxChanges: 500 };
function limits() { return Object.assign({}, LIMIT_FALLBACK, (S.st && S.st.limits) || {}); }
const NEEDS_ARG = { MESSAGE: 1, COMMAND: 1, CONSOLE: 1, CONNECT: 1, PERMISSION: 1, SOUND: 1, TELEPORT: 1, PAGE: 1 };
function localValidate(id) {
  const hg = workH(id), e = S.drafts[id];
  const out = []; if (!hg) return out;
  const L = limits();
  const add = (path, message) => out.push({ path, message });
  if (!e || !e.deleted) {
    if (!/^[A-Za-z0-9_-]+$/.test(hg.name || '')) add('name', 'Use only letters, digits, - and _.');
    else if ((hg.name || '').length > L.maxName) add('name', 'At most ' + L.maxName + ' characters.');
    else if (allNames(id).has(hg.name.toLowerCase())) add('name', 'A hologram with this name already exists.');
    const loc = hg.location;
    if (!loc.world) add('location.world', 'Choose a world.');
    for (const k of ['x', 'y', 'z']) { const v = loc[k]; if (typeof v !== 'number' || !isFinite(v)) add('location.' + k, 'Not a number.'); else if (Math.abs(v) > L.coordinate) add('location.' + k, 'Out of range (+-' + L.coordinate + ').'); }
    if (typeof hg.facing !== 'number' || !isFinite(hg.facing)) add('facing', 'Not a number.');
    const rng = (path, v, r, label) => { if (!Number.isInteger(v)) add(path, label + ' must be a whole number.'); else if (v < r[0] || v > r[1]) add(path, label + ' must be between ' + r[0] + ' and ' + r[1] + '.'); };
    rng('displayRange', hg.displayRange, L.displayRange, 'Display range');
    rng('updateRange', hg.updateRange, L.updateRange, 'Update range');
    rng('updateInterval', hg.updateInterval, L.updateInterval, 'Update interval');
    if (!hg.pages.length) add('pages', 'A hologram needs at least one page.');
    if (hg.pages.length > L.maxPages) add('pages', 'At most ' + L.maxPages + ' pages.');
    const types = new Set(((S.st && S.st.catalog.actions) || []).map(a => a.type));
    hg.pages.forEach((p, pi) => {
      p.lines.forEach((l, li) => {
        const b = 'pages[' + pi + '].lines[' + li + ']';
        if (!l.content || !String(l.content).trim()) add(b + '.content', 'Content is empty.');
        else if (String(l.content).length > L.maxContent) add(b + '.content', 'At most ' + L.maxContent + ' characters.');
        if (li === L.maxLines) add('pages[' + pi + '].lines', 'At most ' + L.maxLines + ' lines per page.');
        for (const ok of ['offsetX', 'offsetZ']) if (typeof l[ok] === 'number' && isFinite(l[ok]) && (l[ok] < L.lineOffset[0] || l[ok] > L.lineOffset[1])) add(b + '.' + ok, 'Offset must be between ' + L.lineOffset[0] + ' and ' + L.lineOffset[1] + '.');
        if (l.facing !== undefined && (typeof l.facing !== 'number' || !isFinite(l.facing))) add(b + '.facing', 'Not a number.');
        if (typeof l.height !== 'number' || !isFinite(l.height) || l.height < L.lineHeight[0] || l.height > L.lineHeight[1]) add(b + '.height', 'Height must be between ' + L.lineHeight[0] + ' and ' + L.lineHeight[1] + '.');
        if (typeof l.offsetX !== 'number' || !isFinite(l.offsetX)) add(b + '.offsetX', 'Not a number.');
        if (typeof l.offsetZ !== 'number' || !isFinite(l.offsetZ)) add(b + '.offsetZ', 'Not a number.');
        if (lineType(l.content) === 'entity' && S.st && S.st.catalog.entityTypes.length && !S.st.catalog.entityTypes.includes(lineBody(l.content).toUpperCase())) add(b + '.content', 'Unknown entity type.');
      });
      for (const c of CLICKS) if (p.actions[c].length > L.maxActions) add('pages[' + pi + '].actions.' + c, 'At most ' + L.maxActions + ' actions per click type.');
      for (const c of CLICKS) p.actions[c].forEach((a, ai) => {
        const b = 'pages[' + pi + '].actions.' + c + '[' + ai + ']';
        if (types.size && !types.has(a.type)) add(b + '.type', 'Unknown action type.');
        if (NEEDS_ARG[a.type] && !String(a.arg).trim()) add(b + '.arg', a.type + ' needs an argument.');
      });
    });
  }
  return out;
}
function errorsFor(id) {
  const e = S.drafts[id]; const out = localValidate(id).slice();
  const seen = new Set(out.map(x => x.path + x.message));
  const more = ((S.val[id] && S.val[id].fields) || []).concat((e && e.error && e.error.fields) || []);
  for (const f of more) { const k = f.path + f.message; if (!seen.has(k)) { seen.add(k); out.push({ path: f.path || '', message: f.message || 'Invalid.' }); } }
  return out;
}
const validateSoon = debounce(() => { const id = S.sel; if (id) runValidate(id); }, 700);
async function runValidate(id) {
  const e = S.drafts[id];
  if (!e || !entryChanged(e) || e.deleted || S.closed) return;
  const snap = stable(e.h);
  try {
    const r = await api.call('POST', 'validate', { hologram: payload(e.h) });
    const cur = S.drafts[id];
    if (!cur || stable(cur.h) !== snap) return;
    S.val[id] = { fields: r && r.ok === false ? (r.fields || [{ path: '', message: 'The server rejected this hologram.' }]) : [] };
    refreshErrors();
  } catch (er) { /* offline handled elsewhere */ }
}
function payload(hg) { const c = clone(hg); delete c.revision; return c; }

/* ---- network status ---- */
function netFail(err) {
  S.net.ok = false; S.net.attempt++; S.net.msg = err && err.message ? err.message : 'Connection lost';
  renderTopbar(); renderNetbar();
}
function netOk() { if (!S.net.ok || S.net.attempt) { S.net = { ok: true, attempt: 0, msg: '' }; renderTopbar(); renderNetbar(); } }
const sleep = ms => new Promise(r => setTimeout(r, ms));

/* ---- loading and sync ---- */
async function loadState(first) {
  const st = await api.call('GET', 'state');
  S.st = st; S.revision = st.revision;
  if (MCA && st.assets && st.assets.state) MCA.apply(st.assets);
  S.orig = {};
  for (const hg of st.holograms) S.orig[hg.name] = normH(hg);
  if (first) {
    const n = restoreDrafts();
    checkConflicts();
    if (n) toast('Brought back ' + n + ' unsaved draft' + (n === 1 ? '' : 's') + ' from this tab.', 'warn');
  } else checkConflicts();
  S.loaded = true;
  prune();
}
/* Live updates: Soul2Web keeps a server-sent event stream open (`api/events`). Every `revision` event names the
   newest revision; the changes themselves are fetched with one quick `api/poll`. Without EventSource, or after
   five failed connections in a row, the editor asks every 5 seconds instead. */
const live = { es: null, fails: 0, busy: false, again: false, timer: null };
async function pullChanges() {
  if (S.closed) return;
  if (live.busy) { live.again = true; return; }
  live.busy = true;
  try {
    do {
      live.again = false;
      const r = await api.call('GET', 'poll?since=' + S.revision);
      netOk();
      if (r && typeof r.revision === 'number') await onPoll(r);
    } while (live.again && !S.closed);
  } catch (e) { if (!S.closed) netFail(e); }
  finally { live.busy = false; }
}
function startPolling() {
  if (live.timer) return;
  live.timer = setInterval(() => { if (!S.closed) pullChanges(); else { clearInterval(live.timer); live.timer = null; } }, 5000);
}
function startLive() {
  if (S.closed) return;
  if (typeof EventSource !== 'function') { startPolling(); return; }
  const es = new EventSource('api/events');
  live.es = es;
  es.addEventListener('open', () => { live.fails = 0; netOk(); pullChanges(); });
  es.addEventListener('revision', ev => {
    let n = NaN; try { n = JSON.parse(ev.data).revision; } catch (e) { /* ignore */ }
    if (!(n <= S.revision)) pullChanges();
  });
  es.addEventListener('error', () => {
    if (S.closed) { es.close(); return; }
    live.fails++;
    if (es.readyState === EventSource.CLOSED || live.fails >= 5) { es.close(); live.es = null; startPolling(); }
    else if (S.net.ok) { S.net.ok = false; S.net.attempt = 1; S.net.msg = 'Reconnecting'; renderTopbar(); renderNetbar(); }
    pullChanges(); /* also tells an ended login (401) from a dropped connection */
  });
}
let retryWake = null;
function waitRetry(ms) { return new Promise(r => { const t = setTimeout(r, ms); retryWake = () => { clearTimeout(t); r(); }; }); }
async function onPoll(r) {
  if (S.applying) { S.pollQueue.push(r); return; }
  if (r.reset) { await loadState(false); toast('The server reloaded its holograms, so the list was refreshed.', 'warn'); prune(); renderAllSafe(); return; }
  const names = new Set((r.changed || [])); const removed = new Set(r.removed || []);
  if (r.revision <= S.revision && !names.size && !removed.size) return;
  let did = false, selTouched = false;
  for (const n of names) {
    try {
      const hg = await api.call('GET', 'hologram/' + encodeURIComponent(n), undefined, { soft404: true });
      const nh = normH(hg), old = S.orig[n];
      if (old && old.revision === nh.revision) continue;
      S.orig[n] = nh; did = true; if (entryId(n) === S.sel) selTouched = true;
      const e = S.drafts[entryId(n)];
      if (e) { toast('Someone else changed "' + n + '". You have unsaved edits to it.', 'warn'); }
      else toast('"' + n + '" was ' + (old ? 'updated' : 'created') + ' by someone else.', 'info');
    } catch (er) { if (er.status === 404) { if (S.orig[n]) { delete S.orig[n]; did = true; if (entryId(n) === S.sel) selTouched = true; } } else throw er; }
  }
  for (const n of removed) if (S.orig[n]) { delete S.orig[n]; did = true; if (entryId(n) === S.sel) selTouched = true; toast('"' + n + '" was deleted by someone else.', 'warn'); }
  S.revision = Math.max(S.revision, r.revision);
  if (did) {
    checkConflicts(); prune();
    /* only rebuild the editor when the open hologram itself changed without a local draft; otherwise keep focus and typing intact */
    if (selTouched && !(S.sel && S.drafts[S.sel])) renderAllSafe();
    else { renderTopbar(); renderSidebar(); if (S.sel && !workH(S.sel)) renderAllSafe(); else refreshErrors(); if (S.drawer) renderDrawer(); }
  }
}
function closedScreen(msg) {
  if (S.closed) return; S.closed = true;
  if (live.es) { live.es.close(); live.es = null; }
  const prev = document.activeElement;
  const box = h('div', { class: 'closed', role: 'alertdialog', 'aria-modal': 'true', 'aria-labelledby': 'closed-t', 'aria-describedby': 'closed-d' },
    h('div', { class: 'box' }, h('div', { class: 'glyph' }, icon('lock')), h('h2', { id: 'closed-t', tabindex: '-1' }, 'Session ended'), h('p', { id: 'closed-d' }, msg + ' Run /dh editor in the game again.'),
      h('p', { class: 'hint' }, 'Your unsaved drafts stay in this tab. They come back when you open the new link here.'),
      changedEntries().length ? h('p', null, h('button', { class: 'btn sm', type: 'button', onclick: ev => exportDrafts(ev.currentTarget) }, 'Copy drafts as JSON')) : null));
  ['topbar', 'sidebar', 'main'].forEach(i => { const e = $('#' + i); if (e) e.setAttribute('inert', ''); });
  document.body.appendChild(box); void prev;
  const t = $('#closed-t'); if (t) t.focus();
}
function exportDrafts(btn) {
  const out = {}; for (const e of changedEntries()) out[e.id] = e.deleted ? { deleted: true, name: e.h.name } : e.h;
  const text = JSON.stringify(out, null, 2);
  const done = ok => { btn.textContent = ok ? 'Copied' : 'Copy failed'; };
  if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(text).then(() => done(true), () => done(false)); else done(false);
}
window.addEventListener('beforeunload', ev => { if (!S.closed && changedEntries().length) { ev.preventDefault(); ev.returnValue = ''; } });

/* ---- toasts ---- */
function toast(msg, kind, ms) {
  const el = h('div', { class: 'toast ' + (kind === 'info' ? '' : kind || ''), role: kind === 'err' ? 'alert' : null }, h('div', { class: 'grow' }, msg),
    h('button', { class: 'btn ghost icon sm', 'aria-label': 'Dismiss', onclick: () => el.remove() }, icon('x')));
  const host = $('#toasts'); host.appendChild(el);
  setTimeout(() => el.remove(), ms || 6000);
  while (host.children.length > 4) host.firstChild.remove();
}

/* ---- popovers, menus, dialogs ---- */
let openPop = null;
const FOCUSABLE = 'a[href],button:not([disabled]),input:not([disabled]):not([type=hidden]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';
function focusables(root) { return $$(FOCUSABLE, root).filter(e => e.offsetParent !== null || e === document.activeElement); }
function trapTab(ev, root) {
  if (ev.key !== 'Tab') return;
  const f = focusables(root); if (!f.length) { ev.preventDefault(); return; }
  const first = f[0], last = f[f.length - 1], a = document.activeElement;
  if (ev.shiftKey && (a === first || !root.contains(a))) { ev.preventDefault(); last.focus(); }
  else if (!ev.shiftKey && (a === last || !root.contains(a))) { ev.preventDefault(); first.focus(); }
}
function closePop() {
  if (!openPop) return;
  const p = openPop; openPop = null;
  const hadFocus = p.el.contains(document.activeElement);
  p.el.remove(); document.removeEventListener('pointerdown', p.out, true); p.onClose && p.onClose();
  if (hadFocus && p.anchor && p.anchor.isConnected && p.anchor.focus) try { p.anchor.focus({ preventScroll: true }); } catch (e) { /* gone */ }
}
function placeAt(el, x, y, anchor) {
  el.style.left = '0px'; el.style.top = '0px';
  const r = { width: el.offsetWidth, height: el.offsetHeight };
  let px = x, py = y;
  if (px + r.width > innerWidth - 8) px = Math.max(8, innerWidth - r.width - 8);
  if (py + r.height > innerHeight - 8) py = anchor ? Math.max(8, anchor.top - r.height - 4) : Math.max(8, innerHeight - r.height - 8);
  el.style.left = px + 'px'; el.style.top = py + 'px';
}
function popover(anchor, content, cls, onClose) {
  closePop();
  const el = h('div', { class: 'pop ' + (cls || ''), role: 'dialog' }, content);
  $('#layer').appendChild(el);
  const r = anchor.getBoundingClientRect();
  placeAt(el, r.left, r.bottom + 4, r);
  const out = ev => { if (!el.contains(ev.target) && !anchor.contains(ev.target)) closePop(); };
  setTimeout(() => document.addEventListener('pointerdown', out, true), 0);
  openPop = { el, out, onClose, anchor };
  el.addEventListener('keydown', ev => trapTab(ev, el));
  const f0 = $('input:not([type=color]),textarea,select', el) || $('button', el); if (f0 && !(matchMedia('(pointer:coarse)').matches)) f0.focus({ preventScroll: true });
  return el;
}
function ctxMenu(x, y, items, anchor) {
  closePop();
  const el = h('div', { class: 'menu', role: 'menu', 'aria-orientation': 'vertical' });
  items.forEach(it => {
    if (it === '-') { el.appendChild(h('div', { class: 'msep' })); return; }
    el.appendChild(h('button', { class: 'mi' + (it.danger ? ' danger' : ''), role: 'menuitem', disabled: !!it.disabled, onclick: () => { closePop(); it.run(); } },
      it.icon ? icon(it.icon) : null, it.label, it.sc ? h('span', { class: 'sc' }, it.sc) : null));
  });
  $('#layer').appendChild(el);
  const ar = anchor || null;
  placeAt(el, x, y, ar);
  const out = ev => { if (!el.contains(ev.target)) closePop(); };
  setTimeout(() => document.addEventListener('pointerdown', out, true), 0);
  openPop = { el, out, anchor: anchor && anchor.el ? anchor.el : (document.activeElement && document.activeElement !== document.body ? document.activeElement : null) };
  const first = $('.mi:not([disabled])', el); if (first) first.focus();
  el.addEventListener('keydown', ev => {
    const b = $$('.mi:not([disabled])', el); const i = b.indexOf(document.activeElement);
    if (ev.key === 'ArrowDown') { ev.preventDefault(); b[(i + 1) % b.length].focus(); }
    if (ev.key === 'ArrowUp') { ev.preventDefault(); b[(i - 1 + b.length) % b.length].focus(); }
    if (ev.key === 'Home') { ev.preventDefault(); b[0].focus(); }
    if (ev.key === 'End') { ev.preventDefault(); b[b.length - 1].focus(); }
    if (ev.key === 'Tab') { ev.preventDefault(); closePop(); }
  });
}
function menuAt(anchor, items) { const r = anchor.getBoundingClientRect(); ctxMenu(r.left, r.bottom + 4, items, r); }
let dlgStack = [];
function dialog(o) {
  const prevFocus = document.activeElement;
  const close = v => { scrim.remove(); dlgStack = dlgStack.filter(d => d !== scrim); updateInert(); if (prevFocus && prevFocus.focus && prevFocus.isConnected) try { prevFocus.focus({ preventScroll: true }); } catch (e) { /* gone */ } o.resolve && o.resolve(v); };
  const foot = h('div', { class: 'dlg-f' }, (o.buttons || []).map(b => h('button', {
    class: 'btn ' + (b.kind || ''), disabled: !!b.disabled, onclick: async () => { if (b.run) { const r = await b.run(); if (r === false) return; } close(b.value); }
  }, b.label)));
  const tid = 'dlg-t-' + (++dlgSeq);
  const dlg = h('div', { class: 'dlg ' + (o.cls || ''), role: 'dialog', 'aria-modal': 'true', 'aria-labelledby': tid }, h('h2', { class: 'dlg-h', id: tid }, o.title), h('div', { class: 'dlg-b' }, o.body), o.buttons ? foot : null);
  const scrim = h('div', { class: 'scrim', onpointerdown: ev => { if (ev.target === scrim && !o.sticky) close(undefined); } }, dlg);
  scrim.addEventListener('keydown', ev => {
    if (ev.key === 'Escape') { ev.stopPropagation(); ev.preventDefault(); close(undefined); return; }
    trapTab(ev, dlg);
    if (ev.key === 'Enter' && o.enter && ev.target.tagName !== 'TEXTAREA' && ev.target.tagName !== 'BUTTON' && ev.target.tagName !== 'SELECT') { ev.preventDefault(); o.enter(close); }
  });
  closePop();
  document.body.appendChild(scrim); dlgStack.push(scrim); updateInert();
  const f = $('input,textarea,select', dlg) || $('.btn.primary', dlg) || $('button', dlg); if (f) f.focus();
  return { close, el: dlg };
}
let dlgSeq = 0;
function updateInert() { const on = dlgStack.length > 0 || !!S.drawer || S.closed; ['topbar', 'sidebar', 'main'].forEach(i => { const e = $('#' + i); if (e) { if (on) e.setAttribute('inert', ''); else e.removeAttribute('inert'); } }); }
function confirmDlg(title, msg, okLabel, danger) {
  return new Promise(resolve => dialog({ title, body: h('p', { style: 'margin:0;white-space:pre-line' }, msg), resolve,
    buttons: [{ label: 'Cancel', value: false }, { label: okLabel || 'OK', kind: danger ? 'danger' : 'primary', value: true }], enter: c => c(true) }));
}
function askText(title, label, initial, check, okLabel) {
  return new Promise(resolve => {
    let result;
    const inp = h('input', { class: 'inp', value: initial || '', spellcheck: 'false', 'aria-label': label });
    const err = h('div', { class: 'ferr' });
    const ok = () => { const v = inp.value.trim(); const m = check ? check(v) : ''; if (m) { err.textContent = m; inp.classList.add('has-err'); return false; } result = v; return true; };
    dialog({ title, body: h('div', { class: 'fld' }, h('label', null, label), inp, err), resolve: v => resolve(v === true ? result : undefined),
      enter: close => { if (ok()) close(true); },
      buttons: [{ label: 'Cancel', value: false }, { label: okLabel || 'OK', kind: 'primary', value: true, run: () => ok() }] });
    inp.select();
  });
}

/* ===================== chrome: top bar, sidebar ===================== */
function renderAll() { renderTopbar(); renderSidebar(); renderMain(); renderNetbar(); }
/* A pointer press must never lose its target: while a pointer is down inside a region, re-renders of
   that region wait until the click has been delivered (see the pointer tracker at the end of this file). */
function renderAllSafe() { if (S.ptr) { S.allDirty = true; return; } renderAll(); }
let refreshQueued = false;
function refreshLight() {
  if (refreshQueued) return; refreshQueued = true;
  requestAnimationFrame(() => {
    refreshQueued = false;
    renderTopbar(); renderSidebar(); markDirty(); refreshErrors(); renderPreview(false); renderEdHeadState();
  });
}
/* appearance: auto follows the system, light and dark are manual; stored in localStorage */
/* the editor's own choice wins; without one it follows the choice made in Soul2Web (`s2w-theme`), then the system */
function themeMode() { try { const t = localStorage.getItem('dh-editor-theme') || localStorage.getItem('s2w-theme'); return t === 'light' || t === 'dark' ? t : 'auto'; } catch (e) { return 'auto'; } }
function applyTheme(m) { if (m === 'light' || m === 'dark') document.documentElement.setAttribute('data-theme', m); else document.documentElement.removeAttribute('data-theme'); }
function setTheme(m) { applyTheme(m); try { localStorage.setItem('dh-editor-theme', m); } catch (e) { /* ignore */ } renderTopbar(); }
function themePop(btn) {
  const cur = themeMode();
  const seg = h('div', { class: 'seg', role: 'group', 'aria-label': 'Appearance' }, [['auto', 'Auto', 'monitor'], ['light', 'Light', 'sun'], ['dark', 'Dark', 'moon']].map(([m, l, ic]) =>
    h('button', { type: 'button', 'aria-pressed': cur === m ? 'true' : 'false', onclick: () => { setTheme(m); closePop(); } }, icon(ic, 14), ' ' + l)));
  popover(btn, h('div', { style: 'width:16.5rem' }, h('h4', null, 'Appearance'), seg, h('div', { class: 'hint', style: 'margin-top:.5rem' }, 'Auto follows the setting of your device.')));
}
function renderNetbar() {
  let nb = $('#netbar');
  if (S.net.ok) { if (nb) nb.remove(); return; }
  if (!nb) { nb = h('div', { id: 'netbar', class: 'netbar', role: 'alert' }); document.body.appendChild(nb); }
  clear(nb);
  nb.appendChild(h('span', { class: 'dot warn' }));
  nb.appendChild(h('span', null, 'Cannot reach the server. Trying again (attempt ' + S.net.attempt + '). Your edits are kept.'));
  nb.appendChild(h('button', { class: 'btn sm tint', onclick: () => { if (retryWake) retryWake(); } }, 'Try now'));
}
function keepFocus(root, fn) {
  const a = document.activeElement; const k = a && root.contains(a) ? a.getAttribute('data-k') : null;
  fn();
  if (k) { const n = $('[data-k="' + k + '"]', root); if (n && !n.disabled) n.focus({ preventScroll: true }); }
}
function renderTopbar() {
  const tb = $('#topbar'); if (!tb) return;
  if (S.ptrIn === 'topbar') { S.tbDirty = true; return; }
  S.tbDirty = false;
  keepFocus(tb, () => {
    clear(tb);
    const st = S.st;
    const n = changedEntries().length;
    const open = $('#app').classList.contains('sb-open');
    tb.appendChild(h('button', { class: 'btn icon ghost navtoggle', 'data-k': 'nav', 'aria-label': 'Holograms', 'aria-expanded': open ? 'true' : 'false', 'aria-controls': 'sidebar', title: 'Show the list of holograms', onclick: () => toggleNav() }, icon('menu', 18)));
    tb.appendChild(h('div', { class: 'brand' }, h('div', { class: 'logo' }, icon('layers', 16)), h('span', { class: 'bt' }, 'Hologram editor')));
    if (st) {
      tb.appendChild(h('span', { class: 'chip hide-sm', title: 'Plugin version' }, 'v' + st.plugin.version));
      tb.appendChild(h('span', { class: 'chip hide-sm', title: 'Server' }, icon('pin', 12), st.server.name));
    }
    const conn = S.net.ok ? (S.loaded ? ['ok', 'Connected'] : ['warn', 'Connecting']) : ['err', 'Offline'];
    tb.appendChild(h('span', { class: 'chip ' + (S.net.ok ? 'ok' : 'err'), title: 'Server revision ' + S.revision }, h('span', { class: 'dot ' + conn[0] }), conn[1], S.loaded ? h('span', { class: 'hide-sm' }, ' \u00b7 rev ' + S.revision) : null));
    tb.appendChild(h('div', { class: 'spacer' }));
    const ac = assetsChip(); if (ac) tb.appendChild(ac);
    if (st && st.user) tb.appendChild(h('span', { class: 'chip hide-sm', title: 'Changes are checked against this user\'s permissions' }, icon('user', 12), st.user.name + (st.user.console ? ' (console)' : '')));
    if (n) tb.appendChild(h('span', { class: 'chip warn hide-sm', title: 'Holograms with unsaved changes' }, n + ' unsaved'));
    tb.appendChild(h('div', { class: 'tb-group' },
      h('button', { class: 'btn icon ghost', 'data-k': 'undo', title: 'Undo (Ctrl+Z)', 'aria-label': 'Undo', disabled: !S.undo.length, onclick: undo }, icon('undo', 18)),
      h('button', { class: 'btn icon ghost', 'data-k': 'redo', title: 'Redo (Ctrl+Y)', 'aria-label': 'Redo', disabled: !S.redo.length, onclick: redo }, icon('redo', 18)),
      h('button', { class: 'btn icon ghost', 'data-k': 'theme', title: 'Appearance', 'aria-label': 'Appearance', 'aria-haspopup': 'dialog', onclick: ev => themePop(ev.currentTarget) }, icon({ light: 'sun', dark: 'moon', auto: 'monitor' }[themeMode()], 18)),
      h('button', { class: 'btn icon ghost', 'data-k': 'help', title: 'Keyboard shortcuts and help (?)', 'aria-label': 'Help', onclick: showHelp }, icon('help', 18))));
    tb.appendChild(h('button', { class: 'btn primary', 'data-k': 'review', id: 'review-btn', disabled: !n || S.applying, onclick: openReview, title: 'Review and apply changes (Ctrl+S)' }, icon('check'), 'Review', h('span', { class: 'hide-sm' }, ' & Apply'), n ? h('span', { class: 'count' }, n) : null));
  });
}
function toggleNav(force) {
  const a = $('#app'); const on = force === undefined ? !a.classList.contains('sb-open') : force;
  a.classList.toggle('sb-open', on);
  const t = $('.navtoggle'); if (t) t.setAttribute('aria-expanded', on ? 'true' : 'false');
  if (on) { const s = $('#search'); if (s && !matchMedia('(pointer:coarse)').matches) s.focus(); }
}

/* ---- sidebar ---- */
const CHIPS = [['all', 'All'], ['enabled', 'Enabled'], ['disabled', 'Disabled'], ['perm', 'Permission'], ['mod', 'Modified']];
function buildSidebar() {
  const sb = $('#sidebar'); clear(sb);
  const input = h('input', { id: 'search', type: 'search', placeholder: 'Search names and lines', 'aria-label': 'Search holograms', 'aria-keyshortcuts': '/', autocomplete: 'off', spellcheck: 'false', oninput: ev => { S.q = ev.target.value; renderSidebar(); } });
  sb.appendChild(h('div', { class: 'sb-head' },
    h('div', { class: 'search' }, icon('search'), input),
    h('div', { class: 'filters', id: 'filters', role: 'group', 'aria-label': 'Filter' }, CHIPS.map(([k, l]) => h('button', { class: 'fchip', type: 'button', 'data-chip': k, 'aria-pressed': 'false', onclick: () => { S.chip = k; renderSidebar(); } }, l)))));
  sb.appendChild(h('div', { id: 'bulkbar' }));
  sb.appendChild(h('div', { class: 'sb-list', id: 'sblist', role: 'list', 'aria-label': 'Holograms' }));
  sb.appendChild(h('div', { class: 'sb-foot' },
    h('button', { class: 'btn primary', onclick: newHologram }, icon('plus'), 'New hologram'),
    h('button', { class: 'btn icon', title: 'Import from DecentHolograms YAML', 'aria-label': 'Import from YAML', onclick: importDialog }, icon('upload'))));
}
function plainText(s) { return stripLegacy(String(s)).replace(/<\/?#[0-9a-fA-F]{6}>|\{\/?#[0-9a-fA-F]{6}\}|&#[0-9a-fA-F]{6}|<\/?RAINBOW:?\d*>|<\/?#?ANIM[^>]*>/g, ''); }
function matchesQuery(it, q) {
  if (!q) return null;
  const n = it.h.name.toLowerCase();
  if (n.includes(q)) return '';
  for (const p of it.h.pages) for (const l of p.lines) { const t = plainText(l.content); if (t.toLowerCase().includes(q) || l.content.toLowerCase().includes(q)) return t; }
  return false;
}
const rowCache = new Map(), grpCache = new Map();
function reconcile(parent, want) {
  want.forEach((el, i) => { if (parent.children[i] !== el) parent.insertBefore(el, parent.children[i] || null); });
  while (parent.children.length > want.length) parent.lastChild.remove();
}
function renderSidebar() {
  const list = $('#sblist'); if (!list) return;
  if (S.ptrIn === 'sidebar') { S.sbDirty = true; return; }
  S.sbDirty = false;
  $$('#filters .fchip').forEach(b => { const on = b.getAttribute('data-chip') === S.chip; b.classList.toggle('on', on); b.setAttribute('aria-pressed', on ? 'true' : 'false'); });
  if (!S.loaded) {
    if (list.getAttribute('data-mode') !== 'skel') { clear(list); for (let i = 0; i < 8; i++) list.appendChild(h('div', { class: 'skeleton sk-row' })); list.setAttribute('data-mode', 'skel'); }
    return;
  }
  const q = S.q.trim().toLowerCase();
  const all = listItems();
  const items = all.filter(it => {
    const m = matchesQuery(it, q); if (m === false) return false; it.snip = m;
    const chg = it.e && entryChanged(it.e);
    switch (S.chip) {
      case 'enabled': return it.h.enabled; case 'disabled': return !it.h.enabled; case 'perm': return !!it.h.permission || it.h.pages.some(p => p.lines.some(l => l.permission));
      case 'mod': return !!chg; default: return true;
    }
  });
  const bulk = $('#bulkbar');
  S.checked.forEach(id => { if (!workH(id)) S.checked.delete(id); });
  const bsig = Array.from(S.checked).join('|');
  if (bulk.getAttribute('data-sig') !== bsig) {
    bulk.setAttribute('data-sig', bsig); clear(bulk);
    if (S.checked.size) {
      const ids = Array.from(S.checked);
      bulk.appendChild(h('div', { class: 'bulkbar' }, h('b', null, ids.length + ' selected'), h('span', { class: 'spacer' }),
        h('button', { class: 'btn sm', onclick: () => bulkEnable(ids, true) }, 'Enable'),
        h('button', { class: 'btn sm', onclick: () => bulkEnable(ids, false) }, 'Disable'),
        h('button', { class: 'btn sm danger', onclick: () => deleteIds(ids) }, 'Delete'),
        h('button', { class: 'btn sm icon ghost', 'aria-label': 'Clear selection', onclick: () => { S.checked.clear(); renderSidebar(); } }, icon('x'))));
    }
  }
  list.classList.toggle('selecting', S.checked.size > 0);
  if (!items.length) {
    clear(list); list.setAttribute('data-mode', 'empty'); rowCache.clear(); grpCache.clear();
    list.appendChild(all.length
      ? h('div', { class: 'empty' }, icon('search', 36), h('h3', null, 'No results'), h('div', null, 'Try a different search or filter.'))
      : h('div', { class: 'empty' }, icon('layers', 36), h('h3', null, 'No holograms yet'), h('div', null, 'Create your first one with the button below.')));
    return;
  }
  if (list.getAttribute('data-mode') !== 'rows') { clear(list); list.setAttribute('data-mode', 'rows'); }
  const groups = {};
  items.forEach(it => { const w = it.h.location.world || '(no world)'; (groups[w] = groups[w] || []).push(it); });
  const seenRows = new Set(), seenGrps = new Set(); const gEls = [];
  Object.keys(groups).sort().forEach(w => {
    const arr = groups[w].sort((a, b) => a.h.name.toLowerCase().localeCompare(b.h.name.toLowerCase()));
    seenGrps.add(w);
    let g = grpCache.get(w);
    if (!g) {
      const count = h('span', { class: 'chip', style: 'margin-left:auto' });
      const head = h('button', { class: 'grp-h', type: 'button', onclick: () => { S.closedWorlds[w] = !S.closedWorlds[w]; renderSidebar(); } }, icon('chev'), w, count);
      const body = h('div', { class: 'grp-items', role: 'group', 'aria-label': w });
      g = { el: h('div', { class: 'grp' }, head, body), head, body, count }; grpCache.set(w, g);
    }
    const closed = !!(S.closedWorlds[w] && !q);
    g.el.classList.toggle('closed', closed); g.head.setAttribute('aria-expanded', closed ? 'false' : 'true'); g.count.textContent = arr.length;
    reconcile(g.body, arr.map(it => { seenRows.add(it.id); return getRow(it); }));
    gEls.push(g.el);
  });
  reconcile(list, gEls);
  for (const k of Array.from(rowCache.keys())) if (!seenRows.has(k)) rowCache.delete(k);
  for (const k of Array.from(grpCache.keys())) if (!seenGrps.has(k)) grpCache.delete(k);
}
/* rows are cached and only rebuilt when something they show changed, so DOM nodes stay stable */
function getRow(it) {
  const hg = it.h, e = it.e;
  const lines = hg.pages.reduce((a, p) => a + p.lines.length, 0);
  const sig = JSON.stringify([it.id, hg.name, !!(e && e.deleted), !!(e && e.isNew), !!hg.temporary, hg.enabled, hg.permission, hg.pages.length, lines, hg.location.x, hg.location.y, hg.location.z, !!(e && e.conflict), !!(e && entryChanged(e)), S.checked.has(it.id), it.snip || '', it.snip ? S.q.trim() : '']);
  let c = rowCache.get(it.id);
  if (!c || c.sig !== sig) { c = { sig, el: rowFor(it, lines) }; rowCache.set(it.id, c); }
  const on = S.sel === it.id;
  c.el.classList.toggle('sel', on);
  if (on) c.el.setAttribute('aria-current', 'true'); else c.el.removeAttribute('aria-current');
  return c.el;
}
function rowFor(it, lines) {
  const hg = it.h, e = it.e, chg = e && entryChanged(e);
  const pc = hg.pages.length;
  const hasPerm = !!hg.permission;
  const row = h('div', { class: 'hi' + (e && e.deleted ? ' gone' : ''), role: 'listitem', tabindex: '0', 'data-id': it.id,
    onclick: ev => { if (ev.target.closest('.cb,.hi-more')) return; S.clickSeen = true; selectId(it.id); },
    onkeydown: ev => {
      if (ev.target !== row) return;
      if (ev.key === 'Enter') { ev.preventDefault(); selectId(it.id); }
      if (ev.key === ' ') { ev.preventDefault(); const cb = $('.cb', row); cb.checked = !cb.checked; if (cb.checked) S.checked.add(it.id); else S.checked.delete(it.id); renderSidebar(); const again = $('.hi[data-id="' + it.id + '"]'); if (again) again.focus(); }
      const rows = $$('.hi', $('#sblist')), i = rows.indexOf(row);
      if (ev.key === 'ArrowDown' && rows[i + 1]) { ev.preventDefault(); rows[i + 1].focus(); }
      if (ev.key === 'ArrowUp' && rows[i - 1]) { ev.preventDefault(); rows[i - 1].focus(); }
      if (ev.key === 'F2') hologramMenu(it.id, row, 'rename');
    },
    oncontextmenu: ev => { ev.preventDefault(); if (ev.clientX === 0 && ev.clientY === 0) hologramMenu(it.id, row); else hologramMenu(it.id, null, null, ev.clientX, ev.clientY); } },
    h('input', { type: 'checkbox', class: 'cb', tabindex: '-1', 'aria-label': 'Select ' + hg.name, checked: S.checked.has(it.id), onchange: ev => { if (ev.target.checked) S.checked.add(it.id); else S.checked.delete(it.id); renderSidebar(); } }),
    h('div', { class: 'hi-body' },
      h('div', { class: 'hi-name' }, hg.name),
      h('div', { class: 'hi-sub' }, it.snip ? highlight(it.snip, S.q.trim()) : (lines + ' line' + (lines === 1 ? '' : 's') + ' \u00b7 ' + fmtNum(hg.location.x) + ', ' + fmtNum(hg.location.y) + ', ' + fmtNum(hg.location.z)))),
    h('div', { class: 'hi-badges' },
      e && e.isNew ? h('span', { class: 'bd new' }, 'new') : null,
      hg.temporary ? h('span', { class: 'bd off', title: 'Temporary: not saved to a file' }, 'temp') : null,
      e && e.deleted ? h('span', { class: 'bd del' }, 'delete') : null,
      !hg.enabled ? h('span', { class: 'bd off', title: 'Disabled' }, 'off') : null,
      hasPerm ? h('span', { class: 'bd perm', title: 'Permission: ' + hg.permission, role: 'img', 'aria-label': 'Needs a permission' }, icon('lock')) : null,
      pc > 1 ? h('span', { class: 'bd', title: pc + ' pages' }, icon('page'), pc) : null,
      e && e.conflict ? h('span', { class: 'bd off', title: 'Changed on the server', role: 'img', 'aria-label': 'Changed on the server' }, '!') : null,
      chg && !e.isNew && !e.deleted ? h('span', { class: 'mdot', title: 'Unsaved changes', role: 'img', 'aria-label': 'Unsaved changes' }) : null),
    h('button', { class: 'btn ghost icon sm hi-more', type: 'button', tabindex: '-1', 'aria-label': 'Actions for ' + hg.name, 'aria-haspopup': 'menu', onclick: ev => { ev.stopPropagation(); S.clickSeen = true; hologramMenu(it.id, ev.currentTarget); } }, icon('more')));
  return row;
}
function highlight(text, q) {
  if (!q) return text;
  const i = text.toLowerCase().indexOf(q.toLowerCase());
  if (i < 0) return text;
  const s = Math.max(0, i - 12);
  return [(s > 0 ? '...' : '') + text.slice(s, i), h('mark', null, text.slice(i, i + q.length)), text.slice(i + q.length, i + q.length + 30)];
}
function selectId(id) { S.sel = id; S.page = 0; S.hlLine = -1; toggleNav(false); renderAll(); const m = $('#main'); m.scrollTop = 0; }

/* ---- hologram operations ---- */
function uniqueName(base, exceptId) {
  const used = allNames(exceptId); let n = base, i = 2;
  while (used.has(n.toLowerCase())) n = base + '-' + (i++);
  return n;
}
function nameCheck(exceptId) {
  return v => {
    if (!v) return 'Enter a name.';
    if (!/^[A-Za-z0-9_-]+$/.test(v)) return 'Use only letters, digits, - and _.';
    if (v.length > limits().maxName) return 'At most ' + limits().maxName + ' characters.';
    if (allNames(exceptId).has(v.toLowerCase())) return 'That name is already used.';
    return '';
  };
}
function blankHologram(name, world, x, y, z) {
  const d = S.st.defaults;
  return { name, enabled: true, location: { world, x, y, z }, facing: 0, downOrigin: !!d.downOrigin, displayRange: d.displayRange, updateRange: d.updateRange, updateInterval: d.updateInterval, permission: '', flags: [],
    pages: [{ lines: [newLine('text')], actions: { LEFT: [], RIGHT: [], SHIFT_LEFT: [], SHIFT_RIGHT: [] } }] };
}
function newLine(type, content) {
  const d = S.st.defaults;
  const def = { text: d.text || 'Blank Line', icon: '#ICON: STONE', head: '#HEAD: PLAYER_HEAD ({player})', smallhead: '#SMALLHEAD: PLAYER_HEAD ({player})', entity: '#ENTITY: ' + ((S.st.catalog.entityTypes.includes('ZOMBIE') ? 'ZOMBIE' : S.st.catalog.entityTypes[0]) || 'ZOMBIE') };
  const hh = d.height[type] !== undefined ? d.height[type] : (type === 'entity' ? 1 : 0.3);
  return { content: content || def[type], height: hh, offsetX: 0, offsetZ: 0, permission: '', flags: [] };
}
function addNewEntry(hg, extra) {
  const id = 'n:' + (++S.newCounter);
  S.drafts[id] = Object.assign({ id, origName: null, baseRev: 0, base: null, h: hg, deleted: false, isNew: true, error: null, conflict: null }, extra || {});
  S.sel = id; S.page = 0; return id;
}
function newHologram() {
  const worlds = S.st.server.worlds;
  const name = h('input', { class: 'inp', value: uniqueName('hologram'), spellcheck: 'false' });
  const world = h('select', { class: 'sel-in' }, worlds.map(w => h('option', { value: w }, w)));
  const mk = (v) => h('input', { class: 'inp', type: 'number', step: '0.5', value: v });
  const x = mk(0.5), y = mk(64), z = mk(0.5);
  const err = h('div', { class: 'ferr' });
  const go = () => {
    const m = nameCheck(null)(name.value.trim());
    if (m) { err.textContent = m; name.classList.add('has-err'); return false; }
    const hg = blankHologram(name.value.trim(), world.value, Number(x.value) || 0, Number(y.value) || 0, Number(z.value) || 0);
    transact(() => addNewEntry(hg), { full: true });
    return true;
  };
  dialog({ title: 'New hologram', body: h('div', { class: 'grid g2' },
    h('div', { class: 'fld', style: 'grid-column:1/-1' }, h('label', null, 'Name'), name, err), h('div', { class: 'fld' }, h('label', null, 'World'), world),
    h('div', { class: 'fld' }, h('label', null, 'Position (x, y, z)'), h('div', { class: 'row' }, x, y, z)),
    h('div', { class: 'hint', style: 'grid-column:1/-1' }, 'The editor cannot see where you stand. Enter the coordinates here, or use Teleport on another hologram to check a spot.')),
  enter: c => { if (go()) c(true); }, buttons: [{ label: 'Cancel' }, { label: 'Create draft', kind: 'primary', run: go }] });
}
async function doRename(id) {
  const hg = workH(id); if (!hg) return;
  const v = await askText('Rename hologram', 'New name', hg.name, nameCheck(id), 'Rename');
  if (v === undefined || v === hg.name) return;
  transact(() => { const e = ensureEntry(id); e.h.name = v; }, { full: true });
}
async function doClone(id) {
  const hg = workH(id); if (!hg) return;
  const v = await askText('Clone hologram', 'Name of the copy', uniqueName(hg.name + '-copy'), nameCheck(null), 'Clone');
  if (v === undefined) return;
  const e = S.drafts[id];
  transact(() => { const c = clone(hg); c.name = v; delete c.revision; addNewEntry(c, { cloneOf: e && e.isNew ? null : (e ? e.origName : id.slice(2)) }); }, { full: true });
}
async function deleteIds(ids) {
  const names = ids.map(i => workH(i) && workH(i).name).filter(Boolean);
  const ok = await confirmDlg('Delete ' + (ids.length === 1 ? 'hologram' : ids.length + ' holograms') + '?', names.slice(0, 6).join(', ') + (names.length > 6 ? ' and ' + (names.length - 6) + ' more' : '') + ' will be marked for deletion. Nothing is removed from the server until you apply, and you can still undo.', 'Mark for deletion', true);
  if (!ok) return;
  transact(() => {
    ids.forEach(id => { const e = S.drafts[id]; if (e && e.isNew) { delete S.drafts[id]; if (S.sel === id) S.sel = null; } else { const x = ensureEntry(id); x.deleted = true; } S.checked.delete(id); });
  }, { full: true });
}
function bulkEnable(ids, on) {
  transact(() => ids.forEach(id => { const e = ensureEntry(id); e.h.enabled = on; }), { full: true });
}
function restoreDeleted(id) { transact(() => { const e = S.drafts[id]; if (e) e.deleted = false; }, { full: true }); }
function revertId(id) {
  confirmDlg('Discard changes?', 'Your unsaved edits to this hologram are thrown away. You can still undo this.', 'Discard', true).then(ok => { if (ok) transact(() => { delete S.drafts[id]; delete S.val[id]; }, { full: true }); });
}
async function doTeleport(id) {
  const e = S.drafts[id]; const name = e ? e.origName : id.slice(2);
  if (!name || (e && e.isNew)) { toast('Apply this hologram first, then you can teleport to it.', 'warn'); return; }
  try { const r = await api.call('POST', 'teleport', { name }); if (r && r.ok === false) toast('Teleport failed (' + (r.error || 'error') + '): ' + (r.message || ''), 'err'); else toast('Teleported to "' + name + '".', 'ok'); }
  catch (er) { if (er.message !== 'session') toast('Teleport failed: ' + er.message, 'err'); }
}
function hologramMenu(id, anchor, hint, x, y) {
  const hg = workH(id); if (!hg) return;
  const e = S.drafts[id]; const can = (S.st.user && S.st.user.can) || {};
  const items = [
    id === S.sel ? null : { label: 'Open', icon: 'eye', run: () => selectId(id) },
    { label: hg.enabled ? 'Disable' : 'Enable', icon: 'toggle', run: () => bulkEnable([id], !hg.enabled) },
    { label: 'Rename...', icon: 'edit', sc: 'F2', run: () => doRename(id), disabled: (!can.rename && !(e && e.isNew)) || !!hg.temporary },
    { label: 'Clone...', icon: 'copy', run: () => doClone(id), disabled: !can.clone && can.create === false },
    { label: 'Teleport to it', icon: 'tp', run: () => doTeleport(id), disabled: !!(S.st.user && S.st.user.console) || !!(e && e.isNew) },
    { label: 'Export as YAML...', icon: 'download', run: () => exportDialog(id) },
    '-'
  ].filter(Boolean);
  if (e && entryChanged(e) && !e.isNew) items.push({ label: 'Discard changes', icon: 'undo', run: () => revertId(id) });
  if (e && e.deleted) items.push({ label: 'Restore (unmark deletion)', icon: 'undo', run: () => restoreDeleted(id) });
  else items.push({ label: 'Delete...', icon: 'trash', danger: true, run: () => deleteIds([id]), disabled: can.delete === false });
  if (hint === 'rename') { doRename(id); return; }
  if (anchor) menuAt(anchor, items); else ctxMenu(x, y, items);
}

/* ---- import / export ---- */
function copyText(text, ta) {
  const done = () => toast('Copied to the clipboard.', 'ok', 2500);
  const fallback = () => { try { ta.focus(); ta.select(); document.execCommand('copy'); done(); } catch (e) { toast('Could not copy. Select the text and press Ctrl+C.', 'warn'); } };
  if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(text).then(done, fallback); else fallback();
}
function exportDialog(id) {
  const hg = workH(id); if (!hg) return;
  const ta = h('textarea', { class: 'inp mono', rows: 18, readOnly: true, spellcheck: 'false', style: 'white-space:pre;overflow:auto' });
  ta.value = toYaml(hg);
  dialog({ title: 'Export "' + hg.name + '" as DecentHolograms YAML', cls: 'wide', body: h('div', null, h('p', { class: 'hint', style: 'margin-top:0' }, 'This is the content of holograms/' + hg.name + '.yml. Save it under that file name, or paste it into the Import dialog of another editor.'), ta),
    buttons: [{ label: 'Close' }, { label: 'Copy to clipboard', kind: 'primary', run: () => { copyText(ta.value, ta); return false; } }] });
}
function importDialog() {
  const ta = h('textarea', { class: 'inp mono', rows: 16, spellcheck: 'false', placeholder: 'location: world:0.500:64.0:0.500\nenabled: true\npages:\n- lines:\n  - content: "Hello"\n    height: 0.3\n  actions: {}', style: 'white-space:pre;overflow:auto' });
  const name = h('input', { class: 'inp', value: uniqueName('imported'), spellcheck: 'false' });
  const err = h('div', { class: 'ferr' });
  const paste = async () => { try { ta.value = await navigator.clipboard.readText(); } catch (e) { toast('Your browser did not allow clipboard access. Paste with Ctrl+V instead.', 'warn'); } };
  const go = () => {
    err.textContent = '';
    const m = nameCheck(null)(name.value.trim()); if (m) { err.textContent = 'Name: ' + m; return false; }
    try {
      const hg = yamlToHologram(ta.value, name.value.trim(), S.st.defaults);
      transact(() => addNewEntry(hg), { full: true });
      toast('Imported "' + hg.name + '" as a draft. Review it, then apply.', 'ok'); return true;
    } catch (e) { err.textContent = e.message; return false; }
  };
  dialog({ title: 'Import hologram from YAML', cls: 'wide', body: h('div', null,
    h('div', { class: 'fld', style: 'margin-bottom:10px;max-width:300px' }, h('label', null, 'Name of the new hologram'), name),
    h('div', { class: 'fld' }, h('label', null, 'Hologram file content', h('button', { class: 'btn sm ghost right', onclick: paste }, 'Paste from clipboard')), ta), err),
  buttons: [{ label: 'Cancel' }, { label: 'Create draft', kind: 'primary', run: go }] });
}

/* ---- help ---- */
function showHelp() {
  const rows = [['Ctrl+Z / Ctrl+Y', 'Undo and redo (Ctrl+Shift+Z also redoes)'], ['Ctrl+S', 'Review and apply your changes'], ['/', 'Search the hologram list'], ['?', 'Show this help'], ['Esc', 'Close a sheet, menu or popover'],
    ['Alt+Up / Alt+Down', 'Move the focused line or action'], ['Ctrl+D', 'Duplicate the focused line'], ['Ctrl+B / Ctrl+I / Ctrl+U', 'Insert &l, &o or &n in a text line'], ['Ctrl+Enter', 'Apply, while reviewing'], ['F2', 'Rename the focused hologram'], ['Arrow keys', 'Move between holograms, pages and menu items'], ['Space', 'Tick the focused hologram for bulk actions'], ['Menu key / Shift+F10', 'Open the actions menu of the focused hologram']];
  dialog({ title: 'Keyboard shortcuts', cls: 'wide', body: h('div', null,
    h('table', { class: 'sc' }, rows.map(r => h('tr', null, h('td', null, r[0].split(' / ').map((k, i) => [i ? ' / ' : '', h('span', { class: 'kbd' }, k)])), h('td', null, r[1])))),
    h('p', { class: 'hint' }, 'To end your editor login, run /web disconnect decentholograms in the game. Everything you change is a draft in this browser tab until you apply it. Drafts survive a reload. The server checks every change against your permissions. The editor follows your device for light or dark mode, and for reduced motion and contrast.')),
  buttons: [{ label: 'Done', kind: 'primary' }] });
}

/* ===================== editor view ===================== */
let lastRenderedId = null;
function renderMain() {
  const m = $('#main'); const keep = lastRenderedId === S.sel ? m.scrollTop : 0;
  const fa = document.activeElement; let fkey = null;
  if (fa && m.contains(fa) && lastRenderedId === S.sel) { const w = fa.closest('[data-p]'); if (w) fkey = { p: w.getAttribute('data-p'), tag: fa.tagName.toLowerCase(), type: fa.getAttribute('type'), lbl: fa.getAttribute('aria-label') }; }
  clear(m);
  if (!S.loaded) { m.appendChild(h('div', { class: 'boot' }, h('div', { class: 'skeleton sk-title' }), h('div', { class: 'skeleton sk-card' }), h('div', { class: 'skeleton sk-card' }))); return; }
  const id = S.sel; const hg = id && workH(id);
  lastRenderedId = id;
  if (!hg) { renderWelcome(m); return; }
  m.appendChild(buildEditor(id, hg));
  renderActions(id);
  m.scrollTop = keep;
  markDirty(); refreshErrors(); renderPreview(false); renderEdHeadState();
  if (S.focusNext) { const f = $(S.focusNext, m); S.focusNext = null; if (f) { f.focus(); if (f.select && f.tagName === 'INPUT' && f.type !== 'checkbox') f.select(); } }
  else if (fkey) {
    const w = $('[data-p="' + fkey.p.replace(/"/g, '\\"') + '"]', m);
    if (w) { const cand = w.matches(fkey.tag) ? [w] : $$(fkey.tag, w); const f = cand.find(x => x.getAttribute('aria-label') === fkey.lbl && x.getAttribute('type') === fkey.type) || cand[0]; if (f) f.focus({ preventScroll: true }); }
  }
}
function renderWelcome(m) {
  const items = listItems(); const lines = items.reduce((a, it) => a + it.h.pages.reduce((b, p) => b + p.lines.length, 0), 0);
  m.appendChild(h('div', { class: 'welcome' },
    h('h1', null, 'Hologram editor'),
    h('p', { class: 'mut' }, 'Choose a hologram from the list, or create a new one. Your changes stay drafts until you review and apply them.'),
    h('div', { class: 'stats' },
      h('div', { class: 'stat' }, h('b', null, items.length), h('span', null, 'Holograms')),
      h('div', { class: 'stat' }, h('b', null, items.filter(i => i.h.enabled).length), h('span', null, 'Enabled')),
      h('div', { class: 'stat' }, h('b', null, lines), h('span', null, 'Lines')),
      h('div', { class: 'stat' }, h('b', null, S.st.server.worlds.length), h('span', null, 'Worlds'))),
    h('div', { class: 'row wrap' }, h('button', { class: 'btn primary', onclick: newHologram }, icon('plus'), 'New hologram'), h('button', { class: 'btn', onclick: importDialog }, icon('upload'), 'Import YAML'), h('button', { class: 'btn', onclick: showHelp }, icon('help'), 'Shortcuts'))));
}

/* ---- field factories ---- */
function labelOf(text, help) {
  return h('label', null, text, help ? h('button', { class: 'info', type: 'button', title: help, 'aria-label': 'About ' + text.toLowerCase(),
    onclick: ev => { ev.preventDefault(); popover(ev.currentTarget, h('div', { style: 'max-width:18rem' }, h('h4', null, text), h('div', { class: 'hint' }, help))); } }, 'i') : null);
}
function fInput(id, path, label, o) {
  o = o || {}; const hg = workH(id); const val = getp(hg, path);
  const isNum = o.type === 'num' || o.type === 'int';
  const inp = h('input', {
    class: 'inp' + (o.mono ? ' mono' : ''), type: isNum ? 'number' : 'text', step: o.step || (o.type === 'int' ? '1' : 'any'), min: o.min, max: o.max, list: o.list, placeholder: o.ph, spellcheck: 'false', 'aria-label': label, autocomplete: 'off',
    value: val === undefined || val === null ? '' : String(val),
    oninput: () => {
      let v = inp.value;
      if (isNum) { if (v.trim() === '' || !isFinite(Number(v))) { inp.classList.add('has-err'); return; } v = Number(v); }
      inp.classList.remove('has-err');
      mutate(id, x => setp(x, path, v), { key: id + path });
    }
  });
  return h('div', { class: 'fld', 'data-p': path }, labelOf(label, o.help), inp, o.hint ? h('div', { class: 'hint' }, o.hint) : null);
}
function fSelect(id, path, label, opts, o) {
  o = o || {}; const val = getp(workH(id), path);
  const sel = h('select', { class: 'sel-in', 'aria-label': label, onchange: () => { const v = o.num ? Number(sel.value) : sel.value; mutate(id, x => setp(x, path, v), { key: id + path, full: !!o.full }); } },
    opts.map(([v, l]) => h('option', { value: v, selected: String(v) === String(val) }, l)));
  return h('div', { class: 'fld', 'data-p': path }, labelOf(label, o.help), sel);
}
function fSwitch(id, path, label, hint) {
  const val = !!getp(workH(id), path);
  const cb = h('input', { type: 'checkbox', role: 'switch', checked: val, onchange: () => mutate(id, x => setp(x, path, cb.checked), { full: path === 'enabled' }) });
  return h('label', { class: 'sw srow', 'data-p': path }, h('span', { class: 'ltxt' }, h('span', { class: 'lt' }, label), hint ? h('span', { class: 'ls', style: 'display:block' }, hint) : null), cb, h('span', { class: 'track' }));
}
function fFlags(id, path, label) {
  const flags = (S.st.catalog.flags || []);
  const help = h('div', { class: 'flaghelp', 'aria-live': 'polite' }, 'Point at a flag to see what it does.');
  const wrap = h('div', { class: 'fld stack', 'data-p': path }, h('label', null, label), null, help);
  const chips = h('div', { class: 'row wrap flags', role: 'group', 'aria-label': label }, flags.map(f => {
    const on = (getp(workH(id), path) || []).includes(f.name);
    const b = h('button', { class: 'flag' + (on ? ' on' : ''), type: 'button', 'aria-pressed': on ? 'true' : 'false', title: f.help || FLAG_HELP[f.name] || '',
      onmouseenter: () => { help.textContent = f.name + ': ' + (f.help || FLAG_HELP[f.name] || ''); }, onfocus: () => { help.textContent = f.name + ': ' + (f.help || FLAG_HELP[f.name] || ''); },
      onclick: () => {
        mutate(id, x => { const a = getp(x, path); const i = a.indexOf(f.name); if (i >= 0) a.splice(i, 1); else a.push(f.name); });
        const now = getp(workH(id), path).includes(f.name); b.classList.toggle('on', now); b.setAttribute('aria-pressed', now ? 'true' : 'false');
      } }, icon(on ? 'check' : 'plus', 12), f.name);
    return b;
  }));
  wrap.replaceChild(chips, wrap.children[1]);
  return wrap;
}
function normYaw(v) { v = ((v % 360) + 360) % 360; return v > 180 ? v - 360 : v; }
function fFacing(id) {
  const yaw = workH(id).facing;
  const svg = svgEl('svg', { viewBox: '-50 -50 100 100', class: 'dial', role: 'slider', 'aria-label': 'Facing dial', 'aria-valuemin': -180, 'aria-valuemax': 180, 'aria-valuenow': Math.round(normYaw(yaw)), 'aria-orientation': 'horizontal', tabindex: '0' });
  svg.appendChild(svgEl('circle', { r: 44, class: 'ring' }));
  [['N', 0, -33], ['S', 0, 33], ['W', -33, 0], ['E', 33, 0]].forEach(([t, x, y]) => { const tx = svgEl('text', { x, y }); tx.textContent = t; svg.appendChild(tx); });
  const needle = svgEl('line', { x1: 0, y1: 0, x2: 0, y2: 0, class: 'needle' }); const tip = svgEl('circle', { r: 5, class: 'tip', cx: 0, cy: 0 });
  svg.appendChild(needle); svg.appendChild(tip);
  const setNeedle = v => { svg.setAttribute('aria-valuenow', Math.round(normYaw(v))); const r = v * Math.PI / 180, x = -Math.sin(r) * 22, y = Math.cos(r) * 22; needle.setAttribute('x2', x); needle.setAttribute('y2', y); tip.setAttribute('cx', x); tip.setAttribute('cy', y); };
  setNeedle(yaw);
  const num = h('input', { class: 'inp', type: 'number', step: 'any', value: String(yaw), 'aria-label': 'Facing in degrees', style: 'width:90px' });
  function syncQuick() { const f = workH(id).facing; $$('.seg button', svg.parentNode).forEach((b, i) => b.setAttribute('aria-pressed', Math.abs(normYaw(f - quick[i][1])) < 0.01 ? 'true' : 'false')); }
  const set = (v, key) => { v = Math.round(normYaw(v) * 100) / 100; num.value = String(v); setNeedle(v); mutate(id, x => { x.facing = v; }, { key: key || (id + 'facing') }); syncQuick(); };
  num.addEventListener('input', () => { const v = Number(num.value); if (num.value.trim() === '' || !isFinite(v)) { num.classList.add('has-err'); return; } num.classList.remove('has-err'); setNeedle(v); mutate(id, x => { x.facing = v; }, { key: id + 'facing' }); });
  const fromPt = ev => { const r = svg.getBoundingClientRect(); const dx = ev.clientX - (r.left + r.width / 2), dy = ev.clientY - (r.top + r.height / 2); let v = Math.atan2(-dx, dy) * 180 / Math.PI; if (ev.shiftKey) v = Math.round(v / 15) * 15; set(v, id + 'facing-drag'); };
  svg.addEventListener('pointerdown', ev => { svg.setPointerCapture(ev.pointerId); fromPt(ev); const mv = e2 => fromPt(e2); const up = () => { svg.removeEventListener('pointermove', mv); svg.removeEventListener('pointerup', up); }; svg.addEventListener('pointermove', mv); svg.addEventListener('pointerup', up); });
  svg.addEventListener('keydown', ev => { const st = ev.shiftKey ? 15 : 1; if (ev.key === 'ArrowLeft' || ev.key === 'ArrowDown') { ev.preventDefault(); set(workH(id).facing - st, id + 'facing-key'); } if (ev.key === 'ArrowRight' || ev.key === 'ArrowUp') { ev.preventDefault(); set(workH(id).facing + st, id + 'facing-key'); } });
  const quick = [['S', 0], ['W', 90], ['N', 180], ['E', -90]];
  const nearest = v => { const k = normYaw(v); return quick.find(q => Math.abs(normYaw(q[1] - k)) < 0.01) ? 1 : 0; };
  void nearest;
  return h('div', { class: 'fld stack', 'data-p': 'facing' }, labelOf('Facing', 'Yaw in degrees: 0 faces south, 90 west, 180 north, -90 east. Drag the dial (hold Shift to snap to 15 degrees).'),
    h('div', { class: 'face' }, svg, h('div', { class: 'fld' }, h('div', { class: 'row' }, num,
      h('div', { class: 'seg', role: 'group', 'aria-label': 'Quick facing' }, quick.map(([l, v]) => h('button', { type: 'button', title: l + ' = ' + v + ' degrees', 'aria-pressed': Math.abs(normYaw(workH(id).facing - v)) < 0.01 ? 'true' : 'false', onclick: () => { set(v, null); } }, l)))),
      h('div', { class: 'hint' }, 'South 0, west 90, north 180, east -90'))));
}

function buildEditor(id, hg) {
  const e = S.drafts[id];
  const root = h('div', { class: 'ed' });
  const can = (S.st.user && S.st.user.can) || {};
  root.appendChild(h('div', { class: 'ed-head' },
    h('h1', { id: 'edtitle' }, h('span', null, hg.name), h('span', { id: 'edbadges', class: 'row' })),
    h('div', { class: 'spacer' }),
    h('button', { class: 'btn', id: 'revertbtn', onclick: () => revertId(id) }, icon('undo'), 'Discard changes'),
    h('button', { class: 'btn tint', onclick: () => doTeleport(id), disabled: !!(S.st.user && S.st.user.console) || !!(e && e.isNew), title: 'Teleport yourself to this hologram' }, icon('tp'), 'Teleport'),
    h('button', { class: 'btn', onclick: () => exportDialog(id), title: 'Export as DecentHolograms YAML' }, icon('download'), h('span', { class: 'hide-sm' }, 'Export')),
    h('button', { class: 'btn icon', 'aria-label': 'More actions', title: 'More actions', 'aria-haspopup': 'menu', onclick: ev => hologramMenu(id, ev.currentTarget) }, icon('more', 18))));
  root.appendChild(h('div', { id: 'banners' }));
  const left = h('div', { class: 'ed-main' });
  left.appendChild(overviewCard(id, hg));
  left.appendChild(pagesCard(id));
  left.appendChild(h('div', { id: 'actions-card' }));
  const side = h('div', { class: 'ed-side' }, h('div', { class: 'pv', id: 'pv' }), h('div', { class: 'clickp', id: 'clickp' }));
  root.appendChild(h('div', { class: 'ed-cols' }, left, side));
  return root;
}
function renderEdHeadState() {
  const id = S.sel, hg = id && workH(id); const t = $('#edtitle'); if (!t || !hg) return;
  const e = S.drafts[id];
  t.firstChild.textContent = hg.name;
  const b = clear($('#edbadges'));
  if (e && e.isNew) b.appendChild(h('span', { class: 'chip ok' }, 'new'));
  if (e && e.deleted) b.appendChild(h('span', { class: 'chip err' }, 'marked for deletion'));
  if (hg.temporary) b.appendChild(h('span', { class: 'chip acc', title: 'Not saved to a file; gone after a restart' }, 'temporary'));
  if (!hg.enabled) b.appendChild(h('span', { class: 'chip warn' }, 'disabled'));
  if (e && entryChanged(e) && !e.isNew && !e.deleted) b.appendChild(h('span', { class: 'chip warn' }, 'modified'));
  const rb = $('#revertbtn'); if (rb) rb.style.display = e && entryChanged(e) && !e.isNew ? '' : 'none';
}
function card(title, sub, body, o) {
  o = o || {};
  const c = h('section', { class: 'card' + (o.collapsed ? ' collapsed' : '') });
  const toggle = () => { const x = c.classList.toggle('collapsed'); hd.setAttribute('aria-expanded', x ? 'false' : 'true'); };
  const hd = h('div', { class: 'card-h' + (o.collapsible ? ' click' : ''), role: o.collapsible ? 'button' : null, tabindex: o.collapsible ? '0' : null, 'aria-expanded': o.collapsible ? (o.collapsed ? 'false' : 'true') : null,
    onclick: o.collapsible ? toggle : null, onkeydown: o.collapsible ? ev => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); toggle(); } } : null },
    o.collapsible ? icon('chev') : null, o.icon ? icon(o.icon) : null, title, sub ? h('span', { class: 'sub' }, sub) : null, h('span', { class: 'spacer' }), o.extra || null);
  if (o.collapsible) hd.firstChild.classList.add('chev');
  c.appendChild(hd); c.appendChild(h('div', { class: 'card-b' }, body));
  return c;
}
function overviewCard(id, hg) {
  const L = limits(), worlds = S.st.server.worlds.slice();
  if (hg.location.world && !worlds.includes(hg.location.world)) worlds.push(hg.location.world);
  const body = h('div', { class: 'ovw' },
    h('div', { class: 'glist' },
      fInput(id, 'name', 'Name', { mono: true, help: 'File name of the hologram. Letters, digits, - and _.' }),
      fSelect(id, 'location.world', 'World', worlds.map(w => [w, w + (S.st.server.worlds.includes(w) ? '' : ' (not loaded)')])),
      fSwitch(id, 'enabled', 'Enabled', 'Players only see enabled holograms.'),
      fSwitch(id, 'downOrigin', 'Down origin', 'The position is the bottom of the hologram instead of the top.')),
    h('div', { class: 'glist' },
      h('div', { class: 'lrow' }, h('div', { class: 'ltxt', style: 'flex:0 0 32%' }, h('div', { class: 'lt' }, 'Position'), h('div', { class: 'ls' }, '0.5 is the middle of a block')),
        h('div', { class: 'pos3', style: 'flex:1' },
          fInput(id, 'location.x', 'X', { type: 'num', step: '0.5' }),
          fInput(id, 'location.y', 'Y', { type: 'num', step: '0.5' }),
          fInput(id, 'location.z', 'Z', { type: 'num', step: '0.5' }))),
      fFacing(id),
      fInput(id, 'permission', 'Permission', { mono: true, ph: 'Everyone', hint: 'Only players with this permission see the hologram.' })),
    h('div', { class: 'glist' },
      fInput(id, 'displayRange', 'Display range', { type: 'int', min: L.displayRange[0], max: L.displayRange[1], hint: 'Blocks, ' + L.displayRange[0] + ' to ' + L.displayRange[1], help: 'Players closer than this see the hologram.' }),
      fInput(id, 'updateRange', 'Update range', { type: 'int', min: L.updateRange[0], max: L.updateRange[1], hint: 'Blocks, ' + L.updateRange[0] + ' to ' + L.updateRange[1], help: 'Placeholders and animations update only for players this close.' }),
      fInput(id, 'updateInterval', 'Update interval', { type: 'int', min: L.updateInterval[0], max: L.updateInterval[1], hint: 'Ticks, 20 is one second', help: 'How often placeholders refresh.' })),
    h('div', { class: 'glist' }, fFlags(id, 'flags', 'Flags')));
  return card('Overview', null, body, { collapsible: true });
}

/* ---- pages and lines ---- */
function pagesCard(id) {
  const hg = workH(id); const wrap = h('section', { class: 'card' });
  const tabs = h('div', { class: 'tabs', role: 'tablist', id: 'tabs', 'aria-label': 'Pages' });
  hg.pages.forEach((p, i) => {
    const on = i === S.page;
    const t = h('button', { class: 'tab' + (on ? ' on' : ''), role: 'tab', id: 'tab-' + i, 'aria-selected': on ? 'true' : 'false', 'aria-controls': 'lines-panel', tabindex: on ? '0' : '-1', 'data-pi': i, title: 'Page ' + (i + 1) + ' (drag to reorder)',
      'aria-label': 'Page ' + (i + 1) + ', ' + p.lines.length + (p.lines.length === 1 ? ' line' : ' lines'),
      onclick: ev => { S.page = i; S.hlLine = -1; if (ev.detail === 0) S.focusNext = '#tabs .tab.on'; renderMain(); },
      onkeydown: ev => {
        const n = hg.pages.length; let to = -1;
        if (ev.key === 'ArrowRight') to = (i + 1) % n; else if (ev.key === 'ArrowLeft') to = (i - 1 + n) % n; else if (ev.key === 'Home') to = 0; else if (ev.key === 'End') to = n - 1;
        if (to >= 0) { ev.preventDefault(); S.page = to; S.hlLine = -1; S.focusNext = '#tabs .tab.on'; renderMain(); }
        else if (ev.key === 'ContextMenu' || (ev.shiftKey && ev.key === 'F10')) { ev.preventDefault(); pageMenu(id, i, null, null, t); }
      },
      oncontextmenu: ev => { ev.preventDefault(); pageMenu(id, i, ev.clientX, ev.clientY); } },
      'Page ' + (i + 1), h('span', { class: 'n' }, p.lines.length));
    sortable(t, { kind: 'page', group: 'pages', index: i, handle: t, horizontal: true, mouseOnly: true, label: () => 'Page ' + (i + 1), move: (from, to) => movePage(id, from, to) });
    tabs.appendChild(t);
  });
  const bar = h('div', { class: 'pagesbar' }, tabs,
    h('button', { class: 'btn sm tint', title: 'Add a page', onclick: () => { mutate(id, x => { if (x.pages.length >= limits().maxPages) return; x.pages.push({ lines: [newLine('text')], actions: { LEFT: [], RIGHT: [], SHIFT_LEFT: [], SHIFT_RIGHT: [] } }); }, { full: true }); S.page = workH(id).pages.length - 1; renderMain(); } }, icon('plus', 14), 'Page'),
    h('span', { class: 'spacer' }),
    h('button', { class: 'btn sm ghost', title: 'Page menu', 'aria-haspopup': 'menu', onclick: ev => pageMenu(id, S.page, null, null, ev.currentTarget) }, icon('more', 14), 'Page menu'));
  wrap.appendChild(bar);
  const body = h('div', { class: 'card-b', id: 'lines-panel', role: 'tabpanel', 'aria-labelledby': 'tab-' + S.page }); body.appendChild(buildLines(id, S.page));
  wrap.appendChild(body);
  return wrap;
}
function pageMenu(id, pi, x, y, anchor) {
  const hg = workH(id); const n = hg.pages.length;
  const items = [
    { label: 'Duplicate page', icon: 'copy', run: () => { mutate(id, v => { v.pages.splice(pi + 1, 0, clone(v.pages[pi])); }, { full: true }); S.page = pi + 1; renderMain(); } },
    { label: 'Move left', icon: 'left', disabled: pi === 0, run: () => movePage(id, pi, pi - 1) },
    { label: 'Move right', icon: 'right', disabled: pi >= n - 1, run: () => movePage(id, pi, pi + 1) },
    '-',
    { label: 'Delete page', icon: 'trash', danger: true, disabled: n <= 1, run: async () => { const ok = hg.pages[pi].lines.length < 2 || await confirmDlg('Delete page ' + (pi + 1) + '?', 'The page and its ' + hg.pages[pi].lines.length + ' lines are removed from the draft.', 'Delete page', true); if (!ok) return; mutate(id, v => { v.pages.splice(pi, 1); }, { full: true }); } }
  ];
  if (anchor) menuAt(anchor, items); else ctxMenu(x, y, items);
}
function movePage(id, from, to) {
  if (from === to || to < 0) return;
  mutate(id, x => { const [p] = x.pages.splice(from, 1); x.pages.splice(to, 0, p); }, { full: true });
  S.page = to; renderMain();
}
function buildLines(id, pi) {
  const hg = workH(id); const page = hg.pages[pi];
  const box = h('div', null);
  const list = h('div', { class: 'lines', id: 'lines' });
  if (!page.lines.length) list.appendChild(h('div', { class: 'empty' }, icon('text', 34), h('h3', null, 'No lines on this page'), h('div', null, 'Players do not see empty pages. Add a line below.')));
  page.lines.forEach((l, li) => list.appendChild(lineRow(id, pi, li)));
  box.appendChild(list);
  const addBtn = (t, ic, label) => h('button', { class: 'btn tint', onclick: () => addLine(id, pi, t) }, icon(ic), label);
  box.appendChild(h('div', { class: 'add-row wrap' },
    addBtn('text', 'text', 'Text line'), addBtn('icon', 'image', 'Icon'), addBtn('head', 'head', 'Head'), addBtn('smallhead', 'head', 'Small head'), addBtn('entity', 'mob', 'Entity')));
  return box;
}
function addLine(id, pi, type, at) {
  if (workH(id).pages[pi].lines.length >= limits().maxLines) { toast('A page holds at most ' + limits().maxLines + ' lines.', 'warn'); return; }
  const nl = newLine(type);
  mutate(id, x => { const ls = x.pages[pi].lines; ls.splice(at === undefined ? ls.length : at, 0, nl); }, { full: true });
  const idx = at === undefined ? workH(id).pages[pi].lines.length - 1 : at;
  S.focusNext = '[data-p="pages[' + pi + '].lines[' + idx + '].content"] input, [data-p="pages[' + pi + '].lines[' + idx + '].content"]';
  renderMain();
}
function moveLine(id, pi, from, to) {
  const n = workH(id).pages[pi].lines.length; to = clamp(to, 0, n - 1); if (from === to) return;
  mutate(id, x => { const ls = x.pages[pi].lines; const [l] = ls.splice(from, 1); ls.splice(to, 0, l); }, { full: true });
}
function lineTypeIcon(t) { return { text: 'text', icon: 'image', head: 'head', smallhead: 'head', entity: 'mob' }[t]; }
const TYPE_LABEL = { text: 'Text', icon: 'Icon', head: 'Head', smallhead: 'Small head', entity: 'Entity' };
function convertLine(id, pi, li, type) {
  mutate(id, x => {
    const l = x.pages[pi].lines[li]; const old = lineType(l.content); const d = S.st.defaults.height;
    const nl = newLine(type);
    if (old !== 'text' && type !== 'text' && type !== 'entity' && old !== 'entity') { const it = parseItem(lineBody(l.content)); l.content = buildItem(type, it); } else l.content = nl.content;
    if (l.height === (d[old] !== undefined ? d[old] : l.height) || old === 'entity') l.height = nl.height;
  }, { full: true });
}
function lineRow(id, pi, li) {
  const hg = workH(id); const l = hg.pages[pi].lines[li]; const base = 'pages[' + pi + '].lines[' + li + ']';
  const type = lineType(l.content);
  const detail = h('div', { class: 'detail' },
    h('div', { class: 'grid g4' },
      fInput(id, base + '.height', 'Height', { type: 'num', step: '0.05', min: limits().lineHeight[0], max: limits().lineHeight[1], hint: 'Space below the line, blocks. Default ' + (S.st.defaults.height[type] !== undefined ? S.st.defaults.height[type] : '-'), help: 'Vertical distance to the next line.' }),
      fInput(id, base + '.offsetX', 'Offset X', { type: 'num', step: '0.05', min: limits().lineOffset[0], max: limits().lineOffset[1], hint: 'Sideways shift' }),
      fInput(id, base + '.offsetZ', 'Offset Z', { type: 'num', step: '0.05', min: limits().lineOffset[0], max: limits().lineOffset[1], hint: 'Forward shift' }),
      fInput(id, base + '.permission', 'Line permission', { mono: true, ph: 'none', hint: 'Only visible with this permission' })),
    h('div', { class: 'grid g4', style: 'margin-top:10px' }, lineFacingField(id, base, l)),
    h('div', { style: 'margin-top:10px' }, fFlags(id, base + '.flags', 'Line flags')));
  const row = h('div', { class: 'line' + (S.hlLine === li ? ' hl' : ''), 'data-li': li, 'data-p': base });
  const detailsBtn = h('button', { class: 'btn ghost icon sm', title: 'Height, offsets, permission and flags', 'aria-label': 'Line details', 'aria-expanded': 'false', onclick: () => { const o = row.classList.toggle('open'); detailsBtn.setAttribute('aria-expanded', o ? 'true' : 'false'); } }, icon('chev'));
  const handle = h('button', { class: 'handle', type: 'button', title: 'Drag to reorder (Alt+Up or Alt+Down)', 'aria-label': 'Reorder line ' + (li + 1) + '. Drag, or press Alt and an arrow key.', onkeydown: ev => { if (ev.altKey && (ev.key === 'ArrowUp' || ev.key === 'ArrowDown')) { ev.preventDefault(); ev.stopPropagation(); const to = li + (ev.key === 'ArrowUp' ? -1 : 1); S.focusNext = '.line[data-li="' + clamp(to, 0, hg.pages[pi].lines.length - 1) + '"] .handle'; moveLine(id, pi, li, to); } } }, icon('grip'));
  const typeBtn = h('button', { class: 'ltype', title: TYPE_LABEL[type] + ' line. Click to change the type.', 'aria-label': 'Line type: ' + TYPE_LABEL[type], onclick: ev => menuAt(ev.currentTarget, ['text', 'icon', 'head', 'smallhead', 'entity'].map(t => ({ label: TYPE_LABEL[t], icon: lineTypeIcon(t), disabled: t === type, run: () => convertLine(id, pi, li, t) }))) }, icon(lineTypeIcon(type)));
  const n = hg.pages[pi].lines.length;
  const dup = () => mutate(id, x => { const ls = x.pages[pi].lines; ls.splice(li + 1, 0, clone(ls[li])); }, { full: true });
  const acts = h('div', { class: 'lacts' },
    detailsBtn,
    h('button', { class: 'btn ghost icon sm', title: 'Insert a line below', 'aria-label': 'Insert line below', 'aria-haspopup': 'menu', onclick: ev => menuAt(ev.currentTarget, ['text', 'icon', 'head', 'smallhead', 'entity'].map(t => ({ label: 'Insert ' + TYPE_LABEL[t].toLowerCase() + ' below', icon: lineTypeIcon(t), run: () => addLine(id, pi, t, li + 1) }))) }, icon('plus')),
    h('button', { class: 'btn ghost icon sm', title: 'More', 'aria-label': 'Line actions', 'aria-haspopup': 'menu', onclick: ev => menuAt(ev.currentTarget, [
      { label: 'Duplicate', icon: 'copy', sc: 'Ctrl+D', run: dup },
      { label: 'Move up', icon: 'up', sc: 'Alt+\u2191', disabled: li === 0, run: () => moveLine(id, pi, li, li - 1) },
      { label: 'Move down', icon: 'down', sc: 'Alt+\u2193', disabled: li >= n - 1, run: () => moveLine(id, pi, li, li + 1) },
      '-',
      { label: 'Delete line', icon: 'trash', danger: true, run: () => mutate(id, x => { x.pages[pi].lines.splice(li, 1); }, { full: true }) }]) }, icon('more')));
  let content;
  if (type === 'text') content = textEditor(id, base, row);
  else if (type === 'entity') content = entityEditor(id, base);
  else content = itemEditor(id, base, type);
  row.appendChild(h('div', { class: 'line-main' }, handle, typeBtn, h('div', { class: 'lbody' }, content), acts));
  row.appendChild(detail);
  row.addEventListener('keydown', ev => {
    if (ev.altKey && ev.key === 'ArrowUp') { ev.preventDefault(); S.focusNext = '.line[data-li="' + (li - 1) + '"] .inp'; moveLine(id, pi, li, li - 1); }
    else if (ev.altKey && ev.key === 'ArrowDown') { ev.preventDefault(); S.focusNext = '.line[data-li="' + (li + 1) + '"] .inp'; moveLine(id, pi, li, li + 1); }
    else if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'd') { ev.preventDefault(); mutate(id, x => { const ls = x.pages[pi].lines; ls.splice(li + 1, 0, clone(ls[li])); }, { full: true }); }
  });
  sortable(row, { kind: 'line', group: 'lines:' + pi, index: li, handle, label: () => plainText(l.content) || TYPE_LABEL[type] + ' line', move: (from, to) => moveLine(id, pi, from, to) });
  return row;
}
function lineFacingField(id, base, l) {
  const inp = h('input', { class: 'inp', type: 'number', step: 'any', value: l.facing === undefined ? '' : String(l.facing), placeholder: 'same as hologram', 'aria-label': 'Line facing',
    oninput: () => { const raw = inp.value.trim(); if (raw !== '' && !isFinite(Number(raw))) { inp.classList.add('has-err'); return; } inp.classList.remove('has-err'); mutate(id, x => { const ln = getp(x, base); if (raw === '') delete ln.facing; else ln.facing = Number(raw); }, { key: id + base + 'facing' }); } });
  return h('div', { class: 'fld', 'data-p': base + '.facing' }, labelOf('Own facing', 'Optional yaw for this line only. Empty uses the hologram facing.'), inp, h('div', { class: 'hint' }, 'Degrees, optional'));
}
function entityEditor(id, base) {
  const l = getp(workH(id), base); const cur = lineBody(l.content).toUpperCase();
  const types = S.st.catalog.entityTypes.slice(); if (cur && !types.includes(cur)) types.unshift(cur);
  const sel = h('select', { class: 'sel-in', 'aria-label': 'Entity type', onchange: () => mutate(id, x => { setp(x, base + '.content', '#ENTITY: ' + sel.value); }, { key: id + base }) }, types.map(t => h('option', { value: t, selected: t === cur }, t)));
  const browse = h('button', { class: 'btn sm tint', type: 'button', title: 'Browse mobs with pictures', onclick: ev => { if (!mcReady()) { assetsPop(ev.currentTarget); return; } iconPicker(ev.currentTarget, 'entity', sel.value, n => { sel.value = n.toUpperCase(); sel.dispatchEvent(new Event('change')); }); } }, icon('search', 14), 'Browse');
  return h('div', { class: 'fld', 'data-p': base + '.content' }, h('div', { class: 'pickrow' }, sel, browse), h('div', { class: 'hint' }, 'A mob that stands in the hologram (no AI). Only types the server supports are listed.'));
}
function itemEditor(id, base, type) {
  const l = getp(workH(id), base); const it = parseItem(lineBody(l.content));
  const write = () => mutate(id, x => { setp(x, base + '.content', buildItem(type, it)); }, { key: id + base });
  const mat = h('input', { class: 'inp mono', list: 'dl-materials', value: it.material, placeholder: 'MATERIAL, e.g. DIAMOND_SWORD', spellcheck: 'false', 'aria-label': 'Item or block', oninput: () => { it.material = mat.value.trim().toUpperCase(); headWrap.style.display = showHead() ? '' : 'none'; write(); } });
  const showHead = () => type !== 'icon' || /PLAYER_HEAD/i.test(it.material) || !!it.head;
  const head = h('input', { class: 'inp mono', value: it.head, placeholder: 'Player name, {player}, Base64 or HEADDATABASE_123', spellcheck: 'false', 'aria-label': 'Head texture', oninput: () => { it.head = head.value.trim(); kind.textContent = 'Detected: ' + headKind(it.head); write(); } });
  const kind = h('div', { class: 'hint' }, 'Detected: ' + headKind(it.head));
  const headWrap = h('div', { class: 'fld', style: showHead() ? '' : 'display:none' }, h('label', null, 'Head texture (PLAYER_HEAD)'), head,
    h('div', { class: 'row wrap' }, h('button', { class: 'pchip', type: 'button', onclick: () => { head.value = '{player}'; head.dispatchEvent(new Event('input')); } }, '{player}'), h('button', { class: 'pchip', type: 'button', onclick: () => { head.value = 'HEADDATABASE_'; head.focus(); head.dispatchEvent(new Event('input')); } }, 'HEADDATABASE_id'), h('button', { class: 'pchip', type: 'button', onclick: () => { head.value = ''; head.dispatchEvent(new Event('input')); } }, 'clear'), kind));
  const nbt = h('input', { class: 'inp mono', value: it.nbt, placeholder: '{CustomModelData:1}  (without braces: CustomModelData:1)', spellcheck: 'false', 'aria-label': 'Item NBT', oninput: () => { it.nbt = nbt.value.trim().replace(/^\{|\}$/g, ''); write(); } });
  const ench = h('input', { type: 'checkbox', role: 'switch', checked: it.enchanted, onchange: () => { it.enchanted = ench.checked; write(); } });
  return h('div', { class: 'itemrow', 'data-p': base + '.content' },
    h('div', { class: 'fld' }, h('label', null, type === 'icon' ? 'Item (spins like a dropped item)' : type === 'head' ? 'Block or item worn on the head' : 'Block or item on a small head'),
      h('div', { class: 'pickrow' }, mat, h('button', { class: 'btn sm tint', type: 'button', title: 'Browse items with pictures', onclick: ev => { if (!mcReady()) { assetsPop(ev.currentTarget); return; } iconPicker(ev.currentTarget, 'item', mat.value, n => { mat.value = n; mat.dispatchEvent(new Event('input')); }); } }, icon('search', 14), 'Browse'))),
    h('div', { class: 'fld' }, h('label', null, 'Options'), h('label', { class: 'sw', style: 'min-height:2rem' }, ench, h('span', { class: 'track' }), h('span', null, 'Enchanted glint'))),
    h('div', { class: 'full' }, headWrap),
    h('div', { class: 'fld full' }, h('label', null, 'Item data (NBT), optional'), nbt));
}

/* ---- text editor with toolbar ---- */
function textEditor(id, base, row) {
  const l = getp(workH(id), base);
  const inp = h('input', { class: 'inp mono', value: l.content, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Line text', 'data-p': base + '.content', placeholder: 'Type text, use & codes, <#rrggbb>, <RAINBOW:0>...',
    oninput: () => mutate(id, x => { setp(x, base + '.content', inp.value); }, { key: id + base }) });
  inp.addEventListener('keydown', ev => {
    if (!(ev.ctrlKey || ev.metaKey)) return; const k = ev.key.toLowerCase();
    const m = { b: '&l', i: '&o', u: '&n' }[k]; if (m && !ev.shiftKey) { ev.preventDefault(); insertCode(inp, m); }
  });
  const sel = () => ({ s: inp.selectionStart, e: inp.selectionEnd });
  const tbBtn = (content, title, run) => h('button', { class: 'tb', type: 'button', title, 'aria-label': title, onmousedown: ev => ev.preventDefault(), onclick: ev => run(ev.currentTarget, sel()) }, content);
  const tools = h('div', { class: 'ltools' },
    tbBtn([icon('palette', 14), 'Colour'], 'Colour codes &0-&f', (b, s) => colourPop(b, inp, s)),
    tbBtn([h('span', { class: 'sw16', style: 'background:linear-gradient(90deg,red,#0f0,#00f)' }), 'Hex'], 'Hex colour <#rrggbb>', (b, s) => hexPop(b, inp, s)),
    h('span', { class: 'tb-sep' }),
    tbBtn(h('b', null, 'B'), 'Bold (&l, Ctrl+B)', (b, s) => insertCode(inp, '&l', s)), tbBtn(h('i', null, 'I'), 'Italic (&o, Ctrl+I)', (b, s) => insertCode(inp, '&o', s)),
    tbBtn(h('u', null, 'U'), 'Underline (&n, Ctrl+U)', (b, s) => insertCode(inp, '&n', s)), tbBtn(h('s', null, 'S'), 'Strikethrough (&m)', (b, s) => insertCode(inp, '&m', s)),
    tbBtn('?k', 'Obfuscated (&k)', (b, s) => insertCode(inp, '&k', s)), tbBtn('&r', 'Reset all formatting (&r)', (b, s) => insertAt(inp, '&r', s)),
    h('span', { class: 'tb-sep' }),
    tbBtn([icon('grad', 14), 'Gradient'], 'Gradient builder', (b, s) => gradientPop(b, inp, s)),
    tbBtn([h('span', { class: 'sw16', style: 'background:linear-gradient(90deg,#f55,#fa5,#ff5,#5f5,#5ff,#55f,#f5f)' }), 'Rainbow'], 'Rainbow with offset', (b, s) => rainbowPop(b, inp, s)),
    tbBtn([icon('wave', 14), 'Animation'], 'Animated text', (b, s) => animPop(b, inp, s)),
    h('span', { class: 'tb-sep' }),
    tbBtn([icon('bracket', 14), 'Replacements'], 'Text replacements such as [x]', (b, s) => replPop(b, inp, s)),
    tbBtn([icon('bolt', 14), 'Placeholders'], '{player}, {page}, %papi%', (b, s) => phPop(b, inp, s)));
  return h('div', null, inp, tools);
}
function insertAt(inp, text, s) { s = s || { s: inp.selectionStart, e: inp.selectionEnd }; inp.focus(); inp.setRangeText(text, s.s, s.e, 'end'); inp.dispatchEvent(new Event('input', { bubbles: true })); }
function insertCode(inp, code, s) {
  s = s || { s: inp.selectionStart, e: inp.selectionEnd }; inp.focus();
  if (s.s !== s.e) { const t = inp.value.slice(s.s, s.e); inp.setRangeText(code + t + '&r', s.s, s.e, 'end'); } else inp.setRangeText(code, s.s, s.e, 'end');
  inp.dispatchEvent(new Event('input', { bubbles: true }));
}
function selectedText(inp, s) { return inp.value.slice(s.s, s.e); }
const hexOf = v => String(v).replace('#', '').toLowerCase();
function colourPop(btn, inp, s) {
  const el = h('div', null, h('h4', null, 'Colour code'), h('div', { class: 'pal' }, MC_COLORS.map(c => h('button', { type: 'button', title: '&' + c[0] + ' ' + c[1], onclick: () => { insertCode(inp, '&' + c[0], s); closePop(); } }, h('span', { class: 'sq', style: 'background:' + c[2] }), h('span', null, c[1], h('br'), h('small', null, '&' + c[0]))))),
    h('div', { class: 'hint', style: 'margin-top:8px' }, 'With selected text the code goes before it and &r after it. A colour code resets bold, italic and the other formats.'));
  popover(btn, el);
}
function hexPop(btn, inp, s) {
  const col = h('input', { type: 'color', value: '#ff8800', 'aria-label': 'Colour' });
  const txt = h('input', { class: 'inp mono', value: '#ff8800', style: 'width:100px', spellcheck: 'false', 'aria-label': 'Hex value' });
  col.addEventListener('input', () => { txt.value = col.value; });
  txt.addEventListener('input', () => { if (/^#?[0-9a-fA-F]{6}$/.test(txt.value.trim())) col.value = '#' + hexOf(txt.value.trim()); });
  const go = () => { const v = txt.value.trim(); if (!/^#?[0-9a-fA-F]{6}$/.test(v)) { txt.classList.add('has-err'); return; } const code = '<#' + hexOf(v) + '>'; if (s.s !== s.e) insertAt(inp, code + selectedText(inp, s) + '&r', s); else insertAt(inp, code, s); closePop(); };
  popover(btn, h('div', null, h('h4', null, 'Hex colour'), h('div', { class: 'row' }, col, txt, h('button', { class: 'btn primary sm', onclick: go }, 'Insert')), h('div', { class: 'hint', style: 'margin-top:6px' }, 'Inserts <#rrggbb>.')));
}
function gradientPop(btn, inp, s) {
  const stops = ['#ff5555', '#5555ff']; const text = h('input', { class: 'inp', value: selectedText(inp, s) || 'Gradient text', 'aria-label': 'Text' });
  const fm = { l: false, o: false, n: false, m: false };
  const list = h('div', { class: 'stops' }); const bar = h('div', { class: 'gbar' }); const out = h('div', { class: 'mono hint', style: 'word-break:break-all' });
  const build = () => {
    const t = Array.from(text.value); const pre = Object.keys(fm).filter(k => fm[k]).map(k => '&' + k).join('');
    const n = stops.length; if (n < 2 || !t.length) return '';
    let res = '', pos = 0; const segs = n - 1;
    for (let i = 0; i < segs; i++) {
      const len = Math.floor(t.length / segs) + (i < t.length % segs ? 1 : 0);
      const seg = t.slice(pos, pos + len).join(''); pos += len; if (!seg) continue;
      res += '<' + stops[i] + '>' + (i === 0 ? pre : pre) + seg + '</' + stops[i + 1] + '>';
    }
    return res;
  };
  const draw = () => {
    bar.style.background = 'linear-gradient(90deg,' + stops.join(',') + ')'; out.textContent = build();
    clear(list); stops.forEach((c, i) => list.appendChild(h('div', { class: 'stop' }, h('input', { type: 'color', value: c, 'aria-label': 'Stop ' + (i + 1), oninput: ev => { stops[i] = ev.target.value; bar.style.background = 'linear-gradient(90deg,' + stops.join(',') + ')'; out.textContent = build(); } }), h('span', { class: 'mut' }, 'Stop ' + (i + 1)), h('span', { class: 'spacer' }), h('button', { class: 'btn ghost icon sm', disabled: stops.length <= 2, 'aria-label': 'Remove stop', onclick: () => { stops.splice(i, 1); draw(); } }, icon('x')))));
  };
  text.addEventListener('input', draw); draw();
  const go = () => { const r = build(); if (!r) return; insertAt(inp, r + '&r', s); closePop(); };
  popover(btn, h('div', { style: 'width:340px' }, h('h4', null, 'Gradient'), h('div', { class: 'fld' }, h('label', null, 'Text'), text), list, bar,
    h('div', { class: 'row wrap', style: 'margin:8px 0' }, h('button', { class: 'btn sm', onclick: () => { stops.push('#55ff55'); draw(); }, disabled: false }, icon('plus'), 'Add stop'),
      ['l', 'o', 'n', 'm'].map(k => h('label', { class: 'flag', style: 'font-family:var(--font)' }, h('input', { type: 'checkbox', style: 'margin:0', onchange: ev => { fm[k] = ev.target.checked; draw(); } }), { l: 'Bold', o: 'Italic', n: 'Underline', m: 'Strike' }[k]))),
    out, h('div', { class: 'row', style: 'margin-top:8px' }, h('span', { class: 'hint' }, 'Writes <#rrggbb>text</#rrggbb>; 3+ stops are split into segments.'), h('span', { class: 'spacer' }), h('button', { class: 'btn primary sm', onclick: go }, 'Insert'))));
}
function rainbowPop(btn, inp, s) {
  const text = h('input', { class: 'inp', value: selectedText(inp, s) || 'Rainbow text' });
  const off = h('input', { type: 'range', min: 0, max: 360, value: 0, style: 'flex:1', 'aria-label': 'Hue offset' }); const lab = h('span', { class: 'mono', style: 'width:34px' }, '0');
  const pv = h('div', { class: 'scene', style: 'min-height:0;padding:8px;justify-content:flex-start' }); const out = h('div', { class: 'mono hint' });
  const draw = () => { const code = '<RAINBOW:' + off.value + '>' + text.value + '</RAINBOW>'; lab.textContent = off.value; out.textContent = code; clear(pv).appendChild(renderMc(code, ctxFor(0))); };
  off.addEventListener('input', draw); text.addEventListener('input', draw); draw();
  popover(btn, h('div', { style: 'width:320px' }, h('h4', null, 'Rainbow'), h('div', { class: 'fld' }, h('label', null, 'Text'), text), h('div', { class: 'row', style: 'margin:8px 0' }, h('span', { class: 'lbl' }, 'Hue offset'), off, lab), pv, out,
    h('div', { class: 'row', style: 'margin-top:8px' }, h('span', { class: 'spacer' }), h('button', { class: 'btn primary sm', onclick: () => { insertAt(inp, '<RAINBOW:' + off.value + '>' + text.value + '</RAINBOW>&r', s); closePop(); } }, 'Insert'))));
}
function animPop(btn, inp, s) {
  const anims = (S.st.catalog.animations || []); let cur = anims[0];
  const text = h('input', { class: 'inp', value: selectedText(inp, s) || 'Animated text' });
  const args = h('input', { class: 'inp mono', placeholder: '', 'aria-label': 'Arguments', spellcheck: 'false' });
  const pv = h('div', { class: 'scene', style: 'min-height:0;padding:8px;justify-content:flex-start' }); const out = h('div', { class: 'mono hint', style: 'word-break:break-all' }); const note = h('div', { class: 'hint' });
  const code = () => '<#ANIM:' + cur.name + (args.value.trim() ? ':' + args.value.trim() : '') + '>' + text.value + '</#ANIM>';
  let timer = 0;
  const draw = () => { out.textContent = code(); const bi = canonAnim(cur.name); note.textContent = bi ? '' : 'Custom animation from animations/' + cur.name + '.yml: the preview shows the plain text.'; };
  const frame = () => { clear(pv).appendChild(renderMc(code(), ctxFor(S.tick))); };
  const lst = h('div', { class: 'alist cols2' });
  const fill = () => { clear(lst); anims.forEach(a => lst.appendChild(h('button', { type: 'button', class: a === cur ? 'on' : '', onclick: () => { cur = a; args.placeholder = a.args || ''; args.value = ''; fill(); draw(); } }, a.name + (a.builtin ? '' : '  (custom)'), h('small', null, a.args || 'no arguments')))); };
  args.placeholder = cur ? cur.args || '' : '';
  fill(); draw(); frame(); timer = setInterval(frame, 50);
  text.addEventListener('input', draw); args.addEventListener('input', draw);
  popover(btn, h('div', { style: 'width:340px' }, h('h4', null, 'Animated text'), lst, h('div', { class: 'fld', style: 'margin-top:8px' }, h('label', null, 'Text'), text), h('div', { class: 'fld', style: 'margin-top:6px' }, h('label', null, 'Arguments (comma separated, optional)'), args),
    h('div', { class: 'hint' }, 'Colours are codes like &7,&b or <#ff8800>.'), h('div', { style: 'margin-top:8px' }, pv), out, note,
    h('div', { class: 'row', style: 'margin-top:8px' }, h('span', { class: 'spacer' }), h('button', { class: 'btn primary sm', onclick: () => { insertAt(inp, code(), s); closePop(); } }, 'Insert'))), '', () => clearInterval(timer));
}
function replPop(btn, inp, s) {
  const rep = S.st.catalog.replacements || {}; const keys = Object.keys(rep);
  popover(btn, h('div', { style: 'width:280px' }, h('h4', null, 'Replacements'), keys.length ? h('div', { class: 'alist', style: 'width:auto' }, keys.map(k => h('button', { type: 'button', onclick: () => { insertAt(inp, k, s); closePop(); } }, k + '  ->  ' + rep[k]))) : h('div', { class: 'hint' }, 'No replacements are configured (custom-replacements in config.yml).')));
}
function phPop(btn, inp, s) {
  const free = h('input', { class: 'inp mono', placeholder: 'player_name  ->  %player_name%', spellcheck: 'false', 'aria-label': 'PlaceholderAPI placeholder' });
  const go = () => { let v = free.value.trim(); if (!v) return; if (!/^%.*%$/.test(v)) v = '%' + v.replace(/%/g, '') + '%'; insertAt(inp, v, s); closePop(); };
  free.addEventListener('keydown', ev => { if (ev.key === 'Enter') go(); });
  popover(btn, h('div', { style: 'width:300px' }, h('h4', null, 'Placeholders'), h('div', { class: 'chips' }, (S.st.catalog.placeholders || ['player', 'page', 'pages']).map(p => h('button', { class: 'pchip', type: 'button', title: p === 'player' ? 'Name of the viewing player' : p === 'page' ? 'Current page number' : 'Number of pages', onclick: () => { insertAt(inp, '{' + p + '}', s); closePop(); } }, '{' + p + '}'))),
    h('div', { class: 'fld', style: 'margin-top:10px' }, h('label', null, 'PlaceholderAPI'), h('div', { class: 'row' }, free, h('button', { class: 'btn primary sm', onclick: go }, 'Insert'))), h('div', { class: 'hint', style: 'margin-top:6px' }, 'The preview shows sample values for a few common ones.')));
}

/* ---- drag and drop: pointer events, so touch, pen and mouse behave the same ---- */
const dropMeta = new WeakMap();
function sortable(el, o) {
  dropMeta.set(el, o);
  o.handle.addEventListener('pointerdown', ev => {
    if (ev.button > 0 || (o.mouseOnly && ev.pointerType === 'touch')) return;
    const handle = o.handle, sx = ev.clientX, sy = ev.clientY, pid = ev.pointerId;
    let on = false, ghost = null, tgt = null, after = false, px = sx, py = sy, raf = 0;
    const clearMarks = () => $$('.drop-before,.drop-after').forEach(x => x.classList.remove('drop-before', 'drop-after'));
    const find = (x, y) => {
      for (const n of document.elementsFromPoint(x, y)) {
        if (n === el) return null;
        const m = dropMeta.get(n);
        if (m && m.kind === o.kind && (!m.group || m.group === o.group || m.cross) && !el.contains(n)) return { el: n, m };
      }
      return null;
    };
    const place = (x, y) => {
      const t = find(x, y); clearMarks(); tgt = t; if (!t) return;
      if (t.m.zone) { t.el.classList.add('drop-after'); return; }
      const r = t.el.getBoundingClientRect(); after = t.m.horizontal ? x > r.left + r.width / 2 : y > r.top + r.height / 2;
      t.el.classList.toggle('drop-before', !after); t.el.classList.toggle('drop-after', after);
    };
    const scrollLoop = () => {
      if (!on) return;
      const m = $('#main'), r = m.getBoundingClientRect(); const top = Math.max(r.top, 56) + 48, bot = r.bottom - 48;
      const d = py < top ? -Math.min(24, (top - py) / 3) : py > bot ? Math.min(24, (py - bot) / 3) : 0;
      if (d) { m.scrollTop += d; place(px, py); }
      raf = requestAnimationFrame(scrollLoop);
    };
    const start = () => {
      on = true; el.classList.add('dragging'); document.documentElement.classList.add('dragging-active');
      ghost = h('div', { class: 'drag-ghost', 'aria-hidden': 'true' }, o.label ? o.label() : ''); $('#layer').appendChild(ghost);
      raf = requestAnimationFrame(scrollLoop);
    };
    const finish = commit => {
      handle.removeEventListener('pointermove', mv); handle.removeEventListener('pointerup', up); handle.removeEventListener('pointercancel', cancel); document.removeEventListener('keydown', key, true);
      cancelAnimationFrame(raf); clearMarks();
      if (ghost) ghost.remove();
      el.classList.remove('dragging'); document.documentElement.classList.remove('dragging-active');
      try { handle.releasePointerCapture(pid); } catch (e) { /* ignore */ }
      if (!on) return;
      on = false;
      const swallow = e => { e.stopPropagation(); e.preventDefault(); };
      el.addEventListener('click', swallow, true); setTimeout(() => el.removeEventListener('click', swallow, true), 0);
      if (!commit || !tgt) return;
      const m = tgt.m, data = Object.assign({ kind: o.kind, group: o.group, index: o.index }, o.data || {});
      if (m.zone) { m.drop(data); return; }
      let to = m.index + (after ? 1 : 0);
      if (m.cross) { m.move(data, to); return; }
      if (o.index < to) to--;
      m.move(o.index, to);
    };
    const mv = e => {
      if (e.pointerId !== pid) return;
      px = e.clientX; py = e.clientY;
      if (!on) { if (Math.hypot(px - sx, py - sy) < 6) return; start(); }
      e.preventDefault(); ghost.style.left = px + 14 + 'px'; ghost.style.top = py + 14 + 'px'; place(px, py);
    };
    const up = e => { if (e.pointerId === pid) finish(true); };
    const cancel = e => { if (e.pointerId === pid) finish(false); };
    const key = e => { if (e.key === 'Escape') { e.stopPropagation(); finish(false); } };
    try { handle.setPointerCapture(pid); } catch (e) { /* ignore */ }
    handle.addEventListener('pointermove', mv); handle.addEventListener('pointerup', up); handle.addEventListener('pointercancel', cancel); document.addEventListener('keydown', key, true);
  });
}

/* ===================== actions editor ===================== */
const CLICK_LABEL = { LEFT: 'Left click', RIGHT: 'Right click', SHIFT_LEFT: 'Shift + left click', SHIFT_RIGHT: 'Shift + right click' };
function actionDef(type) { return (S.st.catalog.actions || []).find(a => a.type === type); }
function renderActions(id) {
  const host = $('#actions-card'); if (!host) return; clear(host);
  const hg = workH(id); const pi = Math.min(S.page, hg.pages.length - 1);
  host.appendChild(card('Click actions', 'Page ' + (pi + 1) + ' - what players trigger by clicking the hologram', h('div', { class: 'acols' }, CLICKS.map(c => actCol(id, pi, c))), { icon: 'bolt' }));
}
function actCol(id, pi, c) {
  const list = workH(id).pages[pi].actions[c];
  const body = h('div', { class: 'acol-b' }, list.map((a, ai) => actRow(id, pi, c, ai)));
  if (!list.length) body.appendChild(h('div', { class: 'hint', style: 'padding:.5rem .25rem' }, 'Nothing happens on this click.'));
  const col = h('div', { class: 'acol', 'data-p': 'pages[' + pi + '].actions.' + c },
    h('div', { class: 'acol-h' }, h('span', null, CLICK_LABEL[c]), h('span', { class: 'ct' }, c), h('span', { class: 'spacer' }), h('span', { class: 'chip' }, list.length)),
    body,
    h('div', { class: 'acol-f' }, h('button', { class: 'btn sm tint', onclick: () => { const t = (S.st.catalog.actions.find(a => a.type === 'MESSAGE') || S.st.catalog.actions[0]).type; mutate(id, x => { x.pages[pi].actions[c].push({ type: t, arg: '' }); }, { full: true }); } }, icon('plus'), 'Add action')));
  dropMeta.set(col, { kind: 'act', group: 'acts', cross: true, zone: true, drop: d => moveAction(id, pi, d, { c, ai: list.length }) });
  return col;
}
function moveAction(id, pi, from, to) {
  mutate(id, x => {
    const src = x.pages[pi].actions[from.c]; const [a] = src.splice(from.ai, 1);
    const dst = x.pages[pi].actions[to.c]; let at = to.ai; if (from.c === to.c && from.ai < at) at--;
    dst.splice(clamp(at, 0, dst.length), 0, a);
  }, { full: true });
}
function actRow(id, pi, c, ai) {
  const a = workH(id).pages[pi].actions[c][ai]; const base = 'pages[' + pi + '].actions.' + c + '[' + ai + ']';
  const types = (S.st.catalog.actions || []).map(x => x.type); if (!types.includes(a.type)) types.unshift(a.type);
  const set = (arg, key) => mutate(id, x => { x.pages[pi].actions[c][ai].arg = arg; }, { key: id + base + key });
  const sel = h('select', { class: 'sel-in', 'aria-label': 'Action type', onchange: () => mutate(id, x => { const t = x.pages[pi].actions[c][ai]; t.type = sel.value; t.arg = ''; }, { full: true }) }, types.map(t => h('option', { value: t, selected: t === a.type }, t)));
  const handle = h('button', { class: 'handle', type: 'button', style: 'width:1.125rem', title: 'Drag to reorder or move to another click type (Alt+Up or Alt+Down)', 'aria-label': 'Reorder action. Drag, or press Alt and an arrow key.',
    onkeydown: ev => { if (ev.altKey && (ev.key === 'ArrowUp' || ev.key === 'ArrowDown')) { ev.preventDefault(); const up = ev.key === 'ArrowUp'; if (up ? ai === 0 : ai >= workH(id).pages[pi].actions[c].length - 1) return; S.focusNext = '[data-p="pages[' + pi + '].actions.' + c + '[' + (ai + (up ? -1 : 1)) + ']"] .handle'; moveAction(id, pi, { c, ai }, { c, ai: ai + (up ? -1 : 2) }); } } }, icon('grip'));
  const def = actionDef(a.type);
  const row = h('div', { class: 'act', 'data-p': base },
    h('div', { class: 'act-r' }, handle, sel,
      h('button', { class: 'btn ghost icon sm', title: 'Remove action', 'aria-label': 'Remove action', onclick: () => mutate(id, x => { x.pages[pi].actions[c].splice(ai, 1); }, { full: true }) }, icon('x'))),
    h('div', { class: 'act-args', 'data-p': base + '.arg' }, actArgs(id, pi, c, ai, a, set)),
    h('div', { class: 'act-help' }, (def && def.help) || ACTION_HELP[a.type] || ''));
  sortable(row, { kind: 'act', group: 'acts', cross: true, index: ai, data: { c, ai }, handle, label: () => a.type + (a.arg ? ': ' + a.arg : ''), move: (d, to) => moveAction(id, pi, d, { c, ai: to }) });
  return row;
}
function actArgs(id, pi, c, ai, a, set) {
  const mk = (val, ph, o) => { o = o || {}; const i = h('input', { class: 'inp' + (o.mono === false ? '' : ' mono'), value: val === undefined ? '' : val, placeholder: ph, type: o.type || 'text', step: o.step, 'aria-label': o.label || ph, list: o.list, spellcheck: 'false', style: o.style || '' }); return i; };
  const wire = (inputs, compose) => inputs.forEach(i => i.addEventListener('input', () => set(compose(), '')));
  const t = a.type, arg = a.arg;
  if (t === 'NONE') return h('span', { class: 'hint' }, 'No argument');
  if (t === 'SOUND') {
    const p = arg.split(':'); const name = mk(p[0] || '', 'SOUND_NAME', { list: 'dl-sounds' }), vol = mk(p[1] || '', 'volume', { type: 'number', step: '0.1', style: 'width:78px' }), pit = mk(p[2] || '', 'pitch', { type: 'number', step: '0.1', style: 'width:78px' });
    wire([name, vol, pit], () => name.value.trim() + (vol.value !== '' || pit.value !== '' ? ':' + (vol.value || '1') + ':' + (pit.value || '1') : ''));
    return h('div', { class: 'act-args' }, name, vol, pit);
  }
  if (t === 'TELEPORT') {
    const p = arg ? arg.split(':') : []; const hasW = p.length === 4 || p.length === 6; const o = hasW ? 1 : 0;
    const worlds = [''].concat(S.st.server.worlds); if (hasW && !worlds.includes(p[0])) worlds.push(p[0]);
    const w = h('select', { class: 'sel-in', style: 'width:110px', 'aria-label': 'World' }, worlds.map(x => h('option', { value: x, selected: x === (hasW ? p[0] : '') }, x || '(current world)')));
    const nums = ['x', 'y', 'z', 'yaw', 'pitch'].map((k, i) => mk(p[o + i] || '', k, { type: 'number', step: 'any', style: 'width:70px;min-width:56px' }));
    const compose = () => { const xyz = nums.slice(0, 3).map(n => n.value || '0'); const yp = nums[3].value !== '' || nums[4].value !== ''; return (w.value ? w.value + ':' : '') + xyz.join(':') + (yp ? ':' + (nums[3].value || '0') + ':' + (nums[4].value || '0') : ''); };
    w.addEventListener('change', () => set(compose(), '')); wire(nums, compose);
    return h('div', { class: 'act-args', style: 'flex-wrap:wrap' }, w, nums);
  }
  if (t === 'PAGE') {
    const ix = arg.lastIndexOf(':'); const holo = ix >= 0 ? arg.slice(0, ix) : '', pg = ix >= 0 ? arg.slice(ix + 1) : arg;
    const hn = mk(holo, 'hologram (optional)', { style: 'width:150px' });
    const n = workH(id).pages.length; const sel = h('select', { class: 'sel-in', style: 'width:100px', 'aria-label': 'Page number' }, [h('option', { value: '' }, 'page...')].concat(Array.from({ length: n }, (_, i) => h('option', { value: String(i + 1), selected: String(i + 1) === pg }, 'Page ' + (i + 1)))));
    if (pg && !(Number(pg) >= 1 && Number(pg) <= n)) sel.appendChild(h('option', { value: pg, selected: true }, pg));
    const compose = () => (hn.value.trim() ? hn.value.trim() + ':' : '') + sel.value;
    sel.addEventListener('change', () => set(compose(), '')); wire([hn], compose);
    return h('div', { class: 'act-args' }, hn, sel);
  }
  if (t === 'NEXT_PAGE' || t === 'PREV_PAGE') { const i = mk(arg, 'hologram (optional, default: this one)'); wire([i], () => i.value.trim()); return i; }
  if (t === 'CONNECT') { const i = mk(arg, 'proxy server name, e.g. lobby'); wire([i], () => i.value.trim()); return i; }
  if (t === 'PERMISSION') { const i = mk(arg, 'permission.node'); wire([i], () => i.value.trim()); return i; }
  if (t === 'MESSAGE' || t === 'COMMAND' || t === 'CONSOLE') {
    const i = mk(arg, t === 'MESSAGE' ? 'Text, e.g. &aHello {player}!' : t === 'COMMAND' ? '/spawn  or chat text' : 'give {player} apple 1', { mono: t !== 'MESSAGE' });
    wire([i], () => i.value);
    const ph = h('button', { class: 'btn sm icon', title: 'Placeholders: {player}, %papi_...%', 'aria-label': 'Insert placeholder', type: 'button', onmousedown: ev => ev.preventDefault(), onclick: ev => phPop(ev.currentTarget, i, { s: i.selectionStart, e: i.selectionEnd }) }, icon('bolt'));
    return h('div', { class: 'act-args' }, i, ph);
  }
  const i = mk(arg, 'argument'); wire([i], () => i.value); return i;
}
function describeAction(a) {
  const x = a.arg;
  switch (a.type) {
    case 'MESSAGE': return 'Sends the message "' + x + '"';
    case 'COMMAND': return x.startsWith('/') ? 'Player runs ' + x : 'Player says "' + x + '"';
    case 'CONSOLE': return 'Console runs "' + x + '"';
    case 'CONNECT': return 'Sends the player to server "' + x + '"';
    case 'TELEPORT': return 'Teleports the player to ' + x.replace(/:/g, ', ');
    case 'SOUND': { const p = x.split(':'); return 'Plays ' + p[0] + (p[1] ? ' (volume ' + p[1] + ', pitch ' + (p[2] || 1) + ')' : ''); }
    case 'PERMISSION': return 'Stops here unless the player has "' + x + '"';
    case 'NEXT_PAGE': return 'Shows the next page' + (x ? ' of ' + x : '');
    case 'PREV_PAGE': return 'Shows the previous page' + (x ? ' of ' + x : '');
    case 'PAGE': { const i = x.lastIndexOf(':'); return 'Shows page ' + (i >= 0 ? x.slice(i + 1) + ' of ' + x.slice(0, i) : x); }
    case 'NONE': return 'Does nothing';
    default: return a.type + (x ? ': ' + x : '');
  }
}

/* ===================== Minecraft rendering (assets, 3D items, mobs, bitmap font) ===================== */
const MCA = window.MCAssets, M3 = window.MC3D, MF = window.MCFont;
const mcMobs = () => window.MCMobs;
const mcReady = () => !!(MCA && M3 && MCA.ready);
const fontReady = () => !!(MF && MCA && MCA.ready && MF.ready);
const matId = s => String(s || '').trim().toLowerCase().replace(/^minecraft:/, '');
S.pvCache = new Map(); S.pvUsed = new Set();
S.assets = { state: 'unknown', version: '', message: '', progress: 0 };
if (MCA) {
  S.assets = MCA.info;
  MCA.onchange(s => { const was = S.assets.state; S.assets = s; if (was !== s.state || s.state === 'downloading') renderTopbar(); if (was !== s.state && S.sel) renderPreview(false); });
  if (MF) MF.onready(() => { if (S.sel) renderPreview(false); });
}
function skinKey(v) {
  v = String(v || '').trim(); if (!v) return '';
  if (!S.raw) v = v.replace(/\{player\}|%player_name%|%player%/gi, 'Steve');
  if (/^HEADDATABASE_/i.test(v) || /^%.*%$/.test(v) || /\{[a-z_]+\}/i.test(v)) return 'Steve';
  return v;
}
/* what to draw for a #ICON / #HEAD / #SMALLHEAD / #ENTITY line: {kind, id, spec, w, h, label} */
function threeSpec(t, content) {
  if (t === 'entity') {
    const id = lineBody(content).toLowerCase(), mm = mcMobs(), mob = mm && mm.get ? mm.get(id) : null;
    const hh = mob ? Math.max(0.4, mob.height || 1) : 1.6, ww = mob ? Math.max(0.3, mob.width || 0.6) : 0.6;
    const sz = clamp(Math.round(Math.max(hh, ww * 1.3) * 50), 48, 132);
    return { kind: 'entity', id, mob, w: sz, h: sz, label: id.toUpperCase() };
  }
  const it = parseItem(lineBody(content)), id = matId(it.material);
  const size = t === 'icon' ? 56 : t === 'head' ? 60 : 36;
  const spec = { id, context: t === 'icon' ? 'ground' : 'head', enchanted: it.enchanted, spin: t === 'icon' && !S.paused, bob: t === 'icon' && !S.paused };
  if (/^player_head$/.test(id)) spec.skin = skinKey(it.head) || 'Steve';
  return { kind: 'item', id, spec, w: size, h: size, it, label: it.material + (it.head ? ' (' + (S.raw ? it.head : it.head.replace(/\{player\}/g, 'Steve')).slice(0, 14) + ')' : '') + (it.enchanted ? ' *' : '') };
}
function mc3dLine(li, t, content) {
  const key = li + '|3d|' + content + '|' + S.raw + '|' + S.paused + '|' + (mcReady() ? 1 : 0) + '|' + (mcMobs() ? 1 : 0);
  S.pvUsed.add(key);
  const hit = S.pvCache.get(key); if (hit) return hit.el;
  const sp = threeSpec(t, content);
  const wrap = h('div', { class: 'ph-item' });
  const ph = () => itemSvg(t === 'entity' ? 'entity' : t, sp.kind === 'entity' ? sp.label : sp.it.material);
  let view = null;
  if (mcReady() && !(sp.kind === 'entity' && !sp.mob)) {
    const cv = h('canvas', { class: 'mc3d', width: sp.w, height: sp.h, role: 'img', 'aria-label': (t === 'entity' ? 'Mob ' : t === 'icon' ? 'Item ' : 'Head ') + sp.label });
    cv.style.width = sp.w + 'px'; cv.style.height = sp.h + 'px';
    wrap.appendChild(cv);
    view = M3.view(cv, { width: sp.w, height: sp.h, pitch: sp.kind === 'entity' ? 6 : 0, yaw: sp.kind === 'entity' ? 22 : 0 });
    const p = sp.kind === 'entity' ? view.setEntity(sp.id, { yaw: 22 }) : view.setItem(sp.spec);
    p.then(ok => { if (!ok && cv.parentNode === wrap) { wrap.replaceChild(ph(), cv); wrap.title = 'No model found, showing a placeholder'; } });
  } else {
    wrap.appendChild(ph());
    if (sp.kind === 'entity' && !sp.mob && mcReady()) wrap.title = 'No 3D model for this mob yet';
  }
  wrap.appendChild(h('span', { class: 'ph-lab' }, sp.label));
  S.pvCache.set(key, { el: wrap, view });
  return wrap;
}
function mcRuns(content, ctx) {
  let t = applyReplacements(content, ctx.replacements);
  t = applyBuiltins(t, ctx); t = expandAnims(t, ctx.tick, 0); t = colorPass(t, ctx.tick);
  return legacyRuns(t);
}
function mcTextLine(li, content, ctx) {
  const runs = mcRuns(content, ctx);
  const plain = runs.map(r => r.t).join('');
  const anim = runs.some(r => r.k);
  const key = li + '|t|' + JSON.stringify(runs) + (anim ? '|' + (ctx.tick >> 1) : '') + '|' + ((($('#pv') || {}).clientWidth || 360) >> 4);
  S.pvUsed.add(key);
  const hit = S.pvCache.get(key); if (hit) return hit.el;
  const k = Math.ceil(window.devicePixelRatio || 1);
  const pvw = ($('#pv') || {}).clientWidth || 360, wide = MF.measure([runs.length ? runs : [{ t: ' ' }]]).width + 4;
  const s = wide * 2 > pvw - 56 ? 1 : 2;                                    // integer scale only: drop to 1x when a line is too wide
  const cv = MF.render([runs.length ? runs : [{ t: ' ' }]], { scale: s * k, seed: ctx.tick });
  cv.style.width = Math.round(cv.mcW * s) + 'px'; cv.style.height = Math.round(cv.mcH * s) + 'px';
  cv.className = 'mcfont'; cv.setAttribute('aria-hidden', 'true');
  const el = h('div', { class: 'mcl', role: 'img', 'aria-label': plain || 'Blank line' }, cv, h('span', { class: 'sr-only' }, plain));
  S.pvCache.set(key, { el, view: null });
  return el;
}
function pvSweep() {
  S.pvCache.forEach((v, k) => { if (!S.pvUsed.has(k)) { if (v.view) v.view.dispose(); S.pvCache.delete(k); } });
  S.pvUsed = new Set();
}
function pvClear() { S.pvCache.forEach(v => { if (v.view) v.view.dispose(); }); S.pvCache.clear(); S.pvUsed = new Set(); }

/* ---- inspector popover: bigger interactive view of one line ---- */
function openInspector(l, t, anchor) {
  if (!mcReady()) return;
  const sp = threeSpec(t, l.content); if (sp.kind === 'entity' && !sp.mob) return;
  const size = Math.min(300, Math.max(220, innerWidth - 64));
  const cv = h('canvas', { class: 'insp-cv', width: size, height: size, tabindex: '0', role: 'img', 'aria-label': '3D view of ' + sp.label + '. Drag or use the arrow keys to rotate, scroll or press plus and minus to zoom.' });
  cv.style.width = size + 'px'; cv.style.height = size + 'px';
  const view = M3.view(cv, { width: size, height: size, interactive: true, yaw: 20, pitch: 12 });
  const load = ctxName => sp.kind === 'entity' ? view.setEntity(sp.id, { yaw: 20 }) : view.setItem(Object.assign({}, sp.spec, { context: ctxName, spin: false, bob: false }));
  let cur = sp.kind === 'item' ? (t === 'icon' ? 'ground' : 'head') : null;
  const seg = sp.kind === 'item' ? h('div', { class: 'seg', role: 'group', 'aria-label': 'Where to show the item' }, [['ground', 'In the world'], ['gui', 'Inventory'], ['head', 'On a head']].map(([c, lab]) =>
    h('button', { type: 'button', 'aria-pressed': c === cur ? 'true' : 'false', onclick: ev => { cur = c; $$('button', ev.currentTarget.parentNode).forEach(b => b.setAttribute('aria-pressed', b === ev.currentTarget ? 'true' : 'false')); view.setCamera({ yaw: 20, pitch: 12, zoom: 1 }); load(c); } }, lab))) : null;
  const body = h('div', { class: 'insp' }, h('h4', null, sp.label), cv, seg,
    h('div', { class: 'row insp-f' }, h('span', { class: 'hint' }, 'Drag to rotate, scroll to zoom'), h('span', { class: 'spacer' }), h('button', { class: 'btn sm', type: 'button', onclick: () => view.setCamera({ yaw: 20, pitch: 12, zoom: 1 }) }, 'Reset view')));
  load(cur);
  popover(anchor, body, 'inspector', () => view.dispose());
}

/* ---- top bar chip ---- */
function assetsChip() {
  if (!MCA) return null;
  const a = S.assets;
  if (a.state === 'unknown') return null;
  const mk = (cls, txt, title) => h('button', { class: 'chip chipbtn ' + cls + ' hide-sm', type: 'button', 'data-k': 'assets', title, 'aria-label': 'Minecraft assets: ' + txt, 'aria-haspopup': 'dialog', onclick: ev => assetsPop(ev.currentTarget) }, h('span', { class: 'dot ' + (cls === 'ok' ? 'ok' : cls === 'err' ? 'err' : 'warn') }), txt);
  if (a.state === 'ready') return mk('ok', 'Assets', 'Minecraft assets ready' + (a.version ? ' (' + a.version + ')' : ''));
  if (a.state === 'downloading') return mk('acc', 'Assets ' + Math.round((a.progress || 0) * 100) + '%', 'Downloading the Minecraft client files');
  if (a.state === 'missing') return h('button', { class: 'btn tint sm hide-sm', type: 'button', 'data-k': 'assets', title: 'Real item, mob and font rendering needs the Minecraft files', onclick: ev => assetsPop(ev.currentTarget) }, icon('download', 14), 'Download Minecraft assets');
  if (a.state === 'error') return mk('err', 'Assets error', a.message || 'The download failed');
  return mk('', 'Assets off', 'Minecraft assets are turned off on the server (editor.assets)');
}
function assetsPop(btn) {
  const a = S.assets;
  const note = h('div', { class: 'hint', style: 'margin:.25rem 0 .5rem' }, 'The files come from Mojang (the official Minecraft client) and are cached on your server. They are used only to draw the preview and are never stored in the plugin or sent anywhere else.');
  let body;
  if (a.state === 'missing' || a.state === 'error') {
    body = [h('h4', null, a.state === 'error' ? 'Download failed' : 'Minecraft assets'), a.message ? h('div', { class: 'ferr', style: 'margin-bottom:.5rem' }, a.message) : null, note,
      h('button', { class: 'btn primary', type: 'button', onclick: () => { MCA.prepare(); closePop(); } }, icon('download', 14), a.state === 'error' ? 'Try again' : 'Download Minecraft assets')];
  } else if (a.state === 'downloading') {
    body = [h('h4', null, 'Downloading'), h('div', { class: 'meter', role: 'progressbar', 'aria-valuemin': 0, 'aria-valuemax': 100, 'aria-valuenow': Math.round((a.progress || 0) * 100) }, h('i', { style: 'width:' + Math.round((a.progress || 0) * 100) + '%' })), note];
  } else if (a.state === 'ready') body = [h('h4', null, 'Minecraft assets'), h('div', null, 'Ready' + (a.version ? ' for Minecraft ' + a.version : '') + '.'), note];
  else body = [h('h4', null, 'Minecraft assets'), h('div', null, 'Turned off. Set editor.assets to true in the plugin config to draw real items, mobs and text.'), note];
  popover(btn, h('div', { style: 'width:19rem' }, body));
}

/* ---- picker with real icons (items, mobs) ---- */
function iconPicker(anchor, kind, current, onPick) {
  const cell = (name, thumb) => h('button', { class: 'pk-cell', type: 'button', title: name, 'aria-label': name, onclick: () => { onPick(name); closePop(); } }, thumb, h('span', null, name.toLowerCase().replace(/_/g, ' ')));
  const grid = h('div', { class: 'pk-grid', role: 'list' });
  const search = h('input', { class: 'inp', type: 'search', placeholder: kind === 'entity' ? 'Search mobs' : 'Search items and blocks', 'aria-label': 'Search', spellcheck: 'false', autocomplete: 'off' });
  const count = h('div', { class: 'hint pk-n' });
  let all = [], shown = 0, query = '';
  const io = 'IntersectionObserver' in window ? new IntersectionObserver(es => es.forEach(e => { if (e.isIntersecting) { io.unobserve(e.target); e.target.fill && e.target.fill(); } }), { root: grid, rootMargin: '120px' }) : null;
  const mk = name => {
    const holder = h('span', { class: 'pk-th' });
    const b = cell(name, holder);
    b.fill = () => {
      const th = kind === 'entity' ? M3.thumb('entity', { id: name.toLowerCase() }, 44) : M3.thumb('item', { id: name.toLowerCase(), context: 'gui' }, 44);
      holder.appendChild(th);
      th.mcDone.then(ok => { if (!ok && th.parentNode === holder) { th.mcView.dispose(); holder.replaceChild(h('span', { class: 'pk-ph', 'aria-hidden': 'true' }, name.charAt(0)), th); } });
    };
    return b;
  };
  const draw = more => {
    if (!more) { clear(grid); shown = 0; }
    const list = all.filter(n => !query || n.toLowerCase().includes(query));
    count.textContent = list.length + (list.length === 1 ? ' match' : ' matches');
    for (const n of list.slice(shown, shown + 120)) { const b = mk(n); grid.appendChild(b); if (io) io.observe(b); else b.fill(); }
    shown += 120;
  };
  search.addEventListener('input', () => { query = search.value.trim().toLowerCase().replace(/ /g, '_'); draw(false); grid.scrollTop = 0; });
  grid.addEventListener('scroll', () => { if (grid.scrollTop + grid.clientHeight > grid.scrollHeight - 200) draw(true); });
  const body = h('div', { class: 'pk' }, h('h4', null, kind === 'entity' ? 'Choose a mob' : 'Choose an item or block'), search, grid, count);
  popover(anchor, body, 'picker');
  if (kind === 'entity') {
    all = (S.st.catalog.entityTypes || []).slice(); draw(false);
  } else {
    MCA.names('items/').then(n => { all = n.filter(x => x !== 'air').map(x => x.toUpperCase()).sort(); draw(false); });
  }
  void current;
}

/* ===================== live preview ===================== */
function ctxFor(tick) {
  const hg = S.sel && workH(S.sel);
  return { tick, player: 'Steve', page: S.page + 1, pages: hg ? hg.pages.length : 1, replacements: S.st ? S.st.catalog.replacements : {}, raw: S.raw };
}
let svgSeq = 0;
const poly = (pts, fill, extra) => svgEl('polygon', Object.assign({ points: pts, fill }, extra || {}));
function itemSvg(kind, name, label) {
  const hue = hashHue(name || 'x'); const f1 = 'hsl(' + hue + ',58%,62%)', f2 = 'hsl(' + hue + ',55%,46%)', f3 = 'hsl(' + hue + ',55%,34%)';
  const gid = 'g' + (++svgSeq);
  const grad = (s, id, c1, c2) => { const d = svgEl('defs', {}, svgEl('linearGradient', { id, x1: 0, y1: 0, x2: 0, y2: 1 }, svgEl('stop', { offset: '0', 'stop-color': c1 }), svgEl('stop', { offset: '1', 'stop-color': c2 }))); s.appendChild(d); return 'url(#' + id + ')'; };
  if (kind === 'icon') {
    const s = svgEl('svg', { viewBox: '0 0 40 40', width: 40, height: 40, 'aria-hidden': 'true' });
    const fill = grad(s, gid, f1, f2);
    s.appendChild(svgEl('rect', { x: 5, y: 5, width: 30, height: 30, rx: 7, fill, stroke: f3, 'stroke-width': 1.5 }));
    s.appendChild(svgEl('rect', { x: 8, y: 8, width: 24, height: 9, rx: 4, fill: 'rgba(255,255,255,.28)' }));
    const tx = svgEl('text', { x: 20, y: 28, 'text-anchor': 'middle', 'font-size': 12, 'font-weight': 700, fill: '#fff', 'font-family': 'monospace' }); tx.textContent = (name || '?').replace(/^MINECRAFT:/i, '').slice(0, 2).toUpperCase(); s.appendChild(tx);
    return s;
  }
  if (kind === 'entity') {
    const s = svgEl('svg', { viewBox: '0 0 40 56', width: 40, height: 56, 'aria-hidden': 'true' });
    const fill = grad(s, gid, f1, f2);
    s.appendChild(svgEl('rect', { x: 12, y: 2, width: 16, height: 15, rx: 3, fill, stroke: f3, 'stroke-width': 1.25 }));
    s.appendChild(svgEl('rect', { x: 9, y: 18, width: 22, height: 21, rx: 3, fill: f2, stroke: f3, 'stroke-width': 1.25 }));
    s.appendChild(svgEl('rect', { x: 3, y: 19, width: 5, height: 17, rx: 2, fill: f3 })); s.appendChild(svgEl('rect', { x: 32, y: 19, width: 5, height: 17, rx: 2, fill: f3 }));
    s.appendChild(svgEl('rect', { x: 11, y: 40, width: 8, height: 14, rx: 2, fill: f3 })); s.appendChild(svgEl('rect', { x: 21, y: 40, width: 8, height: 14, rx: 2, fill: f3 }));
    s.appendChild(svgEl('rect', { x: 15.5, y: 8, width: 3, height: 3, rx: .6, fill: '#fff' })); s.appendChild(svgEl('rect', { x: 21.5, y: 8, width: 3, height: 3, rx: .6, fill: '#fff' }));
    s.appendChild(svgEl('rect', { x: 16.5, y: 9, width: 1.6, height: 1.8, fill: '#111' })); s.appendChild(svgEl('rect', { x: 22.5, y: 9, width: 1.6, height: 1.8, fill: '#111' }));
    return s;
  }
  const sz = kind === 'smallhead' ? 30 : 44; const s = svgEl('svg', { viewBox: '0 0 40 40', width: sz, height: sz, 'aria-hidden': 'true' });
  const isFace = /(^|_)(HEAD|SKULL)$/i.test(name || '') || /PLAYER_HEAD/i.test(name || '');
  const skin = '#c98f65', skin2 = '#a8714b', hair = '#4a3426', hair2 = '#33231a';
  s.appendChild(poly('20,3 36,11 20,19 4,11', isFace ? hair : f1, { stroke: 'rgba(0,0,0,.35)', 'stroke-width': .75, 'stroke-linejoin': 'round' }));
  s.appendChild(poly('4,11 20,19 20,37 4,29', isFace ? skin : f2, { stroke: 'rgba(0,0,0,.35)', 'stroke-width': .75, 'stroke-linejoin': 'round' }));
  s.appendChild(poly('36,11 20,19 20,37 36,29', isFace ? skin2 : f3, { stroke: 'rgba(0,0,0,.35)', 'stroke-width': .75, 'stroke-linejoin': 'round' }));
  if (isFace) {
    const left = svgEl('g', { transform: 'matrix(1,.5,0,1,4,11)' });
    left.appendChild(svgEl('rect', { x: 0, y: 0, width: 16, height: 5, fill: hair }));
    [[2.5, '#fff'], [10.5, '#fff']].forEach(x => { left.appendChild(svgEl('rect', { x: x[0], y: 8.5, width: 3, height: 2.6, fill: '#fff' })); left.appendChild(svgEl('rect', { x: x[0] + (x[0] < 6 ? 1.4 : 0), y: 8.7, width: 1.6, height: 2.2, fill: '#3b5ea8' })); });
    left.appendChild(svgEl('rect', { x: 5.5, y: 13.8, width: 5, height: 1.4, fill: '#7a4a33' }));
    s.appendChild(left);
    const right = svgEl('g', { transform: 'matrix(1,-.5,0,1,20,19)' });
    right.appendChild(svgEl('rect', { x: 0, y: 0, width: 16, height: 6, fill: hair2 })); s.appendChild(right);
  } else {
    const l = svgEl('g', { transform: 'matrix(1,.5,0,1,4,11)', fill: 'rgba(255,255,255,.14)' });
    [[2, 3], [9, 8], [5, 13], [12, 4]].forEach(d => l.appendChild(svgEl('rect', { x: d[0], y: d[1], width: 3, height: 3 }))); s.appendChild(l);
  }
  s.appendChild(poly('20,3 36,11 20,19 4,11', 'rgba(255,255,255,.12)'));
  return s;
}
function renderPreview(tickOnly) {
  const pv = $('#pv'); if (!pv || !S.sel) return;
  const hg = workH(S.sel); if (!hg) return; const page = hg.pages[Math.min(S.page, hg.pages.length - 1)];
  const ctx = ctxFor(S.tick); const SC = 80;
  const stage = h('div', { class: 'stage' });
  const maxW = [];
  let needTick = false;
  page.lines.forEach((l, li) => {
    const t = lineType(l.content); const bh = Math.max(l.height * SC, 12);
    let inner;
    if (t === 'text') { if (hasMotion(l.content)) needTick = true; inner = fontReady() && !S.raw ? mcTextLine(li, l.content, ctx) : h('div', { class: 'mcbg' }, renderMc(l.content, ctx)); }
    else inner = mc3dLine(li, t, l.content);
    const off = ((l.offsetX || 0) * SC);
    const row = h('div', { class: 'pline' + (S.hlLine === li ? ' hl' : ''), 'data-li': li, style: { [t === 'text' ? 'height' : 'minHeight']: bh + 'px', paddingLeft: off > 0 ? off * 2 + 'px' : '0', paddingRight: off < 0 ? -off * 2 + 'px' : '0' }, title: 'Line ' + (li + 1) + (l.permission ? ' - permission ' + l.permission : '') + (l.flags.length ? ' - ' + l.flags.join(', ') : ''), onclick: ev => { if (t !== 'text' && mcReady()) openInspector(l, t, ev.currentTarget); S.hlLine = li; const r = $('.line[data-li="' + li + '"]'); if (r) { r.scrollIntoView({ block: 'center', behavior: smoothB() }); $$('.line.hl').forEach(x => x.classList.remove('hl')); r.classList.add('hl'); const f = $('.inp', r); if (f) f.focus({ preventScroll: true }); } renderPreview(true); } }, inner);
    stage.appendChild(row); void maxW;
  });
  pvSweep();
  S.needTick = needTick;
  if (!page.lines.length) stage.appendChild(h('div', { class: 'ph-lab', style: 'padding:30px' }, 'Empty page. Players do not see it.'));
  const orig = h('div', { class: 'origin ' + (hg.downOrigin ? 'bot' : 'top') }, h('span', null, 'origin ' + fmtNum(hg.location.x) + ' ' + fmtNum(hg.location.y) + ' ' + fmtNum(hg.location.z)));
  stage.appendChild(orig);
  const facingName = (() => { const v = normYaw(hg.facing); return Math.abs(v) < 45 ? 'south' : v >= 45 && v < 135 ? 'west' : v <= -45 && v > -135 ? 'east' : 'north'; })();
  const scene = h('div', { class: 'scene', style: hg.enabled ? '' : 'filter:grayscale(.7) brightness(.7)' }, h('div', { style: 'display:flex;flex-direction:column;align-items:center;padding:12px 18px;position:relative' }, stage, h('div', { class: 'stand', style: 'height:' + (hg.downOrigin ? 0 : 26) + 'px;margin-top:8px' }), h('div', { class: 'base' })));
  if (tickOnly) { const old = $('.scene', pv); if (old) { old.replaceWith(scene); return; } }
  clear(pv);
  const n = hg.pages.length;
  pv.appendChild(h('div', { class: 'pv-h' }, icon('eye'), 'Preview', h('span', { class: 'chip' }, 'Page ' + (Math.min(S.page, n - 1) + 1) + ' of ' + n), h('span', { class: 'spacer' }),
    S.needTick ? h('button', { class: 'btn icon sm', id: 'pv-pause', type: 'button', 'aria-pressed': S.paused ? 'true' : 'false', title: S.paused ? 'Play the animation' : 'Pause the animation', 'aria-label': S.paused ? 'Play the animation' : 'Pause the animation', onclick: () => { S.paused = !S.paused; renderPreview(false); const b = $('#pv-pause'); if (b) b.focus({ preventScroll: true }); } }, icon(S.paused ? 'play' : 'pause', 14)) : null,
    h('div', { class: 'seg', role: 'group', 'aria-label': 'Preview mode' },
      h('button', { type: 'button', 'aria-pressed': S.raw ? 'false' : 'true', title: 'Show placeholders and replacements filled in', onclick: () => { S.raw = false; renderPreview(false); } }, 'Rendered'),
      h('button', { type: 'button', 'aria-pressed': S.raw ? 'true' : 'false', title: 'Show placeholders and replacements as written', onclick: () => { S.raw = true; renderPreview(false); } }, 'Raw'))));
  pv.appendChild(scene);
  pv.appendChild(h('div', { class: 'pv-foot' }, h('span', null, 'Faces ' + facingName + ' (' + fmtNum(hg.facing) + '\u00b0)'), h('span', null, hg.downOrigin ? 'Origin at the bottom' : 'Origin at the top'), h('span', null, 'Sample player: Steve'), !hg.enabled ? h('span', { class: 'chip warn' }, 'Disabled') : null));
  const cp = clear($('#clickp'));
  cp.appendChild(h('div', { class: 'pv-h' }, icon('bolt'), 'On click, page ' + (Math.min(S.page, n - 1) + 1)));
  if (hg.flags.includes('DISABLE_ACTIONS')) cp.appendChild(h('div', { class: 'row2' }, h('span', { class: 'ct' }, 'flag'), h('span', { class: 'ferr' }, 'The DISABLE_ACTIONS flag is on, so clicks do nothing.')));
  CLICKS.forEach(c => { const l = page.actions[c]; cp.appendChild(h('div', { class: 'row2' }, h('span', { class: 'ct' }, c), l.length ? h('ol', null, l.map(a => h('li', null, describeAction(a)))) : h('span', { class: 'none' }, 'Nothing'))); });
}
setInterval(() => { if (S.paused) return; S.tick++; if (S.needTick && !document.hidden && S.sel) renderPreview(true); }, 50);

/* ===================== dirty marks, errors, banners ===================== */
function markDirty() {
  const id = S.sel, m = $('#main'); if (!id || !m) return;
  const e = S.drafts[id]; const hg = workH(id); const base = e ? e.base : null;
  $$('[data-p]', m).forEach(el => {
    const p = el.getAttribute('data-p'); let d = false;
    if (e && base && !e.isNew) d = stable(getp(hg, p)) !== stable(getp(base, p));
    el.classList.toggle('is-dirty', d);
  });
}
function refreshErrors() {
  const id = S.sel, m = $('#main'); if (!id || !m) return;
  $$('.has-err[data-p]', m).forEach(x => x.classList.remove('has-err'));
  $$('.ferr[data-auto]', m).forEach(x => x.remove());
  const errs = errorsFor(id);
  const els = $$('[data-p]', m);
  errs.forEach(er => {
    els.forEach(el => {
      const p = el.getAttribute('data-p'); if (!p || !er.path) return;
      if (er.path === p || er.path.startsWith(p + '.') || er.path.startsWith(p + '[')) {
        el.classList.add('has-err'); el.title = er.message;
        if (er.path === p && el.classList.contains('fld') && !el.querySelector('.ferr')) el.appendChild(h('div', { class: 'ferr', 'data-auto': '1' }, er.message));
      }
    });
  });
  renderBanners(id, errs);
}
function focusPath(path) {
  const el = $('[data-p="' + path.replace(/"/g, '\\"') + '"]'); if (!el) return;
  const m = path.match(/^pages\[(\d+)\]/); if (m && Number(m[1]) !== S.page) { S.page = Number(m[1]); renderMain(); return focusPath(path); }
  el.scrollIntoView({ block: 'center', behavior: smoothB() }); const f = el.matches('input,select,textarea') ? el : $('input,select,textarea', el); if (f) f.focus({ preventScroll: true });
}
function renderBanners(id, errs) {
  const b = $('#banners'); if (!b) return; clear(b);
  const e = S.drafts[id];
  const cur = workH(id);
  if (cur && cur.temporary) b.appendChild(h('div', { class: 'banner info' }, icon('warn'), h('div', { class: 'grow' }, h('b', null, 'Temporary hologram. '), 'It is not saved to a file and disappears when the server restarts. It stays temporary when you apply, and it cannot be renamed.')));
  if (e && e.deleted) b.appendChild(h('div', { class: 'banner err' }, icon('trash'), h('div', { class: 'grow' }, h('b', null, 'Marked for deletion. '), 'It is removed from the server when you apply your changes.'), h('button', { class: 'btn sm', onclick: () => restoreDeleted(id) }, 'Restore')));
  if (e && e.conflict) {
    if (e.conflict.missing) b.appendChild(h('div', { class: 'banner err' }, icon('warn'), h('div', { class: 'grow' }, h('b', null, 'Deleted on the server. '), 'Someone removed this hologram while you had unsaved edits.'),
      h('button', { class: 'btn sm', onclick: () => keepMineMissing(id) }, 'Create it again'), h('button', { class: 'btn sm danger', onclick: () => transact(() => { delete S.drafts[id]; }, { full: true }) }, 'Discard mine')));
    else b.appendChild(conflictBanner(id, e));
  }
  if (e && e.error && !e.conflict) b.appendChild(h('div', { class: 'banner err' }, icon('warn'), h('div', { class: 'grow' }, h('b', null, 'The server did not accept this hologram (' + e.error.code + '). '), e.error.message || '')));
  if (errs && errs.length) {
    const ul = h('ul', null, errs.slice(0, 12).map(er => h('li', null, er.path ? h('a', { onclick: () => focusPath(er.path) }, er.path) : null, er.path ? ': ' : '', er.message)));
    b.appendChild(h('div', { class: 'banner warn' }, icon('warn'), h('div', { class: 'grow' }, h('b', null, errs.length + ' thing' + (errs.length === 1 ? '' : 's') + ' to fix before you can apply'), ul)));
  }
}
function conflictBanner(id, e) {
  return h('div', { class: 'banner err' }, icon('warn'), h('div', { class: 'grow' }, h('b', null, 'This hologram changed on the server. '), 'Someone saved a newer version (revision ' + e.conflict.theirs.revision + '). Yours is based on revision ' + e.baseRev + '.'),
    h('div', { class: 'row wrap' }, h('button', { class: 'btn sm', onclick: () => conflictDiff(id) }, 'See diff'), h('button', { class: 'btn sm', onclick: () => keepMine(id) }, 'Keep mine'), h('button', { class: 'btn sm danger', onclick: () => reloadTheirs(id) }, 'Use theirs')));
}
function keepMine(id) { transact(() => { const e = S.drafts[id]; if (!e || !e.conflict || !e.conflict.theirs) return; e.base = clone(e.conflict.theirs); e.baseRev = e.conflict.theirs.revision; e.conflict = null; e.error = null; }, { full: true }); toast('Your version replaces theirs when you apply.', 'warn'); }
function reloadTheirs(id) { transact(() => { delete S.drafts[id]; delete S.val[id]; }, { full: true }); toast('Loaded the version from the server.', 'ok'); }
function keepMineMissing(id) { transact(() => { const e = S.drafts[id]; e.isNew = true; e.origName = null; e.base = null; e.baseRev = 0; e.conflict = null; e.cloneOf = null; }, { full: true }); }
function conflictDiff(id) {
  const e = S.drafts[id]; if (!e || !e.conflict || !e.conflict.theirs) return;
  dialog({ title: 'Server version compared to yours', cls: 'wide', body: h('div', null, h('p', { class: 'hint', style: 'margin-top:0' }, 'Red lines are on the server. Green lines are in your draft.'), diffView(e.conflict.theirs, e.h)),
    buttons: [{ label: 'Close' }, { label: 'Keep mine', kind: 'primary', run: () => keepMine(id) }, { label: 'Use theirs', kind: 'danger', run: () => reloadTheirs(id) }] });
}

/* ===================== diff ===================== */
function lineKey(l) { return stable(l); }
function lcsOps(a, b) {
  const n = a.length, m = b.length; const t = Array.from({ length: n + 1 }, () => new Array(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) t[i][j] = a[i] === b[j] ? t[i + 1][j + 1] + 1 : Math.max(t[i + 1][j], t[i][j + 1]);
  const ops = []; let i = 0, j = 0;
  while (i < n && j < m) { if (a[i] === b[j]) { ops.push(['=', i, j]); i++; j++; } else if (t[i + 1][j] >= t[i][j + 1]) { ops.push(['-', i, -1]); i++; } else { ops.push(['+', -1, j]); j++; } }
  while (i < n) ops.push(['-', i++, -1]); while (j < m) ops.push(['+', -1, j++]);
  return ops;
}
/* lines that only changed position become 'move' entries instead of a removal plus an addition */
function splitMoves(ops, a, b) {
  const adds = ops.filter(o => o[0] === '+'), moved = [], used = new Set();
  const rest = ops.filter(o => {
    if (o[0] !== '-') return true;
    const k = adds.findIndex((q, i) => !used.has(i) && b[q[2]] === a[o[1]]);
    if (k < 0) return true;
    used.add(k); moved.push({ a: o[1], b: adds[k][2] }); return false;
  }).filter(o => o[0] !== '+' || !used.has(adds.indexOf(o)));
  return { ops: rest, moved };
}
function pairOps(ops) {
  const out = []; let k = 0;
  while (k < ops.length) {
    if (ops[k][0] === '=') { k++; continue; }
    const dels = [], adds = [];
    while (k < ops.length && ops[k][0] !== '=') { (ops[k][0] === '-' ? dels : adds).push(ops[k]); k++; }
    const n = Math.max(dels.length, adds.length);
    for (let q = 0; q < n; q++) out.push({ a: dels[q] ? dels[q][1] : -1, b: adds[q] ? adds[q][2] : -1 });
  }
  return out;
}
function diffRows(a, b) {
  const rows = [];
  const fld = (label, x, y) => { if (stable(x) !== stable(y)) rows.push({ k: 'chg', label, old: Array.isArray(x) ? x.join(', ') || '(none)' : x === '' ? '(empty)' : String(x), nw: Array.isArray(y) ? y.join(', ') || '(none)' : y === '' ? '(empty)' : String(y) }); };
  fld('name', a.name, b.name); fld('enabled', a.enabled, b.enabled); fld('world', a.location.world, b.location.world);
  ['x', 'y', 'z'].forEach(k => fld(k, a.location[k], b.location[k]));
  fld('facing', a.facing, b.facing); fld('down origin', a.downOrigin, b.downOrigin); fld('display range', a.displayRange, b.displayRange); fld('update range', a.updateRange, b.updateRange);
  fld('update interval', a.updateInterval, b.updateInterval); fld('permission', a.permission, b.permission); fld('flags', a.flags, b.flags);
  const np = Math.max(a.pages.length, b.pages.length);
  for (let p = 0; p < np; p++) {
    const pa = a.pages[p], pb = b.pages[p]; const pre = 'Page ' + (p + 1);
    if (!pa) { rows.push({ k: 'head', label: pre + ' added' }); pb.lines.forEach(l => rows.push({ k: 'add', text: l.content, label: 'line' })); CLICKS.forEach(c => pb.actions[c].forEach(x => rows.push({ k: 'add', text: c + ': ' + x.type + ':' + x.arg, label: 'action' }))); continue; }
    if (!pb) { rows.push({ k: 'head', label: pre + ' removed' }); pa.lines.forEach(l => rows.push({ k: 'del', text: l.content, label: 'line' })); continue; }
    const sub = [];
    const lk = [pa.lines.map(lineKey), pb.lines.map(lineKey)];
    const sm = splitMoves(lcsOps(lk[0], lk[1]), lk[0], lk[1]);
    sm.moved.sort((x, y) => x.b - y.b).forEach(m => sub.push({ k: 'mov', label: m.a === m.b ? 'line ' + (m.b + 1) : 'line ' + (m.a + 1) + ' to ' + (m.b + 1), text: pb.lines[m.b].content }));
    pairOps(sm.ops).forEach(pr => {
      if (pr.a >= 0 && pr.b >= 0) {
        const x = pa.lines[pr.a], y = pb.lines[pr.b]; const det = [];
        ['height', 'offsetX', 'offsetZ', 'permission'].forEach(k => { if (x[k] !== y[k]) det.push(k + ' ' + (x[k] === '' ? '(empty)' : x[k]) + ' -> ' + (y[k] === '' ? '(empty)' : y[k])); });
        if (stable(x.flags) !== stable(y.flags)) det.push('flags ' + x.flags.join(',') + ' -> ' + y.flags.join(','));
        sub.push(x.content !== y.content ? { k: 'chg', label: 'line ' + (pr.b + 1), old: x.content, nw: y.content, det: det.join('; ') } : { k: 'chg', label: 'line ' + (pr.b + 1), old: '', nw: det.join('; '), same: x.content });
      } else if (pr.b >= 0) sub.push({ k: 'add', label: 'line ' + (pr.b + 1), text: pb.lines[pr.b].content });
      else sub.push({ k: 'del', label: 'line ' + (pr.a + 1), text: pa.lines[pr.a].content });
    });
    CLICKS.forEach(c => {
      const A = pa.actions[c].map(x => x.type + ':' + x.arg), B = pb.actions[c].map(x => x.type + ':' + x.arg);
      const sm2 = splitMoves(lcsOps(A, B), A, B);
      sm2.moved.sort((x, y) => x.b - y.b).forEach(m => sub.push({ k: 'mov', label: c + ' ' + (m.a === m.b ? (m.b + 1) : (m.a + 1) + ' to ' + (m.b + 1)), text: B[m.b] }));
      pairOps(sm2.ops).forEach(pr => {
        if (pr.a >= 0 && pr.b >= 0) sub.push({ k: 'chg', label: c, old: A[pr.a], nw: B[pr.b] });
        else if (pr.b >= 0) sub.push({ k: 'add', label: c, text: B[pr.b] }); else sub.push({ k: 'del', label: c, text: A[pr.a] });
      });
    });
    if (sub.length) { rows.push({ k: 'head', label: pre }); sub.forEach(r => rows.push(r)); }
  }
  return rows;
}
function diffView(a, b) {
  const rows = diffRows(a, b); const box = h('div', null);
  if (!rows.length) return h('div', { class: 'hint' }, 'No differences.');
  rows.forEach(r => {
    if (r.k === 'head') box.appendChild(h('div', { class: 'dfh' }, r.label));
    else if (r.k === 'mov') box.appendChild(h('div', { class: 'df mov' }, h('span', { class: 'sg' }, icon('moved', 12)), h('span', { class: 'k' }, 'Moved ' + r.label), h('span', null, r.text)));
    else if (r.k === 'add') box.appendChild(h('div', { class: 'df add' }, h('span', { class: 'sg' }, '+'), h('span', { class: 'k' }, r.label), h('span', null, r.text)));
    else if (r.k === 'del') box.appendChild(h('div', { class: 'df del' }, h('span', { class: 'sg' }, '-'), h('span', { class: 'k' }, r.label), h('span', null, r.text)));
    else {
      if (r.same !== undefined) box.appendChild(h('div', { class: 'df chg2' }, h('span', { class: 'sg' }, '~'), h('span', { class: 'k' }, r.label), h('span', null, r.same + '   [' + r.nw + ']')));
      else { box.appendChild(h('div', { class: 'df del' }, h('span', { class: 'sg' }, '-'), h('span', { class: 'k' }, r.label), h('span', null, r.old))); box.appendChild(h('div', { class: 'df add' }, h('span', { class: 'sg' }, '+'), h('span', { class: 'k' }, ''), h('span', null, r.nw + (r.det ? '   [' + r.det + ']' : '')))); }
    }
  });
  return box;
}

/* ===================== review and apply ===================== */
const OP_RANK = { delete: 0, rename: 1, create: 2, clone: 3, update: 4, setEnabled: 5 };
function planEntry(e) {
  const out = [];
  if (e.deleted) { if (!e.isNew) out.push({ ph: 1, e, kind: 'delete', ch: { op: 'delete', name: e.origName, baseRevision: e.baseRev } }); return out; }
  if (e.isNew) {
    const src = e.cloneOf && S.orig[e.cloneOf];
    if (src && sameContent(e.h, src, true)) out.push({ ph: 1, e, kind: 'clone', ch: { op: 'clone', name: e.cloneOf, newName: e.h.name } });
    else out.push({ ph: 1, e, kind: 'create', ch: { op: 'create', hologram: payload(e.h) } });
    return out;
  }
  const renamed = e.h.name !== e.origName; const diff = !sameContent(e.h, e.base, true);
  if (renamed) { out.push({ ph: 1, e, kind: 'rename', ch: { op: 'rename', name: e.origName, newName: e.h.name } }); if (diff) out.push({ ph: 2, e, kind: 'update', ch: { op: 'update', name: e.h.name, baseRevision: 0, hologram: payload(e.h) } }); }
  else if (diff) {
    const onlyEn = sameContent(Object.assign(clone(e.h), { enabled: e.base.enabled }), e.base, false);
    if (onlyEn) out.push({ ph: 1, e, kind: 'setEnabled', ch: { op: 'setEnabled', name: e.origName, enabled: e.h.enabled } });
    else out.push({ ph: 1, e, kind: 'update', ch: { op: 'update', name: e.origName, baseRevision: e.baseRev, hologram: payload(e.h) } });
  }
  return out;
}
function opSummary(e) {
  return planEntry(e).map(p => ({ delete: 'delete', rename: 'rename to ' + e.h.name, create: 'create', clone: 'clone of ' + e.cloneOf, update: 'update', setEnabled: e.h.enabled ? 'enable' : 'disable' }[p.kind]));
}
function runValidateAll() { changedEntries().forEach(e => { if (!e.deleted) runValidate(e.id).then(() => { if (S.drawer) renderDrawer(); }); }); }
function closeDrawer() {
  if (!S.drawer) return;
  S.drawer = false; clear($('#drawer-root')); updateInert();
  const p = S.drawerPrev; S.drawerPrev = null; if (p && p.isConnected && p.focus) try { p.focus({ preventScroll: true }); } catch (e) { /* gone */ }
}
function openReview() {
  if (!changedEntries().length && !S.lastResults) return;
  if (!S.drawer) S.drawerPrev = document.activeElement;
  S.drawer = true; updateInert(); renderDrawer(); runValidateAll();
}
function renderDrawer() {
  const root = $('#drawer-root'); if (!S.drawer) { clear(root); return; }
  const first = !root.firstChild;
  const act = document.activeElement; const fid = act && root.contains(act) ? act.getAttribute('data-fid') : null;
  const bodyOld = $('.dlg-b', root); const keepScroll = bodyOld ? bodyOld.scrollTop : 0;
  clear(root);
  const ents = changedEntries().sort((a, b) => a.h.name.localeCompare(b.h.name));
  const included = ents.filter(e => !S.skip[e.id]);
  const blocking = included.filter(e => !e.deleted && errorsFor(e.id).length || e.conflict);
  const body = h('div', { class: 'dlg-b' });
  if (S.lastResults) {
    body.appendChild(h('div', { class: 'chg' }, h('div', { class: 'chg-h' }, 'Last apply', h('span', { class: 'spacer' }), h('button', { class: 'btn sm ghost', onclick: () => { S.lastResults = null; renderDrawer(); } }, 'Dismiss')),
      h('div', { class: 'chg-b' }, S.lastResults.map(r => h('div', { class: 'resline' }, h('span', { class: 'chip ' + (r.ok ? 'ok' : 'err') }, r.ok ? 'Done' : 'Failed'), h('b', null, r.name), h('span', { class: 'mut' }, r.text))))));
  }
  if (!ents.length) body.appendChild(h('div', { class: 'empty' }, icon('check', 36), h('h3', null, 'No changes to review'), h('div', null, 'Everything matches the server.')));
  ents.forEach(e => {
    const errs = e.deleted ? [] : errorsFor(e.id);
    const hd = h('div', { class: 'chg-h' }, h('input', { type: 'checkbox', class: 'cb', 'data-fid': 'inc-' + e.id, checked: !S.skip[e.id], 'aria-label': 'Include ' + e.h.name, onchange: ev => { S.skip[e.id] = !ev.target.checked; renderDrawer(); } }),
      h('a', { role: 'link', tabindex: '0', onclick: () => { closeDrawer(); selectId(e.id); }, onkeydown: ev => { if (ev.key === 'Enter') { closeDrawer(); selectId(e.id); } } }, e.h.name), opSummary(e).map(o => h('span', { class: 'chip ' + (o === 'delete' ? 'err' : o === 'create' || o.startsWith('clone') ? 'ok' : 'acc') }, o)),
      e.conflict ? h('span', { class: 'chip err' }, 'conflict') : null, e.error ? h('span', { class: 'chip err' }, e.error.code) : null);
    const b = h('div', { class: 'chg-b' });
    if (e.conflict && e.conflict.theirs) { b.appendChild(h('div', { class: 'banner err', style: 'margin-bottom:.5rem' }, icon('warn'), h('div', { class: 'grow' }, 'Someone else changed this hologram on the server (revision ' + e.conflict.theirs.revision + ').'), h('div', { class: 'row wrap' }, h('button', { class: 'btn sm', onclick: () => conflictDiff(e.id) }, 'See diff'), h('button', { class: 'btn sm', onclick: () => keepMine(e.id) }, 'Keep mine'), h('button', { class: 'btn sm danger', onclick: () => reloadTheirs(e.id) }, 'Use theirs')))); }
    if (e.conflict && e.conflict.missing) b.appendChild(h('div', { class: 'banner err', style: 'margin-bottom:.5rem' }, icon('warn'), h('div', { class: 'grow' }, 'This hologram was deleted on the server.'), h('button', { class: 'btn sm', onclick: () => keepMineMissing(e.id) }, 'Create it again'), h('button', { class: 'btn sm danger', onclick: () => reloadTheirs(e.id) }, 'Discard mine')));
    if (e.error && !e.conflict) b.appendChild(h('div', { class: 'perr' }, 'Server: ' + (e.error.message || e.error.code)));
    errs.slice(0, 8).forEach(er => b.appendChild(h('div', { class: 'perr' }, (er.path ? er.path + ': ' : '') + er.message)));
    if (e.deleted) b.appendChild(h('div', { class: 'df del' }, h('span', { class: 'sg' }, '-'), h('span', null, 'The hologram "' + e.origName + '" and its ' + e.base.pages.reduce((a, p) => a + p.lines.length, 0) + ' lines will be deleted.')));
    else if (e.isNew) b.appendChild(h('div', null, h('div', { class: 'hint', style: 'margin-bottom:.25rem' }, e.h.pages.length + ' page' + (e.h.pages.length === 1 ? '' : 's') + ', ' + e.h.pages.reduce((a, p) => a + p.lines.length, 0) + ' line' + (e.h.pages.reduce((a, p) => a + p.lines.length, 0) === 1 ? '' : 's') + ' in ' + e.h.location.world), e.h.pages[0].lines.slice(0, 6).map(l => h('div', { class: 'df add' }, h('span', { class: 'sg' }, '+'), h('span', null, l.content)))));
    else b.appendChild(diffView(e.base, e.h));
    body.appendChild(h('div', { class: 'chg' + (errs.length || e.conflict ? ' err' : '') }, hd, b));
  });
  const applyBtn = h('button', { class: 'btn primary', id: 'apply-btn', 'data-fid': 'apply', disabled: !included.length || !!blocking.length || S.applying, onclick: applyAll }, icon('check'), S.applying ? 'Applying' : 'Apply ' + included.length + ' change' + (included.length === 1 ? '' : 's'));
  const foot = h('div', { class: 'dlg-f', style: 'align-items:center' },
    blocking.length ? h('span', { class: 'ferr', style: 'margin-right:auto;text-align:left' }, blocking.length + ' need' + (blocking.length === 1 ? 's' : '') + ' attention. Fix ' + (blocking.length === 1 ? 'it' : 'them') + ' or untick ' + (blocking.length === 1 ? 'it' : 'them') + '.') : h('span', { class: 'hint', style: 'margin-right:auto' }, 'Ctrl+Enter applies'),
    h('button', { class: 'btn', 'data-fid': 'close', onclick: closeDrawer }, 'Close'), applyBtn);
  const dlg = h('div', { class: 'dlg rv' + (first ? '' : ' no-anim'), role: 'dialog', 'aria-modal': 'true', 'aria-labelledby': 'rv-t' },
    h('h2', { class: 'dlg-h', id: 'rv-t' }, 'Review changes', h('span', { class: 'chip' }, ents.length), h('span', { class: 'spacer' }), h('button', { class: 'btn ghost icon', 'data-fid': 'x', 'aria-label': 'Close', onclick: closeDrawer }, icon('x', 18))), body, foot);
  const scrim = h('div', { class: 'scrim' + (first ? '' : ' no-anim'), onpointerdown: ev => { if (ev.target === scrim) closeDrawer(); } }, dlg);
  scrim.addEventListener('keydown', ev => { if (ev.key === 'Escape' && !dlgStack.length) { ev.stopPropagation(); ev.preventDefault(); closeDrawer(); } else trapTab(ev, dlg); });
  root.appendChild(scrim);
  const nb = $('.dlg-b', root); if (nb) nb.scrollTop = keepScroll;
  const target = fid && $('[data-fid="' + fid + '"]', root);
  if (target && !target.disabled) target.focus({ preventScroll: true });
  else if (first || fid) { const f = applyBtn.disabled ? $('[data-fid="close"]', root) : applyBtn; f.focus({ preventScroll: true }); }
}
async function applyAll() {
  if (S.applying) return;
  const ents = changedEntries().filter(e => !S.skip[e.id]);
  if (!ents.length) return;
  const plan = []; ents.forEach(e => planEntry(e).forEach(p => plan.push(p)));
  if (!plan.length) { transact(() => { ents.forEach(e => { delete S.drafts[e.id]; }); }, { full: true }); return; }
  if (plan.length > limits().maxChanges) { toast('You can apply up to ' + limits().maxChanges + ' changes at once. Untick a few holograms.', 'err'); return; }
  S.applying = true; renderTopbar(); renderDrawer();
  const stat = new Map(); ents.forEach(e => stat.set(e, { fail: null, renRev: null, lines: [] }));
  const send = async items => {
    items.sort((a, b) => OP_RANK[a.ch.op] - OP_RANK[b.ch.op]);
    const r = await api.call('POST', 'apply', { baseRevision: S.revision, changes: items.map(i => i.ch) });
    const res = (r && r.results) || [];
    items.forEach((it, i) => {
      const x = res[i], s = stat.get(it.e);
      if (x && x.ok) { if (it.kind === 'rename') s.renRev = x.revision; s.lines.push(it.kind + ' ok'); } else if (!s.fail) s.fail = x ? { code: x.error, message: x.message, fields: x.fields || [] } : { code: 'internal', message: 'No result from the server.', fields: [] };
    });
  };
  try {
    await send(plan.filter(p => p.ph === 1));
    const p2 = plan.filter(p => p.ph === 2 && !stat.get(p.e).fail);
    p2.forEach(p => { p.ch.baseRevision = stat.get(p.e).renRev; });
    if (p2.length) await send(p2);
  } catch (er) {
    S.applying = false; renderTopbar(); renderDrawer();
    if (er.message !== 'session') toast('Could not apply: ' + er.message + '. Nothing was lost. Try again.', 'err');
    return;
  }
  const results = []; const wasSel = S.sel; let newSel = null;
  try { await loadState(false); } catch (er) { toast('Applied, but reloading failed: ' + er.message, 'warn'); }
  stat.forEach((s, e) => {
    const nm = e.h.name;
    if (!s.fail) { results.push({ ok: true, name: nm, text: e.deleted ? 'deleted' : e.isNew ? 'created' : 'saved' }); delete S.drafts[e.id]; delete S.val[e.id]; if (wasSel === e.id && !e.deleted) newSel = entryId(nm); if (wasSel === e.id && e.deleted) newSel = '-'; }
    else {
      results.push({ ok: false, name: nm, text: s.fail.code + ': ' + (s.fail.message || '') });
      e.error = s.fail;
      if (s.renRev !== null) { e.origName = nm; e.base = Object.assign(clone(e.base), { name: nm }); e.baseRev = s.renRev; }
    }
  });
  checkConflicts();
  const ok = results.filter(r => r.ok).length, bad = results.length - ok;
  S.lastResults = results; S.applying = false; S.pollQueue = []; S.undo = []; S.redo = []; S.lastKey = '';
  if (newSel === '-') S.sel = null; else if (newSel && S.orig[newSel.slice(2)]) S.sel = newSel;
  prune(); saveDrafts();
  toast(ok + ' applied' + (bad ? '. ' + bad + ' could not be applied and stay as drafts.' : '.'), bad ? 'warn' : 'ok');
  renderAll(); if (S.drawer) renderDrawer();
}

/* ===================== keyboard ===================== */
document.addEventListener('keydown', ev => {
  const mod = ev.ctrlKey || ev.metaKey; const k = ev.key;
  const typing = /^(INPUT|TEXTAREA|SELECT)$/.test((ev.target.tagName || '')) || ev.target.isContentEditable;
  if (mod && k.toLowerCase() === 'z' && !ev.shiftKey) { if (dlgStack.length) return; ev.preventDefault(); undo(); }
  else if (mod && (k.toLowerCase() === 'y' || (k.toLowerCase() === 'z' && ev.shiftKey))) { if (dlgStack.length) return; ev.preventDefault(); redo(); }
  else if (mod && k.toLowerCase() === 's') { ev.preventDefault(); if (!S.drawer) openReview(); }
  else if (mod && k === 'Enter' && S.drawer) { ev.preventDefault(); applyAll(); }
  else if (k === 'Escape') { if (openPop) { closePop(); } else if (dlgStack.length) { /* dialog handles it */ } else if (S.drawer) closeDrawer(); else if ($('#app').classList.contains('sb-open')) { toggleNav(false); const t = $('.navtoggle'); if (t) t.focus(); } }
  else if (!typing && !mod && k === '/') { ev.preventDefault(); const s = $('#search'); if (s) s.focus(); }
  else if (!typing && !mod && k === '?') { ev.preventDefault(); showHelp(); }
});

/* ===================== boot ===================== */
async function init() {
  applyTheme(themeMode());
  document.body.appendChild(h('datalist', { id: 'dl-materials' }, MATERIALS.map(m => h('option', { value: m }))));
  document.body.appendChild(h('datalist', { id: 'dl-sounds' }, SOUNDS.map(m => h('option', { value: m }))));
  buildSidebar(); renderAll();
  $('#navscrim').addEventListener('click', () => toggleNav(false));
  for (;;) {
    try { await loadState(true); netOk(); break; }
    catch (e) { if (S.closed) return; netFail(e); await waitRetry(Math.min(15000, 1000 * Math.pow(2, Math.min(S.net.attempt, 4)))); }
  }
  renderAll();
  startLive();
}
/* tracks the pointer so that no region is re-rendered between pointerdown and click */
(function trackPointer() {
  const region = t => { const el = t && t.closest ? t.closest('#topbar,#sidebar') : null; return el ? el.id : 'main'; };
  document.addEventListener('pointerdown', ev => {
    S.ptr = true; S.ptrT = Date.now(); S.ptrIn = region(ev.target); S.clickSeen = false;
    const r = ev.target.closest && ev.target.closest('.hi'); S.ptrRow = r && !ev.target.closest('.cb,.hi-more') ? r.getAttribute('data-id') : null;
  }, true);
  const up = ev => {
    if (!S.ptr) return;
    S.ptr = false; S.ptrIn = null;
    const down = S.ptrRow; S.ptrRow = null;
    const r = ev.target && ev.target.closest ? ev.target.closest('.hi') : null; const upRow = r && !ev.target.closest('.cb,.hi-more') ? r.getAttribute('data-id') : null;
    setTimeout(() => {
      /* the click normally selects the row; if the row was replaced under the pointer, select it here */
      if (ev.type === 'pointerup' && down && down === upRow && !S.clickSeen && S.sel !== down && workH(down)) selectId(down);
      if (S.allDirty) { S.allDirty = false; renderAll(); } else { if (S.tbDirty) renderTopbar(); if (S.sbDirty) renderSidebar(); }
    }, 0);
  };
  document.addEventListener('pointerup', up, true); document.addEventListener('pointercancel', up, true);
  window.addEventListener('blur', () => { S.ptr = false; S.ptrIn = null; });
})();
if (/[?&]debug=1\b/.test(location.search)) window.__dh = { S, mutate, moveLine, moveAction, undo, redo, changedEntries, applyAll, planEntry, diffRows, toYaml, yamlToHologram, parseYaml, renderMc, colorPass, expandAnims, selectId, errorsFor, workH, movePage };
init();
})();
