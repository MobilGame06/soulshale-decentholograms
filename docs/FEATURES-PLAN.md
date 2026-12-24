# Feature plan and status (0.1.0)

Every feature of [FEATURES.md](FEATURES.md) with its status after integration.

- `[x]` implemented, wired into the plugin and unit tested; **not yet verified on a live server**
- `[~]` implemented with a limit (stated)
- `[ ]` not implemented

Live verification is tracked in [testing/LIVE-TEST.md](testing/LIVE-TEST.md).

## 1. Commands (FEATURES 1)

- [x] 1.1 `/dh` with aliases `dh`, `holo`, `hologram`, `holograms`, `decentholograms` (one tree per root)
- [x] 1.1 `version`, `help`, `list [page]`, `reload`
- [x] 1.1 `convert <plugin> [file]` (CMI, FutureHolograms, GHolo, Holograms, HolographicDisplays)
- [x] 1.1 `profiler help|start|stop|reset|stats`
- [x] 1.2 `features list|info|enable|disable|reload|help`
- [x] 1.3 hologram `create` (`-l:`, `--center`, `<HAND>`), `delete`, `clone` (`temp`), `rename`, `enable`, `disable`, `info`, `lines`, `update`
- [x] 1.3 `move` (relative `~`), `movehere`, `teleport`, `center`, `align`, `near`, `downorigin`, `setfacing`, `setdisplayrange`, `setupdaterange`, `setupdateinterval`, `setpermission`, `addflag`, `removeflag`
- [x] 1.4 `lines add|insert|set|remove|swap|edit|info|height|offsetx|offsetz|setfacing|align|setpermission|addflag|removeflag`
- [x] 1.5 `pages add|insert|remove|swap|switch|actions|addaction|removeaction|clearactions`
- [x] 1.6 `displays` (create, delete, rename, clone, enable, disable, move, movehere, teleport, center, set-facing, display-range, update-interval, list, nearby, attribute, reset-attribute, list-attributes, set-block, set-item, text lines)
- [x] Tab completion for all of the above (hologram names, pages, lines, actions, items, entities, attributes)

## 2. Permissions (FEATURES 2)

- [x] node table, defaults, admin and group expansion, both `hologram` and `holograms` spellings
- [x] rule applied in every command, in tab completion, in the `PERMISSION:` action
- [x] hologram and line permission in the visibility pass (line permissions re-checked every pass)

## 3. config.yml (FEATURES 3)

- [x] all keys, defaults, clamps, warnings; written on first start
- [x] `custom-replacements`, `defaults.lru-cache-size`, `click-cooldown`, `allow-placeholders-inside-animations`, `update-visibility-on-teleport`, `holograms-eye-level-positioning`, `displays-eye-level-positioning`, `damage-display`, `healing-display`
- [x] `update-checker` (default false, opt in; uses the system `curl`)
- [~] `player-skin-connection-timeout` is read and clamped but nothing uses it: player head textures come from the host, no skin download is made
- [x] additions of this plugin: `layout.*` and `click.*` calibration keys

## 4. Files (FEATURES 4)

- [x] 4.1 classic files: read, write, unknown keys kept, legacy migration, recursive scan, deferral by world, async coalesced atomic saves, world UUIDs
- [x] 4.2 display files and `attribute-defaults.yml`
- [x] 4.3 custom animation files, loaded at start and on reload (the folder is created if missing)
- [x] `lang.yml` overlay on the built-in phrase table

## 5. Line content (FEATURES 5)

- [x] text lines as `text_display` (billboard centre, translucent background, no wrapping), blank lines without a background box
- [x] `#ICON`, `#HEAD`, `#SMALLHEAD`, `#ENTITY` with material/entity name translation, NBT to components, head textures (name, UUID, Base64, `{player}`, `HEADDATABASE_` through an optional `heads.yml`)
- [x] legacy codes, `#rrggbb`, `<#rrggbb>`, `{#rrggbb}`, gradients, `<RAINBOW<n>>`/`<RAINBOW:n>`, `&u`, colour LRU cache (skipped for lines that change with time or viewer)
- [x] processing order: replacements, built-ins, host placeholders, animations, colours

## 6. Animations (FEATURES 6)

