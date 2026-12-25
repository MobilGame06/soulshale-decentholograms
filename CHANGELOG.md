# Changelog

## [Unreleased]

### Added

- Web editor: `/dh editor` (node `dh.command.editor`, default op, player and console) gives a link to a browser editor for holograms, like the LuckPerms editor. The editor is a page of [Soul2Web](https://github.com/megapanelcloud/soul2web) (0.2.1 or newer), the shared web interface of Soulshale plugins: Soul2Web owns the login (a one-time link), the address and port (default `127.0.0.1:7160`), the HTTP and the limits; the plugin registers the page files, the routes and a live channel. Changes are sent as a batch, checked by the same rules as the commands (names, limits, per node permissions of the logged-in user) and applied on the server thread, so viewers see them at once. Other changes (commands, reload, other editors) show up in the open editor through a live channel (`api/events`, server-sent events) and the non-blocking `api/poll`. Without Soul2Web the editor is off: the log says so once, `/dh editor` tells you that it needs Soul2Web, and everything else works. `/dh editor close` points at `/web disconnect soulshale-decentholograms`. Configure it in the new `editor:` section of `config.yml` (`enabled`, `allow-delete`); the old own-server keys `bind`, `port`, `public-url`, `session-minutes` and `max-sessions` are ignored with a warning. The contract is `docs/EDITOR-API.md`.
- Web editor assets: for the preview of items, blocks, heads, mobs and the game font the plugin downloads the Minecraft client jar of the server's version from Mojang (system `curl`, https only, hosts checked, SHA-1 verified, cached, retried after 10 minutes at the earliest) and serves the allowed texture, model and font files to the editor under `assets/`. Nothing is distributed with the plugin; the assets are subject to the Minecraft EULA. Player skins are fetched only from `textures.minecraft.net`, rate limited and cached for 24 hours. New `editor:` keys `assets`, `client-jar` and `assets-cache`; `api/state` reports `assets`; the download runs on its own thread. See `docs/EDITOR-API.md`.
- New dependencies: `soul2web-api` (git tag `v0.2.1`), `serde_json`, `sha1`, `zip` (deflate only) and `base64`.

### Changed

- Needs Soulshale 0.1.0-beta.39 or newer (built against `v0.1.0-beta.39+mc26.4.1`), because `soul2web-api` is. `plugin.toml` names `soul2web` as a soft dependency.

## [1.0.1] - 2026-12-24

### Changed

- License: the plugin is now GPL-3.0-only instead of Apache-2.0, with a `NOTICE` that names the original. It was written from the public documentation and from reading the original's source, and it follows the original closely in message and command texts, animation arithmetic and file formats, so it is a derivative work of the GPL-3.0 original. The README no longer says that no code of the original was used. The plugin list description says that it is an unofficial port.

## [1.0.0] - 2026-12-24

First release. Built against Soulshale 0.1.0-beta.38. Tested with headless clients on live
servers; the visual calibration is described in the README.

### Changed

- `holograms-eye-level-positioning` is on by default: `/dh create` and `/dh movehere` place a hologram at eye height instead of at the feet. Set it to `false` for the original behaviour.

### Hardening

- Files: a save never overwrites a non-UTF-8 or oversized file without a `.bak`, Windows device names and case-only name clashes are refused, display files in sub-folders keep their path, every loader strips a BOM and caps files at 4 MiB.
- Engine: failed spawns back off exponentially (40 ticks up to 5 minutes), viewers are only dropped after missing from two passes, joins wait for the client, the entity kind table is released with its viewers, per-pass cost dropped by half with 500 viewers and 2000 holograms.
- Text: SNBT lists that never advanced, quadratic rainbow, animation and item scans and arithmetic overflows in animation timing are fixed.
- Commands: coordinates are limited to 30,000,000, edits are serialised, bad `clone -l:` shows usage, tab completion no longer offers player names to non-admins.
- Clicks and features: sound volume and teleport targets are limited, temp holograms are capped at 256, update tags are validated, curl output is capped, converters and display attributes reject non-finite values.

### Added

- Classic holograms: DecentHolograms-compatible files (read, write, legacy `lines:` migration,
  unknown keys kept, atomic coalesced saves, deferred loading by world, world UUIDs), rendered as
  packet-spawned display entities per viewer: text lines, `#ICON`, `#HEAD`, `#SMALLHEAD`, `#ENTITY`
  with item and NBT translation and head textures, down origin, facing, offsets, one interaction
  hitbox per page with actions.
- Text pipeline: custom replacements, `{player}`, `{page}`, `{pages}`, host placeholders per
  viewer, legacy and hex colours, gradients, `<RAINBOW>`, `&u`, colour LRU cache.
- Animations: `colors`, `wave`, `burn`, `typewriter`, `scroll`, nesting, custom `animations/*.yml`,
  frame sharing, ticks skipped for lines that cannot change.
- Visibility and pages: per-player pages, display and update range, hide/show lists, permissions,
  resync after join, respawn, world change and teleport, periodic reconcile.
- Clicks: packet listeners, cooldown, range and page checks, all click types, the eleven action
  types (`SOUND:name[:volume[:pitch]]` included), BungeeCord `CONNECT`, API events
  `decentholograms:click|reload|enable|disable|register|unregister`.
- Commands: `/dh` general, hologram, lines and pages groups, tab completion, pagination, clickable
  help, permissions with admin and group expansion, `lang.yml` messages, `<HAND>` content.
- Display holograms: `/dh displays`, 19 attributes with value parsers, `attribute-defaults.yml`.
- `/dh features` (damage and healing display), `/dh convert` (CMI, FutureHolograms, GHolo, Holograms,
  HolographicDisplays), `/dh profiler`, `%dh_*%` placeholders, opt-in update checker.
- `/dh reload` re-reads `config.yml`, `lang.yml`, holograms, displays, animations, `heads.yml` and
  the features without restarting; the plugin removes all entities when it is disabled.
- `config.yml` keys of this plugin: `layout.text-line-height-factor`, `layout.text-y-offset`,
  `layout.teleport-duration`, `click.hitbox-width`, `click.hitbox-min-height`.
- Documentation: commands, config, files, permissions, placeholders, FAQ, architecture, feature plan,
  live test checklist.
