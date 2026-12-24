/*
 * Hologram editor: mob geometry data (window.MCMobs). Geometry numbers only, no assets.
 * Layout: cube sizes, pivots, rotations, texture sizes and UV offsets of the Java Edition entity
 * models, written in the vanilla "model part" style (y down, pivot offsets relative to the parent)
 * and converted once at load time into the editor format documented in docs/EDITOR-MOBS.md
 * (pixels, y up, absolute rest-pose pivots, degrees).
 * Texture paths are relative to assets/minecraft/textures/ of the client jar; nothing is shipped.
 */
(function (root) {
  'use strict';

  /* ---- vanilla-style definition helpers (y down, offsets relative to the parent part) ---- */
  // B(u, v, x, y, z, w, h, d, inflate, mirror)  = texOffs(u,v).addBox(x,y,z,w,h,d,inflate) [.mirror()]
  const B = (u, v, x, y, z, w, h, d, g, m) => ({ u, v, x, y, z, w, h, d, g: g || 0, m: m ? 1 : 0 });
  // P(name, [ox,oy,oz], [rx,ry,rz] degrees, cubes, children)
  const P = (name, off, rot, cubes, kids) => ({ name, off: off || [0, 0, 0], rot: rot || [0, 0, 0], cubes: cubes || [], kids: kids || [] });
  const hid = p => { p.hid = true; return p; }; // part exists in the model but is hidden in the idle look
  const scl = (p, s) => { p.scl = s; return p; }; // optional per-part scale about the pivot (baby heads)
  const H = 90; // quarter turn in degrees, for the many "rotated by PI/2" bodies

  const DEFS = {};   // id -> definition
  function def(id, d) { d.id = id; DEFS[id] = d; return d; }

  /* ---- shared layouts ---- */

  // Biped (HumanoidModel); g = inflate for the armor-like layers, yo = vertical offset.
  function humanoid(o) {
    o = o || {}; const g = o.g || 0, yo = o.yo || 0, up = o.armsUp ? [-H, 0, 0] : null;
    return [
      P('head', [0, yo, 0], 0, [B(0, 0, -4, -8, -4, 8, 8, 8, g)]),
      P('hat', [0, yo, 0], 0, o.noHat ? [] : [B(32, 0, -4, -8, -4, 8, 8, 8, g + 0.5)]),
      P('body', [0, yo, 0], 0, [B(16, 16, -4, 0, -2, 8, 12, 4, g)]),
      P('right_arm', [-5, 2 + yo, 0], up, [B(40, 16, -3, -2, -2, 4, 12, 4, g)]),
      P('left_arm', [5, 2 + yo, 0], up, [B(40, 16, -1, -2, -2, 4, 12, 4, g, 1)]),
      P('right_leg', [-1.9, 12 + yo, 0], 0, [B(0, 16, -2, 0, -2, 4, 12, 4, g)]),
      P('left_leg', [1.9, 12 + yo, 0], 0, [B(0, 16, -2, 0, -2, 4, 12, 4, g, 1)])
    ].filter(p => p.cubes.length);
  }
  // Skeleton family (thin limbs)
  function skeleton(g) {
    g = g || 0;
    return [
      P('head', [0, 0, 0], 0, [B(0, 0, -4, -8, -4, 8, 8, 8, g)]),
      P('hat', [0, 0, 0], 0, [B(32, 0, -4, -8, -4, 8, 8, 8, g + 0.5)]),
      P('body', [0, 0, 0], 0, [B(16, 16, -4, 0, -2, 8, 12, 4, g)]),
      P('right_arm', [-5, 2, 0], 0, [B(40, 16, -1, -2, -1, 2, 12, 2, g)]),
      P('left_arm', [5, 2, 0], 0, [B(40, 16, -1, -2, -1, 2, 12, 2, g, 1)]),
      P('right_leg', [-2, 12, 0], 0, [B(0, 16, -1, 0, -1, 2, 12, 2, g)]),
      P('left_leg', [2, 12, 0], 0, [B(0, 16, -1, 0, -1, 2, 12, 2, g, 1)])
    ].filter(p => p.cubes.length);
  }
  // Modern 64x64 player layout (PlayerModel). slim = 3 px wide arms. overlay = jacket/sleeves/pants/hat.
  function player(slim, o) {
    o = o || {}; const aw = slim ? 3 : 4, ay = slim ? 2.5 : 2, ov = o.overlay !== false;
    const arm = (side, g) => side < 0
      ? [B(40, g ? 32 : 16, -(slim ? 2 : 3), -2, -2, aw, 12, 4, g)]
      : [B(32 + (g ? 16 : 0), 48, -1, -2, -2, aw, 12, 4, g)];
    const ps = [
      P('head', 0, 0, [B(0, 0, -4, -8, -4, 8, 8, 8)]),
      P('body', 0, 0, [B(16, 16, -4, 0, -2, 8, 12, 4)]),
      P('right_arm', [-5, ay, 0], 0, arm(-1, 0)),
      P('left_arm', [5, ay, 0], 0, arm(1, 0)),
      P('right_leg', [-1.9, 12, 0], 0, [B(0, 16, -2, 0, -2, 4, 12, 4)]),
      P('left_leg', [1.9, 12, 0], 0, [B(16, 48, -2, 0, -2, 4, 12, 4)])
    ];
    if (ov) ps.push(
      P('hat', 0, 0, [B(32, 0, -4, -8, -4, 8, 8, 8, 0.5)]),
      P('jacket', 0, 0, [B(16, 32, -4, 0, -2, 8, 12, 4, 0.25)]),
      P('right_sleeve', [-5, ay, 0], 0, arm(-1, 0.25)),
      P('left_sleeve', [5, ay, 0], 0, arm(1, 0.25)),
      P('right_pants', [-1.9, 12, 0], 0, [B(0, 32, -2, 0, -2, 4, 12, 4, 0.25)]),
      P('left_pants', [1.9, 12, 0], 0, [B(0, 48, -2, 0, -2, 4, 12, 4, 0.25)]));
    return ps;
  }
  // Villager / witch / illager share the 64x64 "villager" layout. o: nose, arms (folded), pose
  function villagerBase(o) {
    o = o || {};
    const nose = P('nose', [0, -2, 0], 0, [B(24, 0, -1, -1, -6, 2, 4, 2)]);
    let hat = null;
    if (o.hat === 'illager') hat = hid(P('hat', 0, 0, [B(32, 0, -4, -10, -4, 8, 10, 8, 0.45)]));
    else if (o.hat) {
      hat = P('hat', 0, 0, [B(32, 0, -4, -10, -4, 8, 10, 8, 0.51)], [hid(P('hat_rim', 0, [-H, 0, 0], [B(30, 47, -8, -8, -6, 16, 16, 1)]))]);
      if (o.hat === 'villager') hid(hat);
    }
    const kids = (o.headKids || []).concat([nose]).concat(hat ? [hat] : []);
    const parts = [
      P('head', 0, 0, [B(0, 0, -4, -10, -4, 8, 10, 8)], kids),
      P('body', 0, 0, [B(16, 20, -4, 0, -3, 8, 12, 6), B(0, 38, -4, 0, -3, 8, 18, 6, 0.5)]),
      P('arms', [0, 3, -1], [-43, 0, 0], [B(44, 22, -8, -2, -2, 4, 8, 4), B(44, 22, 4, -2, -2, 4, 8, 4, 0, 1), B(40, 38, -4, 2, -2, 8, 4, 4)]),
      P('right_leg', [-2, 12, 0], 0, [B(0, 22, -2, 0, -2, 4, 12, 4)]),
      P('left_leg', [2, 12, 0], 0, [B(0, 22, -2, 0, -2, 4, 12, 4, 0, 1)])
    ];
    if (o.hat === 'illager') parts.push(
      hid(P('right_arm', [-5, 2, 0], 0, [B(40, 46, -3, -2, -2, 4, 12, 4)])),
      hid(P('left_arm', [5, 2, 0], 0, [B(40, 46, -1, -2, -2, 4, 12, 4, 0, 1)])));
    return parts;
  }
  // Quadruped (QuadrupedModel): head, body (rotated), four legs. legH = leg height.
  function quadruped(o) {
    const lh = o.legH || 6, g = o.g || 0;
    return [
      P('head', [0, 18 - lh, -6], 0, o.head),
      P('body', [0, 17 - lh, 2], [H, 0, 0], o.body || [B(28, 8, -5, -10, -7, 10, 16, 8, g)]),
      P('right_hind_leg', [-3, 24 - lh, 7], 0, [B(0, 16, -2, 0, -2, 4, lh, 4, g)]),
      P('left_hind_leg', [3, 24 - lh, 7], 0, [B(0, 16, -2, 0, -2, 4, lh, 4, g, o.noMirror ? 0 : 1)]),
      P('right_front_leg', [-3, 24 - lh, -5], 0, [B(0, 16, -2, 0, -2, 4, lh, 4, g)]),
      P('left_front_leg', [3, 24 - lh, -5], 0, [B(0, 16, -2, 0, -2, 4, lh, 4, g, o.noMirror ? 0 : 1)])
    ];
  }

    /* ================= biped / illager family ================= */
  const ZB = { h: 1.95, w: 0.6, eye: 1.74 };
  def('zombie', Object.assign({ tex: 'entity/zombie/zombie.png', W: 64, H: 64, parts: humanoid({ armsUp: 1 }), variants: ['entity/zombie/zombie_baby.png (baby model differs)'] }, ZB));
  def('husk', Object.assign({ tex: 'entity/zombie/husk.png', W: 64, H: 64, scale: 1.0625, parts: humanoid({ armsUp: 1 }) }, ZB));
  const drowned = g => {
    const ps = humanoid({ g, armsUp: 1 });
    ps.forEach(p => { if (p.name === 'left_arm') p.cubes = [B(32, 48, -1, -2, -2, 4, 12, 4, g)]; if (p.name === 'left_leg') p.cubes = [B(16, 48, -2, 0, -2, 4, 12, 4, g)]; });
    return ps.filter(p => p.name !== 'hat' || !g);
  };
  def('drowned', Object.assign({ tex: 'entity/zombie/drowned.png', W: 64, H: 64, parts: drowned(0), layers: [{ tex: 'entity/zombie/drowned_outer_layer.png', parts: drowned(0.25) }] }, ZB));
  def('zombie_villager', Object.assign({ tex: 'entity/zombie_villager/zombie_villager.png', W: 64, H: 64,
    // professions/biomes: entity/zombie_villager/profession/<name>.png and .../type/<biome>.png overlays
    parts: [
      P('head', 0, 0, [B(0, 0, -4, -10, -4, 8, 10, 8)], [P('nose', 0, 0, [B(24, 0, -1, -3, -6, 2, 4, 2)])]),
      P('hat', 0, 0, [B(32, 0, -4, -10, -4, 8, 10, 8, 0.5)]),
      P('body', 0, 0, [B(16, 20, -4, 0, -3, 8, 12, 6), B(0, 38, -4, 0, -3, 8, 18, 6, 0.5)]),
      P('right_arm', [-5, 2, 0], [-H, 0, 0], [B(44, 22, -3, -2, -2, 4, 12, 4)]),
      P('left_arm', [5, 2, 0], [-H, 0, 0], [B(44, 22, -1, -2, -2, 4, 12, 4, 0, 1)]),
      P('right_leg', [-2, 12, 0], 0, [B(0, 22, -2, 0, -2, 4, 12, 4)]),
      P('left_leg', [2, 12, 0], 0, [B(0, 22, -2, 0, -2, 4, 12, 4, 0, 1)])
    ] }, ZB));
  def('skeleton', { tex: 'entity/skeleton/skeleton.png', W: 64, H: 32, h: 1.99, w: 0.6, eye: 1.74, parts: skeleton() });
  def('stray', { tex: 'entity/skeleton/stray.png', W: 64, H: 32, h: 1.99, w: 0.6, eye: 1.74, parts: skeleton(),
    layers: [{ tex: 'entity/skeleton/stray_overlay.png', parts: skeleton(0.25) }] });
  def('wither_skeleton', { tex: 'entity/skeleton/wither_skeleton.png', W: 64, H: 32, scale: 1.2, h: 2.4, w: 0.7, eye: 2.1, parts: skeleton() });

  function piglinParts() {
    const ps = player(false).filter(p => p.name !== 'hat');
    ps[0] = P('head', 0, 0, [B(0, 0, -5, -8, -4, 10, 8, 8), B(31, 1, -2, -4, -5, 4, 4, 1), B(2, 4, 2, -2, -5, 1, 2, 1), B(2, 0, -3, -2, -5, 1, 2, 1)], [
      P('left_ear', [4.5, -6, 0], [0, 0, -30], [B(51, 6, 0, 0, -2, 1, 5, 4)]),
      P('right_ear', [-4.5, -6, 0], [0, 0, 30], [B(39, 6, -1, 0, -2, 1, 5, 4)])]);
    return ps;
  }
  def('piglin', { tex: 'entity/piglin/piglin.png', W: 64, H: 64, h: 1.95, w: 0.6, eye: 1.79, parts: piglinParts(), variants: ['entity/piglin/piglin_brute.png'] });
  def('piglin_brute', { tex: 'entity/piglin/piglin_brute.png', W: 64, H: 64, h: 1.95, w: 0.6, eye: 1.79, parts: piglinParts() });
  def('zombified_piglin', { tex: 'entity/piglin/zombified_piglin.png', W: 64, H: 64, h: 1.95, w: 0.6, eye: 1.79,
    parts: piglinParts().map(p => { if (p.name === 'head') p.kids = p.kids.filter(k => k.name !== 'right_ear'); return p.name.endsWith('_arm') ? Object.assign(p, { rot: [-H, 0, 0] }) : p; }) });

  // Player: default Steve (wide) / Alex (slim); skin overlays are part of the model.
  def('player', { tex: 'entity/player/wide/steve.png', W: 64, H: 64, h: 1.8, w: 0.6, eye: 1.62, parts: player(false),
    variants: ['entity/player/slim/alex.png (use player_slim)', 'any 64x64 skin PNG works as the texture'] });
  def('player_slim', { tex: 'entity/player/slim/alex.png', W: 64, H: 64, h: 1.8, w: 0.6, eye: 1.62, parts: player(true) });

  def('villager', { tex: 'entity/villager/villager.png', W: 64, H: 64, h: 1.95, w: 0.6, eye: 1.62, parts: villagerBase({ hat: 'villager' }),
    variants: ['entity/villager/type/<biome>.png', 'entity/villager/profession/<job>.png', 'entity/villager/profession_level/<level>.png'] });
  def('wandering_trader', { tex: 'entity/wandering_trader/wandering_trader.png', W: 64, H: 64, h: 1.95, w: 0.6, eye: 1.62, parts: villagerBase({ hat: 'trader' }) });
  def('witch', { tex: 'entity/witch/witch.png', W: 64, H: 128, h: 1.95, w: 0.6, eye: 1.62, parts: (function () {
    const ps = villagerBase({ headKids: [P('hat', [-5, -10.03, -5], 0, [B(0, 64, 0, 0, 0, 10, 2, 10)], [
      P('hat2', [1.75, -4, 2], [-3, 0, 1.5], [B(0, 76, 0, 0, 0, 7, 4, 7)], [
        P('hat3', [1.75, -4, 2], [-6, 0, 3], [B(0, 87, 0, 0, 0, 4, 4, 4)], [
          P('hat4', [1.75, -2, 2], [-12, 0, 6], [B(0, 95, 0, 0, 0, 1, 2, 1, -0.25)])])])])] });
    ps[0].kids[ps[0].kids.length - 1].kids.push(P('mole', [0, -2, 0], 0, [B(0, 0, 0, 3, -6.75, 1, 1, 1, -0.25)]));
    return ps;
  })() });
  const IL = { W: 64, H: 64, h: 1.95, w: 0.6, eye: 1.62 };
  def('evoker', Object.assign({ tex: 'entity/illager/evoker.png', parts: villagerBase({ hat: 'illager' }) }, IL));
  def('illusioner', Object.assign({ tex: 'entity/illager/illusioner.png', parts: villagerBase({ hat: 'illager' }) }, IL));
  def('vindicator', Object.assign({ tex: 'entity/illager/vindicator.png', parts: villagerBase({ hat: 'illager' }) }, IL));
  def('pillager', Object.assign({ tex: 'entity/illager/pillager.png', parts: villagerBase({ hat: 'illager' }).filter(p => p.name !== 'arms').map(p => { delete p.hid; return p; }).concat([]) }, IL));

  def('enderman', { tex: 'entity/enderman/enderman.png', W: 64, H: 32, h: 2.9, w: 0.6, eye: 2.55, parts: [
    P('head', [0, -14, 0], 0, [B(0, 0, -4, -8, -4, 8, 8, 8)]),
    P('hat', [0, -14, 0], 0, [B(0, 16, -4, -8, -4, 8, 8, 8, -0.5)]),
    P('body', [0, -14, 0], 0, [B(32, 16, -4, 0, -2, 8, 12, 4)]),
    P('right_arm', [-5, -12, 0], 0, [B(56, 0, -1, -2, -1, 2, 30, 2)]),
    P('left_arm', [5, -12, 0], 0, [B(56, 0, -1, -2, -1, 2, 30, 2, 0, 1)]),
    P('right_leg', [-2, -6, 0], 0, [B(56, 0, -1, 0, -1, 2, 30, 2)]),
    P('left_leg', [2, -6, 0], 0, [B(56, 0, -1, 0, -1, 2, 30, 2, 0, 1)])] });
  def('iron_golem', { tex: 'entity/iron_golem/iron_golem.png', W: 128, H: 128, h: 2.7, w: 1.4, eye: 2.35, parts: [
    P('head', [0, -7, -2], 0, [B(0, 0, -4, -12, -5.5, 8, 10, 8), B(24, 0, -1, -5, -7.5, 2, 4, 2)]),
    P('body', [0, -7, 0], 0, [B(0, 40, -9, -2, -6, 18, 12, 11), B(0, 70, -4.5, 10, -3, 9, 5, 6, 0.5)]),
    P('right_arm', [0, -7, 0], 0, [B(60, 21, -13, -2.5, -3, 4, 30, 6)]),
    P('left_arm', [0, -7, 0], 0, [B(60, 58, 9, -2.5, -3, 4, 30, 6)]),
    P('right_leg', [-4, 11, 0], 0, [B(37, 0, -3.5, -3, -3, 6, 16, 5)]),
    P('left_leg', [5, 11, 0], 0, [B(60, 0, -3.5, -3, -3, 6, 16, 5)])] });
  def('snow_golem', { tex: 'entity/snow_golem/snow_golem.png', W: 64, H: 64, h: 1.9, w: 0.7, eye: 1.7, parts: [
    P('head', [0, 4, 0], 0, [B(0, 0, -4, -8, -4, 8, 8, 8, -0.5)]),
    P('right_arm', [5, 6, -1], [0, 0, 57], [B(32, 0, -1, 0, -1, 12, 2, 2, -0.5)]),
    P('left_arm', [-5, 6, 1], [0, 180, 57], [B(32, 0, -1, 0, -1, 12, 2, 2, -0.5)]),
    P('upper_body', [0, 13, 0], 0, [B(0, 16, -5, -10, -5, 10, 10, 10, -0.5)]),
    P('lower_body', [0, 24, 0], 0, [B(0, 36, -6, -12, -6, 12, 12, 12, -0.5)])] });

  /* ================= arthropods, farm animals, canines, felines ================= */
  def('creeper', { tex: 'entity/creeper/creeper.png', W: 64, H: 32, h: 1.7, w: 0.6, eye: 1.445, parts: [
    P('head', [0, 6, 0], 0, [B(0, 0, -4, -8, -4, 8, 8, 8)]),
    P('body', [0, 6, 0], 0, [B(16, 16, -4, 0, -2, 8, 12, 4)]),
    P('right_hind_leg', [-2, 18, 4], 0, [B(0, 16, -2, 0, -2, 4, 6, 4)]),
    P('left_hind_leg', [2, 18, 4], 0, [B(0, 16, -2, 0, -2, 4, 6, 4)]),
    P('right_front_leg', [-2, 18, -4], 0, [B(0, 16, -2, 0, -2, 4, 6, 4)]),
    P('left_front_leg', [2, 18, -4], 0, [B(0, 16, -2, 0, -2, 4, 6, 4)])] });
  function spiderParts() {
    const leg = (n, side, z, yr, zr) => P(n, [side * 4, 15, z], [0, yr, zr], [side < 0 ? B(18, 0, -15, -1, -1, 16, 2, 2) : B(18, 0, -1, -1, -1, 16, 2, 2)]);
    return [
      P('head', [0, 15, -3], 0, [B(32, 4, -4, -4, -8, 8, 8, 8)]),
      P('body0', [0, 15, 0], 0, [B(0, 0, -3, -3, -3, 6, 6, 6)]),
      P('body1', [0, 15, 9], 0, [B(0, 12, -5, -4, -6, 10, 8, 12)]),
      leg('right_hind_leg', -1, 2, 45, -45), leg('left_hind_leg', 1, 2, -45, 45),
      leg('right_middle_hind_leg', -1, 1, 22.5, -33.3), leg('left_middle_hind_leg', 1, 1, -22.5, 33.3),
      leg('right_middle_front_leg', -1, 0, -22.5, -33.3), leg('left_middle_front_leg', 1, 0, 22.5, 33.3),
      leg('right_front_leg', -1, -1, -45, -45), leg('left_front_leg', 1, -1, 45, 45)];
  }
  def('spider', { tex: 'entity/spider/spider.png', W: 64, H: 32, h: 0.9, w: 1.4, eye: 0.65, parts: spiderParts() });
  def('cave_spider', { tex: 'entity/spider/cave_spider.png', W: 64, H: 32, scale: 0.7, h: 0.5, w: 0.7, eye: 0.45, parts: spiderParts() });

  def('pig', { tex: 'entity/pig/pig_temperate.png', W: 64, H: 64, h: 0.9, w: 0.9, eye: 0.595,
    // variants: entity/pig/pig_cold.png (fluffy model in newer versions), pig_warm.png; saddle layer in entity/equipment
    parts: quadruped({ head: [B(0, 0, -4, -4, -8, 8, 8, 8), B(16, 16, -2, 0, -9, 4, 3, 1)] }) });
  def('cow', { tex: 'entity/cow/cow_temperate.png', W: 64, H: 64, h: 1.4, w: 0.9, eye: 1.3,
    // variants: entity/cow/cow_cold.png, cow_warm.png
    parts: cowParts() });
  function cowParts() {
    return [
      P('head', [0, 4, -8], 0, [B(0, 0, -4, -4, -6, 8, 8, 6), B(22, 0, -5, -5, -4, 1, 3, 1), B(22, 0, 4, -5, -4, 1, 3, 1)]),
      P('body', [0, 5, 2], [H, 0, 0], [B(18, 4, -6, -10, -7, 12, 18, 10), B(52, 0, -2, 2, -8, 4, 6, 1)]),
      P('right_hind_leg', [-4, 12, 7], 0, [B(0, 16, -2, 0, -2, 4, 12, 4)]),
      P('left_hind_leg', [4, 12, 7], 0, [B(0, 16, -2, 0, -2, 4, 12, 4, 0, 1)]),
      P('right_front_leg', [-4, 12, -6], 0, [B(0, 16, -2, 0, -2, 4, 12, 4)]),
      P('left_front_leg', [4, 12, -6], 0, [B(0, 16, -2, 0, -2, 4, 12, 4, 0, 1)])];
  }
  def('mooshroom', { tex: 'entity/cow/mooshroom_red.png', W: 64, H: 64, h: 1.4, w: 0.9, eye: 1.3, parts: cowParts(), variants: ['entity/cow/mooshroom_brown.png'] });
  const sheepParts = g => {
    const lh = 12;
    return [
      P('head', [0, 6, -8], 0, [g ? B(0, 0, -3, -4, -4, 6, 6, 6, 0.6) : B(0, 0, -3, -4, -6, 6, 6, 8)]),
      P('body', [0, 5, 2], [H, 0, 0], [g ? B(28, 8, -4, -10, -7, 8, 16, 6, 1.75) : B(28, 8, -4, -10, -7, 8, 16, 6)]),
      P('right_hind_leg', [-3, 12, 7], 0, [g ? B(0, 16, -2, 0, -2, 4, 6, 4, 0.5) : B(0, 16, -2, 0, -2, 4, lh, 4)]),
      P('left_hind_leg', [3, 12, 7], 0, [g ? B(0, 16, -2, 0, -2, 4, 6, 4, 0.5, 1) : B(0, 16, -2, 0, -2, 4, lh, 4, 0, 1)]),
      P('right_front_leg', [-3, 12, -5], 0, [g ? B(0, 16, -2, 0, -2, 4, 6, 4, 0.5) : B(0, 16, -2, 0, -2, 4, lh, 4)]),
      P('left_front_leg', [3, 12, -5], 0, [g ? B(0, 16, -2, 0, -2, 4, 6, 4, 0.5, 1) : B(0, 16, -2, 0, -2, 4, lh, 4, 0, 1)])];
  };
  def('sheep', { tex: 'entity/sheep/sheep.png', W: 64, H: 32, h: 1.3, w: 0.9, eye: 1.235, parts: sheepParts(0),
    // wool is tinted by the dye colour in game (default white); undercoat texture: entity/sheep/sheep_wool_undercoat.png
    layers: [{ tex: 'entity/sheep/sheep_wool.png', W: 64, H: 32, parts: sheepParts(1) }] });
  def('chicken', { tex: 'entity/chicken/chicken_temperate.png', W: 64, H: 32, h: 0.7, w: 0.4, eye: 0.644,
    // variants: entity/chicken/chicken_cold.png, chicken_warm.png
    parts: [
      P('head', [0, 15, -4], 0, [B(0, 0, -2, -6, -2, 4, 6, 3), B(14, 0, -2, -4, -4, 4, 2, 2), B(14, 4, -1, -2, -3, 2, 2, 2)]),
      P('body', [0, 16, 0], [H, 0, 0], [B(0, 9, -3, -4, -3, 6, 8, 6)]),
      P('right_leg', [-2, 19, 1], 0, [B(26, 0, -1, 0, -3, 3, 5, 3)]),
      P('left_leg', [1, 19, 1], 0, [B(26, 0, -1, 0, -3, 3, 5, 3)]),
      P('right_wing', [-4, 13, 0], 0, [B(24, 13, 0, 0, -3, 1, 4, 6)]),
      P('left_wing', [4, 13, 0], 0, [B(24, 13, -1, 0, -3, 1, 4, 6)])] });

  function horseParts(o) {
    o = o || {};
    const leg = (n, x, z, m) => P(n, [x, 14, z], 0, [B(48, 21, m ? -1 : -3, -1.01, -1, 4, 11, 4, 0, m)]);
    const earH = o.donkey ? [] : [B(19, 16, 0.55, -13, 4, 2, 3, 1, -0.001), B(19, 16, -2.55, -13, 4, 2, 3, 1, -0.001)];
    const donkeyEars = o.donkey ? [
      P('left_ear', [1.25, -10, 4], [0, 0, 15], [B(0, 12, -1, -7, 0, 2, 7, 1)]),
      P('right_ear', [-1.25, -10, 4], [0, 0, -15], [B(0, 12, -1, -7, 0, 2, 7, 1)])] : [];
    const chests = o.donkey ? [hid(P('left_chest', [6, -8, 0], [0, -H, 0], [B(26, 21, -3, 0, -3, 8, 8, 3)])), hid(P('right_chest', [-6, -8, 0], [0, H, 0], [B(26, 21, -3, 0, -3, 8, 8, 3)]))] : [];
    return chests.concat([
      P('body', [0, 11, 5], 0, [B(0, 32, -5, -8, -17, 10, 10, 22)]),
      P('tail', [0, 3, 10], [30, 0, 0], [B(42, 36, -1.5, 0, 0, 3, 14, 4)]),
      P('head_parts', [0, 4, -12], [30, 0, 0], [B(0, 35, -2, -11, -2, 4, 12, 7)], [
        P('head', 0, 0, [B(0, 13, -3, -11, -5, 6, 5, 7), B(0, 25, -2, -11, -7, 4, 5, 5)].concat(earH), donkeyEars),
        P('mane', 0, 0, [B(56, 36, -1, -11, 5.01, 2, 16, 2)])]),
      leg('left_hind_leg', 4, 7, 0), leg('right_hind_leg', -4, 7, 1),
      leg('left_front_leg', 4, -12, 0), leg('right_front_leg', -4, -12, 1)]);
  }
  def('horse', { tex: 'entity/horse/horse_brown.png', W: 64, H: 64, h: 1.6, w: 1.3964844, eye: 1.52, parts: horseParts(),
    // coats: entity/horse/horse_<black|brown|chestnut|creamy|darkbrown|gray|white>.png; markings overlays horse_markings_*.png
    variants: ['entity/horse/horse_white.png', 'entity/horse/horse_skeleton.png', 'entity/horse/horse_zombie.png'] });
  def('donkey', { tex: 'entity/horse/donkey.png', W: 64, H: 64, scale: 0.87, h: 1.5, w: 1.3964844, eye: 1.4, parts: horseParts({ donkey: 1 }) });
  def('mule', { tex: 'entity/horse/mule.png', W: 64, H: 64, scale: 0.92, h: 1.6, w: 1.3964844, eye: 1.5, parts: horseParts({ donkey: 1 }) });
  def('skeleton_horse', { tex: 'entity/horse/horse_skeleton.png', W: 64, H: 64, h: 1.6, w: 1.3964844, eye: 1.52, parts: horseParts() });
  def('zombie_horse', { tex: 'entity/horse/horse_zombie.png', W: 64, H: 64, h: 1.6, w: 1.3964844, eye: 1.52, parts: horseParts() });

  def('wolf', { tex: 'entity/wolf/wolf.png', W: 64, H: 32, h: 0.85, w: 0.6, eye: 0.68,
    // variants: entity/wolf/wolf_<pale|ashen|black|chestnut|rusty|snowy|spotted|striped|woods>[_tame|_angry].png
    variants: ['entity/wolf/wolf_tame.png', 'entity/wolf/wolf_angry.png', 'entity/wolf/wolf_collar.png (tint layer)'],
    parts: [
      P('head', [-1, 13.5, -7], 0, [B(0, 0, -2, -3, -2, 6, 6, 4), B(16, 14, -2, -5, 0, 2, 2, 1), B(16, 14, 2, -5, 0, 2, 2, 1), B(0, 10, -0.5, 0, -5, 3, 3, 4)]),
      P('body', [0, 14, 2], [H, 0, 0], [B(18, 14, -3, -2, -3, 6, 9, 6)]),
      P('upper_body', [-1, 14, -3], [H, 0, 0], [B(21, 0, -3, -3, -3, 8, 6, 7)]),
      P('right_hind_leg', [-2.5, 16, 7], 0, [B(0, 18, 0, 0, -1, 2, 8, 2)]),
      P('left_hind_leg', [0.5, 16, 7], 0, [B(0, 18, 0, 0, -1, 2, 8, 2)]),
      P('right_front_leg', [-2.5, 16, -4], 0, [B(0, 18, 0, 0, -1, 2, 8, 2)]),
      P('left_front_leg', [0.5, 16, -4], 0, [B(0, 18, 0, 0, -1, 2, 8, 2)]),
      P('tail', [-1, 12, 8], [36, 0, 0], [B(9, 18, 0, 0, -1, 2, 8, 2)])] });
  function catParts() {
    return [
      P('head', [0, 15, -9], 0, [B(0, 0, -2.5, -2, -3, 5, 4, 5), B(0, 24, -1.5, -0.001, -4, 3, 2, 2), B(0, 10, -2, -3, 0, 1, 1, 2), B(6, 10, 1, -3, 0, 1, 1, 2)]),
      P('body', [0, 12, -10], [H, 0, 0], [B(20, 0, -2, 3, -8, 4, 16, 6)]),
      P('tail1', [0, 15, 8], [51.5, 0, 0], [B(0, 15, -0.5, 0, 0, 1, 8, 1)]),
      P('tail2', [0, 20, 14], [99, 0, 0], [B(4, 15, -0.5, 0, 0, 1, 8, 1)]),
      P('back_left_leg', [1.1, 18, 5], 0, [B(8, 13, -1, 0, 1, 2, 6, 2)]),
      P('back_right_leg', [-1.1, 18, 5], 0, [B(8, 13, -1, 0, 1, 2, 6, 2)]),
      P('front_left_leg', [1.2, 14.1, -5], 0, [B(40, 0, -1, 0, 0, 2, 10, 2)]),
      P('front_right_leg', [-1.2, 14.1, -5], 0, [B(40, 0, -1, 0, 0, 2, 10, 2)])];
  }
  def('cat', { tex: 'entity/cat/cat_tabby.png', W: 64, H: 32, scale: 0.8, h: 0.7, w: 0.6, eye: 0.35, parts: catParts(),
    // variants: entity/cat/cat_<tabby|black|red|siamese|british_shorthair|calico|persian|ragdoll|white|jellie|all_black>.png, cat_collar.png
    variants: ['entity/cat/cat_black.png', 'entity/cat/cat_collar.png'] });
  def('ocelot', { tex: 'entity/cat/ocelot.png', W: 64, H: 32, h: 0.7, w: 0.6, eye: 0.35, parts: catParts() });
  def('fox', { tex: 'entity/fox/fox.png', W: 48, H: 32, h: 0.7, w: 0.6, eye: 0.4, variants: ['entity/fox/fox_snow.png', 'entity/fox/fox_sleep.png'], parts: [
    P('head', [-1, 16.5, -3], 0, [B(1, 5, -3, -2, -5, 8, 6, 6), B(8, 1, -3, -4, -4, 2, 2, 1), B(15, 1, 3, -4, -4, 2, 2, 1), B(6, 18, -1, 2.01, -8, 4, 2, 3)]),
    P('body', [0, 16, -6], [H, 0, 0], [B(24, 15, -3, 3, -3, 6, 11, 6)]),
    P('right_hind_leg', [-5, 17.5, 7], 0, [B(13, 24, 2, 0.5, -1, 2, 6, 2)]),
    P('left_hind_leg', [-1, 17.5, 7], 0, [B(4, 24, 2, 0.5, -1, 2, 6, 2)]),
    P('right_front_leg', [-5, 17.5, 0], 0, [B(13, 24, 2, 0.5, -1, 2, 6, 2)]),
    P('left_front_leg', [-1, 17.5, 0], 0, [B(4, 24, 2, 0.5, -1, 2, 6, 2)]),
    P('tail', [-4, 15, -1], [87, 0, 0], [B(30, 0, 2, 0, -1, 4, 9, 5)])] });
  def('rabbit', { tex: 'entity/rabbit/rabbit_brown.png', W: 64, H: 32, h: 0.5, w: 0.4, eye: 0.425, variants: ['entity/rabbit/rabbit_white.png', 'entity/rabbit/rabbit_black.png', 'entity/rabbit/rabbit_gold.png', 'entity/rabbit/rabbit_salt.png', 'entity/rabbit/rabbit_white_splotched.png', 'entity/rabbit/rabbit_toast.png', 'entity/rabbit/rabbit_caerbannog.png'], parts: [
    P('left_rear_foot', [3, 17.5, 3.7], 0, [B(26, 24, -1, 5.5, -3.7, 2, 1, 7)]),
    P('right_rear_foot', [-3, 17.5, 3.7], 0, [B(8, 24, -1, 5.5, -3.7, 2, 1, 7)]),
    P('left_haunch', [3, 17.5, 3.7], [-17, 0, 0], [B(30, 15, -1, 0, 0, 2, 4, 5)]),
    P('right_haunch', [-3, 17.5, 3.7], [-17, 0, 0], [B(16, 15, -1, 0, 0, 2, 4, 5)]),
    P('body', [0, 19, 8], [-20, 0, 0], [B(0, 0, -3, -2, -10, 6, 5, 10)]),
    P('left_front_leg', [3, 17, -1], [-10, 0, 0], [B(8, 15, -1, 0, -1, 2, 7, 2)]),
    P('right_front_leg', [-3, 17, -1], [-10, 0, 0], [B(0, 15, -1, 0, -1, 2, 7, 2)]),
    P('head', [0, 16, -1], 0, [B(32, 0, -2.5, -4, -5, 5, 4, 5)]),
    P('right_ear', [0, 16, -1], [0, -15, -15], [B(52, 0, -2.5, -9, -1, 2, 5, 1)]),
    P('left_ear', [0, 16, -1], [0, 15, 15], [B(58, 0, 0.5, -9, -1, 2, 5, 1)]),
    P('tail', [0, 20, 7], [-20, 0, 0], [B(52, 6, -1.5, -1.5, 0, 3, 3, 2)]),
    P('nose', [0, 16, -1], 0, [B(32, 9, -0.5, -2.5, -5.5, 1, 1, 1)])] });

  /* ================= flying, water, nether and misc ================= */
  def('blaze', { tex: 'entity/blaze/blaze.png', W: 64, H: 32, h: 1.8, w: 0.6, eye: 1.53, parts: (function () {
    const ps = [P('head', 0, 0, [B(0, 0, -4, -4, -4, 8, 8, 8)])];
    const ring = (n, a0, r, y) => { for (let i = 0; i < 4; i++) { const a = a0 + i * Math.PI / 2; ps.push(P('stick' + (ps.length), [r * Math.cos(a), y, r * Math.sin(a)], 0, [B(0, 16, 0, 0, 0, 2, 8, 2)])); } };
    ring(0, Math.PI / 4, 9, -2); ring(1, 0.47123894, 7, 2); ring(2, 0.47123894, 5, 11);
    ps.forEach(p => { p.off = p.off.map(v => Math.round(v * 1000) / 1000); });
    return ps;
  })() });
  // The 26.x ghast texture is 128x64 (body 32^3), so the model is stored at 2x and scaled by 2.25 (= 4.5 / 2).
  def('ghast', { tex: 'entity/ghast/ghast.png', W: 128, H: 64, scale: 2.25, h: 4, w: 4, eye: 2.6, variants: ['entity/ghast/ghast_shooting.png'], parts: (function () {
    const ps = [P('body', [0, 11.2, 0], 0, [B(0, 0, -16, -16, -16, 32, 32, 32)])];
    const len = [20, 24, 18, 26, 16, 22, 24, 18, 20];
    for (let i = 0; i < 9; i++) ps.push(P('tentacle' + i, [(i % 3 - 1) * 10, 27.2, ((i / 3 | 0) - 1) * 10], 0, [B(0, 0, -2, 0, -2, 4, len[i], 4)]));
    return ps;
  })() });
  def('slime', { tex: 'entity/slime/slime.png', W: 64, H: 32, h: 0.52, w: 0.52, eye: 0.325, // size 1; multiply by the slime size (scale)
    parts: [P('cube', 0, 0, [B(0, 16, -3, 17, -3, 6, 6, 6)]), P('right_eye', 0, 0, [B(32, 0, -3.25, 18, -3.5, 2, 2, 2)]),
      P('left_eye', 0, 0, [B(32, 4, 1.25, 18, -3.5, 2, 2, 2)]), P('mouth', 0, 0, [B(32, 8, 0, 21, -3.5, 1, 1, 1)])],
    layers: [{ tex: 'entity/slime/slime.png', parts: [P('outer', 0, 0, [B(0, 0, -4, 16, -4, 8, 8, 8)])] }] });
  def('magma_cube', { tex: 'entity/slime/magmacube.png', W: 64, H: 64, h: 0.52, w: 0.52, eye: 0.325, parts: (function () {
    const ps = [], uv = [[0, 0], [0, 9], [0, 18], [0, 27], [32, 0], [32, 9], [32, 18], [32, 27]];
    for (let i = 0; i < 8; i++) ps.push(P('cube' + i, 0, 0, [B(uv[i][0], uv[i][1], -4, 16 + i, -4, 8, 1, 8)]));
    ps.push(P('inside_cube', 0, 0, [B(24, 40, -2, 18, -2, 4, 4, 4)]));
    return ps;
  })() });
  const squidParts = () => {
    const ps = [P('body', [0, 8, 0], 0, [B(0, 0, -6, -8, -6, 12, 16, 12)])];
    for (let i = 0; i < 8; i++) {
      const a = i * Math.PI * 2 / 8;
      ps.push(P('tentacle' + i, [Math.cos(a) * 5, 15, Math.sin(a) * 5], [0, 90 - i * 45, 0], [B(48, 0, -1, 0, -1, 2, 18, 2)]));
    }
    return ps;
  };
  def('squid', { tex: 'entity/squid/squid.png', W: 64, H: 32, yOffset: -0.7, // vanilla renderer lowers the model by 0.7 blocks
     h: 0.8, w: 0.8, eye: 0.4, parts: squidParts() });
  def('glow_squid', { tex: 'entity/squid/glow_squid.png', W: 64, H: 32, yOffset: -0.7, h: 0.8, w: 0.8, eye: 0.4, parts: squidParts() });
  def('bee', { tex: 'entity/bee/bee.png', W: 64, H: 64, h: 0.6, w: 0.7, eye: 0.3, variants: ['entity/bee/bee_angry.png', 'entity/bee/bee_nectar.png', 'entity/bee/bee_stinger.png'], parts: [
    P('bone', [0, 19, 0], 0, [], [
      P('body', 0, 0, [B(0, 0, -3.5, -4, -5, 7, 7, 10)], [
        P('stinger', 0, 0, [B(26, 7, 0, -1, 5, 0, 1, 2)]),
        P('left_antenna', [0, -2, -5], 0, [B(2, 0, 1.5, -2, -3, 1, 2, 1)]),
        P('right_antenna', [0, -2, -5], 0, [B(2, 3, -2.5, -2, -3, 1, 2, 1)])]),
      P('right_wing', [-1.5, -4, -3], [0, -15, 0], [B(0, 18, -9, 0, 0, 9, 0, 6)]),
      P('left_wing', [1.5, -4, -3], [0, 15, 0], [B(9, 24, 0, 0, 0, 9, 0, 6, 0, 1)]),
      P('front_legs', [1.5, 3, -2], 0, [B(26, 1, -5, 0, 0, 7, 2, 0)]),
      P('middle_legs', [1.5, 3, 0], 0, [B(26, 3, -5, 0, 0, 7, 2, 0)]),
      P('back_legs', [1.5, 3, 2], 0, [B(26, 5, -5, 0, 0, 7, 2, 0)])])] });
  def('turtle', { tex: 'entity/turtle/turtle.png', W: 128, H: 64, h: 0.4, w: 1.2, eye: 0.25, parts: [
    P('head', [0, 19, -10], 0, [B(3, 0, -3, -1, -3, 6, 5, 6)]),
    P('body', [0, 11, -10], [H, 0, 0], [B(7, 37, -9.5, 3, -10, 19, 20, 6), B(31, 1, -5.5, 3, -13, 11, 18, 3)]),
    P('egg_belly', [0, 11, -10], [H, 0, 0], [B(70, 33, -4.5, 3, -14, 9, 18, 1)]),
    P('right_hind_leg', [-3.5, 22, 11], 0, [B(1, 23, -2, 0, 0, 4, 1, 10)]),
    P('left_hind_leg', [3.5, 22, 11], 0, [B(1, 12, -2, 0, 0, 4, 1, 10)]),
    P('right_front_leg', [-5, 21, -4], 0, [B(27, 30, -13, 0, -2, 13, 1, 5)]),
    P('left_front_leg', [5, 21, -4], 0, [B(27, 24, 0, 0, -2, 13, 1, 5)])] });
  def('panda', { tex: 'entity/panda/panda.png', W: 64, H: 64, h: 1.25, w: 1.3, eye: 0.9625, variants: ['entity/panda/panda_<lazy|worried|playful|brown|weak|aggressive>.png'], parts: [
    P('head', [0, 11.5, -17], 0, [B(0, 6, -6.5, -5, -4, 13, 10, 9), B(45, 16, -3.5, 0, -6, 7, 5, 2), B(52, 25, -8.5, -8, -1, 5, 4, 1), B(52, 25, 3.5, -8, -1, 5, 4, 1)]),
    P('body', [0, 10, 0], [H, 0, 0], [B(0, 25, -9.5, -13, -6.5, 19, 26, 13)]),
    P('right_hind_leg', [-5.5, 15, 9], 0, [B(40, 0, -3, 0, -3, 6, 9, 6)]),
    P('left_hind_leg', [5.5, 15, 9], 0, [B(40, 0, -3, 0, -3, 6, 9, 6)]),
    P('right_front_leg', [-5.5, 15, -9], 0, [B(40, 0, -3, 0, -3, 6, 9, 6)]),
    P('left_front_leg', [5.5, 15, -9], 0, [B(40, 0, -3, 0, -3, 6, 9, 6)])] });
  def('polar_bear', { tex: 'entity/bear/polarbear.png', W: 128, H: 64, h: 1.4, w: 1.4, eye: 1.225, parts: [
    P('head', [0, 10, -16], 0, [B(0, 0, -3.5, -3, -3, 7, 7, 7), B(0, 44, -2.5, 1, -6, 5, 3, 3), B(26, 0, -4.5, -4, -1, 2, 2, 1), B(26, 0, 2.5, -4, -1, 2, 2, 1, 0, 1)]),
    P('body', [-2, 9, 12], [H, 0, 0], [B(0, 19, -5, -13, -7, 14, 14, 11), B(39, 0, -4, -25, -7, 12, 12, 10)]),
    P('right_hind_leg', [-4.5, 14, 6], 0, [B(50, 22, -2, 0, -2, 4, 10, 8)]),
    P('left_hind_leg', [4.5, 14, 6], 0, [B(50, 22, -2, 0, -2, 4, 10, 8)]),
    P('right_front_leg', [-3.5, 14, -8], 0, [B(50, 40, -2, 0, -2, 4, 10, 6)]),
    P('left_front_leg', [3.5, 14, -8], 0, [B(50, 40, -2, 0, -2, 4, 10, 6)])] });
  def('llama', { tex: 'entity/llama/llama_brown.png', W: 128, H: 64, h: 1.87, w: 0.9, eye: 1.7, variants: ['entity/llama/llama_creamy.png', 'entity/llama/llama_white.png', 'entity/llama/llama_gray.png'], parts: [
    P('head', [0, 7, -6], 0, [B(0, 0, -2, -14, -10, 4, 4, 9), B(0, 14, -4, -16, -6, 8, 18, 6), B(17, 0, -4, -19, -4, 3, 3, 2), B(17, 0, 1, -19, -4, 3, 3, 2)]),
    P('body', [0, 5, 2], [H, 0, 0], [B(29, 0, -6, -10, -7, 12, 18, 10)]),
    hid(P('right_chest', [-8.5, 3, 3], [0, H, 0], [B(45, 28, -3, 0, 0, 8, 8, 3)])),
    hid(P('left_chest', [5.5, 3, 3], [0, H, 0], [B(45, 41, -3, 0, 0, 8, 8, 3)])),
    P('right_hind_leg', [-3.5, 10, 6], 0, [B(29, 29, -2, 0, -2, 4, 14, 4)]),
    P('left_hind_leg', [3.5, 10, 6], 0, [B(29, 29, -2, 0, -2, 4, 14, 4)]),
    P('right_front_leg', [-3.5, 10, -5], 0, [B(29, 29, -2, 0, -2, 4, 14, 4)]),
    P('left_front_leg', [3.5, 10, -5], 0, [B(29, 29, -2, 0, -2, 4, 14, 4)])] });
  def('parrot', { tex: 'entity/parrot/parrot_red_blue.png', W: 32, H: 32, h: 0.9, w: 0.5, eye: 0.54, variants: ['entity/parrot/parrot_blue.png', 'entity/parrot/parrot_green.png', 'entity/parrot/parrot_yellow_blue.png', 'entity/parrot/parrot_grey.png'], parts: [
    P('head', [0, 15.69, -2.76], 0, [B(2, 2, -1, -1.5, -1, 2, 3, 2)], [
      P('head2', [0, -2, -1], 0, [B(10, 0, -1, -0.5, -2, 2, 1, 4)]),
      P('beak1', [0, -2, -1], 0, [B(11, 7, -0.5, -1, -1.5, 1, 2, 1)]),
      P('beak2', [0, -2, -1], 0, [B(16, 7, -0.5, 0, -1.5, 1, 2, 1)]),
      P('feather', [0, -2, -1], [-12.7, 0, 0], [B(2, 18, 0, -4, -2, 0, 5, 4)])]),
    P('body', [0, 16.5, -3], [28.3, 0, 0], [B(2, 8, -1.5, 0, -1.5, 3, 6, 3)]),
    P('tail', [0, 21.07, 1.16], [58.2, 0, 0], [B(22, 1, -1.5, -1, -1, 3, 4, 1)]),
    P('left_wing', [1.5, 16.94, -2.76], [-1.7, 0, 0], [B(19, 8, -0.5, 0, -1.5, 1, 5, 3)]),
    P('right_wing', [-1.5, 16.94, -2.76], [-1.7, 0, 0], [B(19, 8, -0.5, 0, -1.5, 1, 5, 3)]),
    P('left_leg', [1.5, 22, -1.5], 0, [B(14, 18, -0.5, 0, -0.5, 1, 2, 1)]),
    P('right_leg', [-1.5, 22, -1.5], 0, [B(14, 18, -0.5, 0, -0.5, 1, 2, 1)])] });
  def('allay', { tex: 'entity/allay/allay.png', W: 32, H: 32, h: 0.6, w: 0.35, eye: 0.36, parts: [
    P('head', [0, 20.5, 0], 0, [B(0, 0, -2.5, -5, -2.5, 5, 5, 5)]),
    P('body', [0, 20.5, 0], 0, [B(0, 10, -1.5, 0, -1, 3, 4, 2), B(0, 16, -1.5, 0, -1, 3, 5, 2, 0.2)]),
    P('right_arm', [-1.75, 21, 0], 0, [B(23, 0, -0.75, -0.5, -1, 1, 4, 2, -0.01)]),
    P('left_arm', [1.75, 21, 0], 0, [B(23, 6, -0.25, -0.5, -1, 1, 4, 2, -0.01)]),
    P('right_wing', [-0.5, 21, 1], 0, [B(16, 14, 0, 1, 0, 0, 5, 8)]),
    P('left_wing', [0.5, 21, 1], 0, [B(16, 14, 0, 1, 0, 0, 5, 8, 0, 1)])] });
  def('vex', { tex: 'entity/illager/vex.png', W: 32, H: 32, h: 0.8, w: 0.4, eye: 0.51, variants: ['entity/illager/vex_charging.png'], parts: [
    P('head', [0, 20, 0], 0, [B(0, 0, -2.5, -5, -2.5, 5, 5, 5)]),
    P('body', [0, 20, 0], 0, [B(0, 10, -1.5, 0, -1, 3, 4, 2), B(0, 16, -1.5, 1, -1, 3, 5, 2, -0.2)]),
    P('right_arm', [-1.75, 20.25, 0], 0, [B(23, 0, -1.25, -0.5, -1, 2, 4, 2, -0.1)]),
    P('left_arm', [1.75, 20.25, 0], 0, [B(23, 6, -0.75, -0.5, -1, 2, 4, 2, -0.1)]),
    P('right_wing', [-0.5, 21, 1], 0, [B(16, 14, 0, 0, 0, 0, 5, 8)]),
    P('left_wing', [0.5, 21, 1], 0, [B(16, 14, 0, 0, 0, 0, 5, 8, 0, 1)])] });
  def('phantom', { tex: 'entity/phantom/phantom.png', W: 64, H: 64, h: 0.5, w: 0.9, eye: 0.35, parts: [
    P('body', [0, 16, 0], 0, [B(0, 8, -3, -2, -8, 5, 3, 9)], [
      P('head', [0, 1, -7], [11.5, 0, 0], [B(0, 0, -4, -2, -5, 7, 3, 5)]),
      P('tail_base', [0, -2, 1], 0, [B(3, 20, -2, 0, 0, 3, 2, 6)], [P('tail_tip', [0, 0.5, 6], 0, [B(4, 29, -1, 0, 0, 1, 1, 6)])]),
      P('left_wing_base', [2, -2, -8], 0, [B(23, 12, 0, 0, 0, 6, 2, 9)], [P('left_wing_tip', [6, 0, 0], 0, [B(15, 23, 0, 0, 0, 14, 3, 9)])]),
      P('right_wing_base', [-3, -2, -8], 0, [B(23, 12, -6, 0, 0, 6, 2, 9, 0, 1)], [P('right_wing_tip', [-6, 0, 0], 0, [B(15, 23, -14, 0, 0, 14, 3, 9, 0, 1)])])])] });
  const segs = (sizes, uvs, layers) => {
    const ps = []; let z = -3.5;
    sizes.forEach((s, i) => {
      ps.push(P('segment' + i, [0, 24 - s[1], z], 0, [B(uvs[i][0], uvs[i][1], -s[0] / 2, 0, -s[2] / 2, s[0], s[1], s[2])]));
      z += i < sizes.length - 1 ? (s[2] + sizes[i + 1][2]) * 0.5 : 0;
    });
    (layers || []).forEach((l, i) => ps.push(P('layer' + i, [0, l[0], ps[l[1]].off[2]], 0, [B(l[2], l[3], l[4], 0, -1.5, l[5], l[6], l[7])])));
    return ps;
  };
  def('silverfish', { tex: 'entity/silverfish/silverfish.png', W: 64, H: 32, h: 0.3, w: 0.4, eye: 0.13,
    parts: segs([[3, 2, 2], [4, 3, 2], [6, 4, 3], [3, 3, 3], [2, 2, 3], [2, 1, 2], [1, 1, 2]], [[0, 0], [0, 4], [0, 9], [0, 16], [0, 22], [11, 0], [13, 4]],
      [[16, 2, 20, 0, -5, 10, 8, 3], [20, 4, 20, 11, -3, 6, 4, 3], [19, 1, 20, 18, -3, 6, 5, 2]]) });
  def('endermite', { tex: 'entity/endermite/endermite.png', W: 64, H: 32, h: 0.3, w: 0.4, eye: 0.13,
    parts: segs([[4, 3, 2], [6, 4, 5], [3, 3, 1], [1, 2, 1]], [[0, 0], [0, 5], [0, 14], [0, 18]]) });
  def('guardian', { tex: 'entity/guardian/guardian.png', W: 64, H: 64, h: 0.85, w: 0.85, eye: 0.425, variants: ['entity/guardian/guardian_elder.png (scale 2.35)'], parts: (function () {
    const SX = [0, 0, 8, -8, -8, 8, 8, -8, 0, 0, 8, -8], SY = [-8, -8, -8, -8, 0, 0, 0, 0, 8, 8, 8, 8], SZ = [8, -8, 0, 0, -8, -8, 8, 8, 8, -8, 0, 0];
    const RX = [1.75, 0.25, 0, 0, 0.5, 0.5, 0.5, 0.5, 1.25, 0.75, 0, 0], RY = [0, 0, 0, 0, 0.25, 1.75, 1.25, 0.75, 0, 0, 0, 0], RZ = [0, 0, 0.25, 1.75, 0, 0, 0, 0, 0, 0.25, 1.75, 1.25];
    const kids = [P('eye', [0, 0, -8.25], 0, [B(8, 0, -1, 15, 0, 2, 2, 1)]),
      P('tail0', 0, 0, [B(40, 0, -2, 14, 7, 4, 4, 8)], [
        P('tail1', [-1.5, 0.5, 14], 0, [B(0, 54, 0, 14, 0, 3, 3, 7)], [
          P('tail2', [0.5, 0.5, 6], 0, [B(41, 32, 0, 14, 0, 2, 2, 6), B(25, 19, 1, 10.5, 3, 1, 9, 9)])])])];
    for (let i = 0; i < 12; i++) kids.push(P('spike' + i, [SX[i], 16 + SY[i], SZ[i]], [RX[i] * 180, RY[i] * 180, RZ[i] * 180], [B(0, 0, -1, -4.5, -1, 2, 9, 2)]));
    return [P('head', 0, 0, [B(0, 0, -6, 10, -8, 12, 12, 16), B(0, 28, -8, 10, -6, 2, 12, 12), B(0, 28, 6, 10, -6, 2, 12, 12, 0, 1), B(16, 40, -6, 8, -6, 12, 2, 12), B(16, 40, -6, 22, -6, 12, 2, 12)], kids)];
  })() });
  def('shulker', { tex: 'entity/shulker/shulker.png', W: 64, H: 64, h: 1, w: 1, eye: 0.5, variants: ['entity/shulker/shulker_<color>.png'], parts: [
    P('lid', [0, 24, 0], 0, [B(0, 0, -8, -16, -8, 16, 12, 16)]),
    P('base', [0, 24, 0], 0, [B(0, 28, -8, -8, -8, 16, 8, 16)]),
    P('head', [0, 12, 0], 0, [B(0, 52, -3, 0, -3, 6, 6, 6)])] });
  def('armor_stand', { tex: 'entity/armorstand/armorstand.png', W: 64, H: 64, h: 1.975, w: 0.5, eye: 1.7, parts: [
    P('head', [0, 1, 0], 0, [B(0, 0, -1, -7, -1, 2, 7, 2)], [P('hat', 0, 0, [B(32, 0, -4, -8, -4, 8, 8, 8, 0.5)])]),
    P('body', 0, 0, [B(0, 26, -6, 0, -1.5, 12, 3, 3)]),
    hid(P('right_arm', [-5, 2, 0], 0, [B(24, 0, -2, -2, -1, 2, 12, 2)])),
    hid(P('left_arm', [5, 2, 0], 0, [B(32, 16, 0, -2, -1, 2, 12, 2, 0, 1)])),
    P('right_leg', [-1.9, 12, 1], 0, [B(8, 0, -1, 0, -1, 2, 11, 2)]),
    P('left_leg', [1.9, 12, 1], 0, [B(40, 16, -1, 0, -1, 2, 11, 2, 0, 1)]),
    P('right_body_stick', 0, 0, [B(16, 0, -3, 3, -1, 2, 7, 2)]),
    P('left_body_stick', 0, 0, [B(48, 16, 1, 3, -1, 2, 7, 2)]),
    P('shoulder_stick', 0, 0, [B(0, 48, -4, 10, -1, 8, 2, 2)]),
    P('base_plate', [0, 12, 0], 0, [B(0, 32, -6, 11, -6, 12, 1, 12)])] });

  /* ================= newer / large mobs ================= */
  def('warden', { tex: 'entity/warden/warden.png', W: 128, H: 128, h: 2.9, w: 0.9, eye: 2.55, parts: [
    P('bone', [0, 24, 0], 0, [], [
      P('body', [0, -21, 0], 0, [B(0, 0, -9, -13, -4, 18, 21, 11)], [
        P('right_ribcage', [-7, -2, -4], 0, [B(90, 11, -2, -11, -0.1, 9, 21, 0)]),
        P('left_ribcage', [7, -2, -4], 0, [B(90, 11, -7, -11, -0.1, 9, 21, 0, 0, 1)]),
        P('head', [0, -13, 0], 0, [B(0, 32, -8, -16, -5, 16, 16, 10)], [
          P('right_tendril', [-8, -12, 0], 0, [B(52, 32, -16, -13, 0, 16, 16, 0)]),
          P('left_tendril', [8, -12, 0], 0, [B(58, 0, 0, -13, 0, 16, 16, 0)])]),
        P('right_arm', [-13, -13, 1], 0, [B(44, 50, -4, 0, -4, 8, 28, 8)]),
        P('left_arm', [13, -13, 1], 0, [B(0, 58, -4, 0, -4, 8, 28, 8)])]),
      P('right_leg', [-5.9, -13, 0], 0, [B(76, 48, -3.1, 0, -3, 6, 13, 6)]),
      P('left_leg', [5.9, -13, 0], 0, [B(76, 76, -2.9, 0, -3, 6, 13, 6)])])] });
  def('strider', { tex: 'entity/strider/strider.png', W: 64, H: 128, h: 1.7, w: 0.9, eye: 1.5, variants: ['entity/strider/strider_cold.png'], parts: [
    P('right_leg', [-4, 8, 0], 0, [B(0, 32, -2, 0, -2, 4, 16, 4)]),
    P('left_leg', [4, 8, 0], 0, [B(0, 55, -2, 0, -2, 4, 16, 4)]),
    P('body', [0, 1, 0], 0, [B(0, 0, -8, -6, -8, 16, 14, 16)], [
      P('right_bottom_bristle', [-8, 4, -8], [0, 0, 0], [B(16, 65, -12, 0, 0, 12, 0, 16)]),
      P('right_middle_bristle', [-8, -1, -8], [0, 0, 0], [B(16, 49, -12, 0, 0, 12, 0, 16)]),
      P('right_top_bristle', [-8, -5, -8], [0, 0, 0], [B(16, 33, -12, 0, 0, 12, 0, 16)]),
      P('left_top_bristle', [8, -6, -8], [0, 0, 0], [B(16, 33, 0, 0, 0, 12, 0, 16, 0, 1)]),
      P('left_middle_bristle', [8, -2, -8], [0, 0, 0], [B(16, 49, 0, 0, 0, 12, 0, 16, 0, 1)]),
      P('left_bottom_bristle', [8, 3, -8], [0, 0, 0], [B(16, 65, 0, 0, 0, 12, 0, 16, 0, 1)])])] });
  def('goat', { tex: 'entity/goat/goat.png', W: 64, H: 64, h: 1.3, w: 0.9, eye: 1.0, parts: [
    P('head', [1, 14, -6], [55, 0, 0], [B(34, 46, -3, -4, -8, 5, 7, 10)], [
      P('left_horn', 0, 0, [B(12, 55, -0.01, -16, -10, 2, 7, 2)]),
      P('right_horn', 0, 0, [B(12, 55, -2.99, -16, -10, 2, 7, 2)]),
      P('left_ear', [2, -3, -1], [0, 0, 20], [B(2, 61, 0, 0, 0, 3, 2, 1)]),
      P('right_ear', [-3, -3, -1], [0, 0, -20], [B(2, 61, -3, 0, 0, 3, 2, 1, 0, 1)]),
      P('beard', 0, 0, [B(23, 57, -2.5, 3, -8, 4, 6, 1)])]),
    P('body', [0, 24, 0], 0, [B(1, 1, -4, -17, -7, 9, 11, 16), B(0, 28, -5, -18, -8, 11, 14, 11)], []),
    P('left_hind_leg', [1, 14, 4], 0, [B(36, 29, 0, 4, 0, 3, 6, 3)]),
    P('right_hind_leg', [-3, 14, 4], 0, [B(49, 29, 0, 4, 0, 3, 6, 3)]),
    P('left_front_leg', [1, 14, -6], 0, [B(35, 2, 0, 0, 0, 3, 10, 3)]),
    P('right_front_leg', [-3, 14, -6], 0, [B(50, 2, 0, 0, 0, 3, 10, 3)])] });
  def('camel', { tex: 'entity/camel/camel.png', W: 128, H: 128, h: 2.375, w: 1.7, eye: 2.275, variants: ['entity/camel/camel_husk.png'], parts: [
    P('body', [0, 4, 9.5], 0, [B(0, 25, -7.5, -12, -23.5, 15, 12, 27)], [
      P('hump', [0, -12, -12], 0, [B(74, 0, -4.5, -5, -5.5, 9, 5, 11)]),
      P('tail', [0, -9, 3.5], 0, [B(122, 0, -1.5, 0, 0, 3, 14, 0)]),
      P('head', [0, -3, -19.5], 0, [B(60, 24, -3.5, -7, -15, 7, 8, 19), B(21, 0, -3.5, -21, -15, 7, 14, 7), B(50, 0, -2.5, -21, -21, 5, 5, 6)], [
        P('left_ear', [2.5, -21, -9.5], 0, [B(45, 0, -0.5, 0.5, -1, 3, 1, 2)]),
        P('right_ear', [-2.5, -21, -9.5], 0, [B(45, 0, -2.5, 0.5, -1, 3, 1, 2, 0, 1)])])]),
    P('left_hind_leg', [4.9, 1, 9.5], 0, [B(58, 16, -2.5, 2, -2.5, 5, 21, 5)]),
    P('right_hind_leg', [-4.9, 1, 9.5], 0, [B(94, 16, -2.5, 2, -2.5, 5, 21, 5)]),
    P('left_front_leg', [4.9, 1, -10.5], 0, [B(0, 26, -2.5, 2, -2.5, 5, 21, 5)]),
    P('right_front_leg', [-4.9, 1, -10.5], 0, [B(0, 0, -2.5, 2, -2.5, 5, 21, 5)])] });
  def('axolotl', { tex: 'entity/axolotl/axolotl_blue.png', W: 64, H: 64, h: 0.42, w: 0.7, eye: 0.2, variants: ['entity/axolotl/axolotl_<lucy|wild|gold|cyan>.png'], parts: [
    P('body', [0, 20, 5], 0, [B(0, 11, -4, 0, -9, 8, 4, 10), B(2, 17, 0, -3, -8, 0, 5, 9)], [
      P('head', [0, 0, -9], 0, [B(0, 1, -4, -3, -5, 8, 5, 5)], [
        P('top_gills', [0, -3, -1], 0, [B(3, 37, -4, -3, 0, 8, 3, 0)]),
        P('left_gills', [4, 0, -1], 0, [B(0, 40, 0, -3, 0, 3, 7, 0)]),
        P('right_gills', [-4, 0, -1], 0, [B(11, 40, -3, -3, 0, 3, 7, 0)])]),
      P('right_hind_leg', [-3.5, 1, -1], 0, [B(2, 13, -1, 0, 0, 3, 5, 0)]),
      P('left_hind_leg', [3.5, 1, -1], 0, [B(2, 13, -2, 0, 0, 3, 5, 0)]),
      P('right_front_leg', [-3.5, 1, -8], 0, [B(2, 13, -1, 0, 0, 3, 5, 0)]),
      P('left_front_leg', [3.5, 1, -8], 0, [B(2, 13, -2, 0, 0, 3, 5, 0)]),
      P('tail', [0, 0, 1], 0, [B(2, 19, 0, -3, 0, 0, 5, 12)])])] });
  def('frog', { tex: 'entity/frog/frog_temperate.png', W: 48, H: 48, h: 0.5, w: 0.5, eye: 0.3, variants: ['entity/frog/frog_cold.png', 'entity/frog/frog_warm.png'], parts: [
    P('root', [0, 24, 0], 0, [], [
      P('body', [0, -2, 4], 0, [B(3, 1, -3.5, -2, -8, 7, 3, 9), B(23, 22, -3.5, -1, -8, 7, 0, 9)], [
        hid(P('croaking_body', [0, 0, 0], 0, [B(26, 5, -3.5, -0.1, -2.9, 7, 2, 3)])),
        P('head', [0, -2, -1], 0, [B(0, 13, -3.5, -1, -7, 7, 3, 9), B(23, 13, -3.5, -2, -7, 7, 0, 9)], [
          P('eyes', 0, 0, [], [P('right_eye', [-1.5, -3, -6.5], 0, [B(0, 0, -1.5, -1, -1.5, 3, 2, 3)]), P('left_eye', [2.5, -3, -6.5], 0, [B(0, 5, -1.5, -1, -1.5, 3, 2, 3)])]),
          hid(P('tongue', [0, -1.01, 1], 0, [B(17, 13, -2, 0, -7.1, 4, 0, 7)]))]),
        P('right_arm', [-4, -1.5, -3], 0, [B(0, 32, -1, 0, -1, 2, 3, 3)], [P('right_hand', [0, 3, -1], 0, [B(2, 40, -4, 0.01, -4, 8, 0, 8)])]),
        P('left_arm', [4, -1.5, -3], 0, [B(0, 38, -1, 0, -1, 2, 3, 3)], [P('left_hand', [0, 3, -1], 0, [B(18, 40, -4, 0.01, -4, 8, 0, 8)])])]),
      P('left_leg', [3.5, -3, 5], 0, [B(14, 25, -1, 0, -2, 3, 3, 4)], [P('left_foot', [2, 3, 0], 0, [B(18, 32, -4, 0.01, -4, 8, 0, 8)])]),
      P('right_leg', [-3.5, -3, 5], 0, [B(0, 25, -2, 0, -2, 3, 3, 4)], [P('right_foot', [-2, 3, 0], 0, [B(2, 32, -4, 0.01, -4, 8, 0, 8)])])])] });
  def('armadillo', { tex: 'entity/armadillo/armadillo.png', W: 64, H: 64, h: 0.65, w: 0.7, eye: 0.26, parts: [
    P('body', [0, 21, 4], 0, [B(0, 20, -4, -7, -10, 8, 8, 12), B(0, 40, -4, -7, -10, 8, 8, 12, 0.3)]),
    hid(P('cube', [0, 24, 0], 0, [B(0, 0, -5, -10, -5, 10, 10, 10)])),
    P('head', [0, 21, -3], 0, [B(43, 15, -1.5, -1, -1, 3, 5, 2)], [
      P('right_ear', [-1.5, 0, 0], [0, 0, -15], [B(43, 10, -2, -3, 0, 2, 4, 0)]),
      P('left_ear', [1.5, 0, 0], [0, 0, 15], [B(47, 10, 0, -3, 0, 2, 4, 0)])]),
    P('tail', [0, 21, 12], [60, 0, 0], [B(44, 53, -1, 0, 0, 2, 7, 0)]),
    P('right_hind_leg', [-2, 21, 9], 0, [B(51, 31, -1, 0, -1, 2, 3, 2)]),
    P('left_hind_leg', [2, 21, 9], 0, [B(42, 31, -1, 0, -1, 2, 3, 2)]),
    P('right_front_leg', [-2, 21, -1], 0, [B(51, 43, -1, 0, -1, 2, 3, 2)]),
    P('left_front_leg', [2, 21, -1], 0, [B(42, 43, -1, 0, -1, 2, 3, 2)])] });
  def('bat', { tex: 'entity/bat/bat.png', W: 32, H: 32, h: 0.9, w: 0.5, eye: 0.45, approx: 1, parts: [
    P('head', [0, 17, 0], 0, [B(0, 0, -3, -3, -3, 6, 6, 6)]),
    P('body', [0, 17, 0], 0, [B(0, 16, -3, 4, -3, 6, 12, 6)])] });
  // Sniffer (192x192): 26.x layout; offsets from the vanilla model, UVs verified against the texture.
  def('sniffer', { tex: 'entity/sniffer/sniffer.png', W: 192, H: 192, h: 1.75, w: 1.9, eye: 1.0, variants: ['entity/sniffer/snifflet.png (baby)'], parts: [
    P('bone', [0, 5, 0], 0, [], [
      P('body', 0, 0, [B(62, 68, -12.5, -14, -20, 25, 29, 40), B(62, 0, -12.5, -14, -20, 25, 24, 40, 0.5)], [
        P('head', [0, 6.5, -19.48], 0, [B(8, 15, -6.5, -7.5, -11.5, 13, 18, 11), B(8, 4, -6.5, 7.5, -11.5, 13, 0, 11)], [
          P('left_ear', [6.51, -7.5, -4.51], 0, [B(2, 0, 0, 0, -3, 1, 19, 7)]),
          P('right_ear', [-6.51, -7.5, -4.51], 0, [B(48, 0, -1, 0, -3, 1, 19, 7)]),
          P('nose', 0, 0, [B(10, 45, -6.5, -4.5, -11.5, 13, 2, 9)]),
          P('lower_beak', 0, 0, [B(10, 57, -6.5, -4.5, -11.5, 13, 12, 9)])])]),
      P('right_front_leg', [-7.5, 10, -15], 0, [B(32, 87, -3.5, -1, -4, 7, 10, 8)]),
      P('right_mid_leg', [-7.5, 10, 0], 0, [B(32, 105, -3.5, -1, -4, 7, 10, 8)]),
      P('right_hind_leg', [-7.5, 10, 15], 0, [B(32, 123, -3.5, -1, -4, 7, 10, 8)]),
      P('left_front_leg', [7.5, 10, -15], 0, [B(0, 87, -3.5, -1, -4, 7, 10, 8)]),
      P('left_mid_leg', [7.5, 10, 0], 0, [B(0, 105, -3.5, -1, -4, 7, 10, 8)]),
      P('left_hind_leg', [7.5, 10, 15], 0, [B(0, 123, -3.5, -1, -4, 7, 10, 8)])])] });
  // Breeze (32x32): head and rods only (approximate placement; wind layers are separate textures).
  def('breeze', { tex: 'entity/breeze/breeze.png', W: 32, H: 32, h: 1.77, w: 0.6, eye: 1.3, approx: 1, variants: ['entity/breeze/breeze_eyes.png', 'entity/breeze/breeze_wind.png'], parts: [
    P('head', [0, 16, 0], 0, [B(0, 0, -4, -8, -4, 8, 8, 8)]),
    P('chest', [0, 16, 0], 0, [B(0, 17, -3, 0, -3, 6, 5, 6)])] });


  /* ---- conversion: vanilla (y down, relative) -> editor (y up, absolute rest pose) ---- */
  const r4 = v => Math.round(v * 10000) / 10000;
  function conv(ps, ax, ay, az, out) {
    ps.forEach(p => {
      const px = ax + p.off[0], py = ay + p.off[1], pz = az + p.off[2];
      const rot = Array.isArray(p.rot) ? p.rot : [0, 0, 0];
      out.push({
        name: p.name,
        pivot: [r4(-px), r4(24 - py), r4(pz)],
        rotation: [r4(-rot[0]) + 0, r4(-rot[1]) + 0, r4(rot[2]) + 0],
        cubes: p.cubes.map(c => ({
          u: c.u, v: c.v, x: r4(-(px + c.x + c.w)), y: r4(24 - (py + c.y + c.h)), z: r4(pz + c.z),
          w: c.w, h: c.h, d: c.d, inflate: c.g, mirror: !c.m
        })),
        children: conv(p.kids, px, py, pz, [])
      });
      if (p.hid) out[out.length - 1].hidden = true;
      if (p.scl) out[out.length - 1].scale = p.scl;
    });
    return out;
  }
  function build(d) {
    const m = {
      id: d.id, texture: d.tex, texW: d.W, texH: d.H, scale: d.scale || 1,
      height: d.h, width: d.w, eyeHeight: d.eye,
      layers: (d.layers || []).map(l => {
        const o = { texture: l.tex };
        if (l.W) { o.texW = l.W; o.texH = l.H; }
        if (l.parts) o.parts = conv(l.parts, 0, 0, 0, []);
        return o;
      }),
      parts: conv(d.parts, 0, 0, 0, [])
    };
    if (d.variants) m.variants = d.variants;
    if (d.yOffset) m.yOffset = d.yOffset;
    if (d.approx) m.approx = true;
    if (d.baby) m.baby = d.baby;
    return m;
  }

  // Bukkit EntityType names / legacy names that map onto a model above
  const ALIASES = { zombie_pigman: 'zombified_piglin', pig_zombie: 'zombified_piglin', snowman: 'snow_golem', mushroom_cow: 'mooshroom',
    steve: 'player', alex: 'player_slim', skeleton_horse: 'skeleton_horse', evocation_illager: 'evoker', vindication_illager: 'vindicator', illusion_illager: 'illusioner' };
  const cache = {};
  const MCMobs = {
    ids: Object.keys(DEFS).filter(k => k.indexOf(':') < 0),
    allIds: Object.keys(DEFS),
    has: id => Object.prototype.hasOwnProperty.call(DEFS, String(id).toLowerCase()),
    get(id) {
      id = String(id || '').toLowerCase().replace(/^minecraft:/, '');
      id = ALIASES[id] || id;
      if (!DEFS[id]) return null;
      return cache[id] || (cache[id] = build(DEFS[id]));
    }
  };
  root.MCMobs = MCMobs;
  if (typeof module !== 'undefined' && module.exports) module.exports = MCMobs;
})(typeof window !== 'undefined' ? window : globalThis);
