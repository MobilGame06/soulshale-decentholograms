# Editor mob geometry (`editor/mobs.js`)

`window.MCMobs` holds the Java Edition entity model layouts (cube sizes, pivots, rotations, UV
offsets, texture sizes) as plain data. It contains **no Mojang assets**: textures are loaded by the
editor from the client jar at runtime (`texture` paths are relative to `assets/minecraft/textures/`).
Layouts follow the 26.x client jar (e.g. `entity/pig/pig_temperate.png`, 64x64).

```js
MCMobs.ids            // ['zombie', 'creeper', ...] lower-case Bukkit-style ids
MCMobs.get('zombie')  // model, or null; accepts 'minecraft:' prefix and legacy aliases (snowman, mushroom_cow, ...)
```

## Model format

```js
{ id, texture, texW, texH,        // default texture + size
  scale,                          // extra model scale (husk 1.0625, wither_skeleton 1.2, ghast 2.25, ...)
  height, width, eyeHeight,       // hitbox in blocks
  yOffset?,                       // blocks, vertical shift applied by the vanilla renderer (squid -0.7)
  approx?,                        // true: geometry is a best effort, UVs do not match the current texture
  variants?,                      // alternative texture paths / naming patterns (informational)
  layers: [ { texture, texW?, texH?, parts? } ],   // overlay layers; without `parts` they reuse `parts`
  parts: [ { name, pivot:[x,y,z], rotation:[rx,ry,rz], scale?, hidden?,
             cubes:[ { u, v, x, y, z, w, h, d, inflate, mirror } ], children:[...] } ] }
```

* Units: pixels (16 per block), degrees.
* **Space:** y up, feet at y = 0, model front towards -z. This is the vanilla model space after the
  game's own `scale(-1,-1,1)`, i.e. x and y are negated compared to the vanilla model source. The
  renderer then only has to rotate by 180 degrees around Y (the usual entity facing), which puts the
  front on +z and the entity's right side on -x like in the game.
* `pivot` and cube `x,y,z` (minimum corner) are **absolute** rest-pose coordinates (children are not
  relative to their parent). `rotation` is applied about `pivot`, order `Rz * Ry * Rx` (three.js
  Euler order `'ZYX'` with `(rx, ry, rz)`), and affects the part's cubes and all its children
  (compose through the hierarchy: `p' = R_part (p' - pivot) + pivot` from the leaf up to the root).
* Cube UVs are the vanilla `texOffs(u,v).addBox(w,h,d)` unwrap (west/front/east/back band at
  `v+d`, top/bottom above it). Because x is negated, the `mirror` flags are already inverted
  (a vanilla cube without `.mirror()` is `mirror: true` here): run vanilla's `ModelPart.Cube` logic
  verbatim in this space, including its `mirror` handling (min/max x swapped, u flipped), and the
  texture lands exactly as in the game. If a mob looks left-right mirrored, this is the flag to check.
  `inflate` grows the cube by that many pixels on every side (UVs unchanged).
* `scale` on a part scales it about its pivot (unused by default, reserved for baby heads).
* `hidden: true` marks parts that exist in the vanilla model but are not shown in the idle look
  (profession hats, illager arms while crossed, donkey chests, croaking frog throat, armadillo
  rolled-up shell, armor stand arms, ...). Render them only if you offer toggles.
* Overlay layers whose geometry is the inflated base model (stray clothing, drowned outer layer,
  sheep wool) carry their own `parts`.

## Adding a mob

Edit `editor/mobs.js`: add a `def('id', { tex, W, H, h, w, eye, parts })` call before the
conversion section. Write parts in vanilla style (y down, `P(name, [offset relative to parent],
[rotation degrees], [B(u, v, x, y, z, w, h, d, inflate, mirror)], children)`); the loader converts
them. Reuse `humanoid()`, `skeleton()`, `player()`, `villagerBase()`, `quadruped()`. Check the
result by unwrapping every cube with the standard box layout over the texture: the union of the UV
rectangles must cover all non-transparent texels (a missed cube shows as uncovered pixels, a wrong
`u,v` as empty texture areas).

## Not included

Baby models (26.x uses separate baby models and textures with their own UV layout), equipment
layers (armor, saddles), eye/glow overlay layers, charged-creeper and wither armor swirls.
