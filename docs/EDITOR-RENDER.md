# Editor rendering of Minecraft content (design and interfaces)

The editor preview shows items, blocks, player heads, hats, mobs and text like the game does. The
plugin never ships Mojang assets. On first use it downloads the official client jar of the server's
Minecraft version from Mojang, keeps it in `plugins/soulshale-decentholograms/cache/`, and serves
selected files from it to the editor page. Without assets the page falls back to simple drawn
placeholders.

## Backend: asset service (`src/editor/assets.rs`, served below `assets/` of the page)

* Config (`editor:` section): `assets: true` (download and serve), `client-jar: ""` (path of a client
  jar the admin placed by hand; used instead of downloading), `assets-cache: "cache"`.
* Download: `https://piston-meta.mojang.com/mc/game/version_manifest_v2.json` -> the entry whose id is
  the server's Minecraft version (state.server.minecraft; unknown id: newest release, one WARN) ->
  its version json (host `piston-meta.mojang.com` or `launchermeta.mojang.com`) -> `downloads.client`
  (`url`, `sha1`, `size`; host must be `piston-data.mojang.com`). Use system `curl` like the update
  checker (https only, redirects off, 10 s connect / 120 s total timeout, size cap 64 MiB, verify the
  SHA-1 from the manifest, write to a temp file then rename). One download at a time; failures back
  off 10 minutes. Run on a background thread, never on the server thread.
* Reading: open the jar with the `zip` crate (deflate only), index entry names once. Serve only
  these prefixes (everything else 404): `assets/minecraft/textures/`, `assets/minecraft/models/`,
  `assets/minecraft/items/`, `assets/minecraft/blockstates/`, `assets/minecraft/font/`,
  `assets/minecraft/atlases/`, `assets/minecraft/lang/en_us.json`, `assets/minecraft/texts/`;
  reject `..`, backslashes, absolute paths, NUL; max entry 8 MiB.
* Routes (all behind Soul2Web's login): `GET assets/status` -> `{"state":"off|missing|downloading|ready|error","version":"...","message":"","progress":0.0-1.0}`;
  `POST assets/prepare` starts the download when `missing`; `GET assets/f/<path under assets/minecraft/>`
  -> the file with the right content type (`image/png`, `application/json`), `Cache-Control: private,
  max-age=3600`, `404` empty if absent; `GET assets/index?prefix=textures/item/` -> JSON array of names
  (for the item picker); `GET assets/skin/<name-or-hash>`: PNG skin for `#HEAD: <player>` or a Base64
  texture value: resolve through `https://sessionserver.mojang.com/session/minecraft/profile/<uuid>`
  and `https://api.mojang.com/users/profiles/minecraft/<name>`, only fetch textures from host
  `textures.minecraft.net` (https, 64 KiB cap, PNG magic check, 64x64 or 64x32 only), cache on disk by
  hash for 24 h, rate limit 10 lookups/min. Never fetch an arbitrary URL from user input.
* The `state` response gets `"assets": {"state": ..., "version": ...}`. CSP gets `img-src 'self' data:
  blob:` (textures are decoded to blobs).

## Frontend modules (plain scripts, loaded by `index.html` with `defer`, no bundler)

* `editor/mc-assets.js` -> `window.MCAssets`: `status()`, `prepare()`, `json(path)`, `image(path)`
  (cached `ImageBitmap`/`HTMLImageElement`), `index(prefix)`, `skin(nameOrValue)`, events `onchange`.
  Paths are relative to `assets/minecraft/` (e.g. `models/item/diamond_sword.json`).
* `editor/mc3d.js` -> `window.MC3D`: a small WebGL1 renderer (falls back to a 2D software rasteriser
  if WebGL is missing), nearest-neighbour textures, transparent cutout, tint, fixed or auto-rotating
  camera, `MC3D.view(canvas, options)` returning `{ setItem(spec), setBlock(id), setHead(spec),
  setEntity(id, options), setCamera(...), render(), dispose() }`. Item models: resolve
  `items/<id>.json` (1.21.4+ item model definitions: model, condition, select, range_dispatch,
  composite, special; evaluate with default state) and `models/**.json` with `parent` chains,
  `builtin/generated` layers (extruded 1/16 thick sprites), `builtin/entity` specials
  (chests, banners, shields, skulls via skull textures), element rotation, face UV/rotation/tint/
  cullface, `display` transforms for `ground`, `gui`, `head`, `fixed`, `thirdperson_righthand`.
  Biome tint colours fixed (grass `#91BD59`, foliage `#77AB2F`, water `#3F76E4`). Enchant glint
  optional. Player heads: skull model with the 64x64 skin (head + hat layer, 8x8x8 box and 8.5 overlay).
* `editor/mobs.js` -> `window.MCMobs` (geometry data, no assets): `MCMobs.ids` (lower-case
  Bukkit-style ids like `zombie`), `MCMobs.get(id)` returns a model in Mojang model-part format:

```js
{ id: 'zombie', texture: 'entity/zombie/zombie.png', texW: 64, texH: 64, scale: 1,
  height: 1.95, width: 0.6,                         // hitbox in blocks
  layers: [ { texture: 'entity/zombie/zombie.png' } ],   // extra overlay layers (optional)
  parts: [ { name: 'head', pivot: [0, 24, 0], rotation: [0, 0, 0],   // pixels, y UP, degrees
             cubes: [ { u: 0, v: 0, x: -4, y: 24, z: -4, w: 8, h: 8, d: 8, inflate: 0, mirror: false } ],
             children: [ ... ] } ] }
```

  Coordinates are in pixels (16 per block) with y up (already converted from Mojang's y-down model
  space), cube `x,y,z` is the minimum corner in model space, `u,v` the standard Minecraft box UV
  offset in the texture (the renderer unwraps top/bottom/front/back/left/right exactly like the
  game, with `mirror`). The renderer applies the entity's usual +180 degree facing like a display
  entity (front towards the camera at yaw 0).
* `editor/mcfont.js` -> `window.MCFont`: renders text with the real bitmap font from the client jar
  (`font/default.json` providers: `bitmap` ascii/accented/nonlatin atlases, `space`, `legacy_unicode`
  falls back to the system font), formatting like the game (colours, bold with 1 px offset and
  advance, italic shear, underline, strikethrough, obfuscated, drop shadow at 1/4 px offset with the
  shadow colour rule), as a `<canvas>` drawn at integer pixel scale; `MCFont.render(components, opts)`
  returns a canvas; `MCFont.measure`. Text display look: background `#40000000` box with 1 px
  padding like `text_display`, line spacing 10 px.