- [x] `colors`/`colours`, `wave`, `burn`, `typewriter`, `scroll`, nested tags, `&u`, custom files with `{text}`
- [x] the engine updates an animated line only at the ticks where its frame can change
- [x] custom files reload with `/dh reload`

## 7. Placeholders (FEATURES 7)

- [x] `{player}`, `{page}`, `{pages}`, `%identifier_params%` per viewer through the host, `{damage}`, `{heal}`, `{text}`
- [x] only lines with placeholders are refreshed every `update-interval`

## 8. Flags (FEATURES 8)

- [x] `DISABLE_UPDATING`, `DISABLE_PLACEHOLDERS`, `DISABLE_ANIMATIONS`, `DISABLE_ACTIONS` (model, commands, formatter, refresh loop, click planner)

## 9. Actions and clicks (FEATURES 9)

- [x] click types, parse/serialize of all 11 actions (`SOUND:name[:volume[:pitch]]`), cooldown, range and page checks
- [x] packet listeners, one interaction hitbox per page with actions, cancellable `decentholograms:click`
- [x] `MESSAGE`, `COMMAND`, `CONSOLE`, `CONNECT`, `TELEPORT`, `SOUND`, `PERMISSION`, `NEXT_PAGE`, `PREV_PAGE`, `PAGE`, `NONE`
- [~] `COMMAND:text` without `/` has no "chat as player" API in the SDK: it is run as a command (documented deviation, FEASIBILITY 1 row 21)

## 10. Pages and per-player state (FEATURES 10)

- [x] per-player pages, switching, cleanup on quit, empty pages
- [x] show/hide lists and default visibility in the engine (`Engine::show_player` and friends)
- [ ] a Rust or event API that lets other plugins use the show/hide lists: the engine has the methods, no public plugin API exposes them yet

## 11. Visibility, update, tick (FEATURES 11)

- [x] 20-tick visibility pass, display range, update range, due queue per hologram, one 1-tick task
- [x] join, quit, respawn, world change and (optionally) teleport resync; periodic reconcile
- [x] world unload disables holograms of that world in memory only; world load enables them again
- [x] line layout, down origin, offsets, facing, calibration keys
- [x] temporary lines with lifetime (damage and healing displays)
- [x] persistence after every mutation

## 12. Display attributes (FEATURES 12)

- [x] 19 attributes, value parsers and constraints, colour syntax (`RGB`, `RGBA`, `HEX`, `HEXA`, `HSV`, `HSVA`, named, `CHROMA`), defaults, mapping to entity metadata
- [x] own tick task and engine for display holograms (display range 256)

## 13. Features (FEATURES 13)

- [x] `damage_display`, `healing_display` (critical-hit rule, armour and absorption computed from the event)

## 14. Compatibility and converters (FEATURES 14)

- [x] CMI, FutureHolograms, GHolo, Holograms, HolographicDisplays converters with counters
- [x] placeholders through the host's provider chain; HeadDatabase ids through optional `heads.yml`
- [x] update checker (opt-in)

## 15. API (FEATURES 15)

- [x] custom events `decentholograms:click|reload|enable|disable|register|unregister`; the last four are derived from registry changes and fired from the engine's 1-tick task (up to 5 ticks late), `reload` after `/dh reload`
- [x] `%dh_*%` placeholder provider
- [ ] Rust API crate for other Soulshale plugins

## 16. Performance (FEATURES 16)

- [x] change detection per line, due queue, frame precompute, colour cache, ticks skipped for static animation frames
- [~] the engine sends one packet per viewer. The render package has `*_many` calls (one encode for identical viewers, `render::apply`, `group_identical`) that the engine does not use yet; measure with the live test before adding it
- [ ] backend A (host fakes) for static public holograms

## 17. Messages and 18. Validation (FEATURES 17, 18)

- [x] all phrase keys with `{prefix}` and `%1$s`; numeric clamps, name rule, index bounds with messages

## 19. Open points

- [x] wiki versus source permission spelling: both registered
- [x] `<RAINBOW:n>` with or without colon: both accepted
- [x] classic display range 48 versus display holograms 256: separate defaults
- [ ] Bedrock translation of packet-spawned entities (live test)
