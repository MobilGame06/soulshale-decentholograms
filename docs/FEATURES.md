# DecentHolograms: feature specification (for `soulshale-decentholograms`)

This is the behaviour specification the work packages implement. The original is GPL-3.0 and so is this plugin; this document describes behaviour and file formats only and contains no code of it.

Sources. `W:<path>` = https://wiki.decentholograms.eu/<path> (sitemap of 118 pages, fetched 2026-12-23, wiki "last updated 08 April 2026").
`S:<file>` = upstream source (GPL-3.0, read to specify the behaviour, HEAD `f7823d6d`), path relative to
`plugin/src/main/java/eu/decentsoftware/holograms/` unless it starts with `plugin/src/main/resources`.
Where wiki and source disagree this is marked **[DIFF]**. This document describes behaviour only.

Version facts. Since 2.10.0 DecentHolograms has two hologram kinds ([W:guides/first-hologram]):
**Classic** (armor stand / packet based, `/dh hologram`, `holograms/*.yml`, pages, clicks, actions, line types) and **Display**
(Display-entity based, `/dh displays`, `displays/*.yml`, attribute system, no pages, no actions, no clicks).

---------------------------------------------------------------------------------------------------

## 1. Commands

Root command `decentholograms`; aliases `/dh`, `/holo`, `/hologram`, `/holograms` ([W:commands], [S:plugin/commands/HologramsCommand.java] `aliases = {"holograms","hologram","dh","holo"}`).
Permission is identical for all aliases. A command with `permissions` passes if the sender has `dh.admin` OR any listed node
([S:api/commands/CommandValidator.java] `canExecute`). Player-only commands answer `Lang.ONLY_PLAYER` for the console.
Unknown sub command -> `command.unknown_sub_command`; `/dh` alone shows version (`dh.command.decentholograms`/`dh.default`); `/dh help` or `?` lists commands the sender may use.

### 1.1 General

| Command | Aliases | Args | Perm node (source) | Behaviour | Source |
|---|---|---|---|---|---|
| `/dh version` | `ver`, `about` | - | `dh.command.version` (default: everyone, via `dh.default`) | print plugin version | W:commands/version |
| `/dh help` | `?` | - | `dh.command.help` | list general commands (excludes HologramSubCommand group) | S:HologramsCommand |
| `/dh reload` | - | - | `dh.command.reload` | reload config.yml, lang, animations, all holograms (`HologramManager.reload`: clear map, re-read `holograms/**/*.yml`, then `updateVisibility`); fires `DecentHologramsReloadEvent`; message `reloaded` with ms | W:commands/reload |
| `/dh list [page]` | - | page (1-based) | `dh.command.list` | paginated (15 per page) list: `name | world, x, y, z`; disabled holograms red; clickable pager for players; "There are currently no holograms." | S:HologramsCommand |
| `/dh convert <plugin> [file]` | - | plugin = CMI, FutureHolograms, GHolo, Holograms, HolographicDisplays; optional file path | `dh.command.convert` | converts other plugin files (plugin need not be installed); prints total/successful/skipped/failed counts and a "support is limited" note for limited converters; unknown plugin -> error | W:commands/convert, W:features/compatability |
| `/dh profiler help|start|stop|reset [timer]|stats [timer]` | - | - | `dh.command.profiler[.help|.start|.stop|.reset|.stats]` | internal timing profiler. **Not on the wiki**, only in source/plugin.yml (low priority) | S:profiler/command, plugin.yml |

### 1.2 `/dh features` (aliases `feature`, `f`) - perm `dh.command.features` + `.<sub>`

| Sub | Aliases | Args | Perm | Notes |
|---|---|---|---|---|
| `list` | - | - | `dh.command.features.list` | name + enabled/disabled for each feature |
| `info <feature>` | - | feature | `.info` | name, description, status |
| `enable <feature>` | `on` | feature | `.enable` | `feature.enabled` / `feature.already_enabled` |
| `disable <feature>` | `off` | feature | `.disable` | `feature.disabled` / `feature.already_disabled` |
| `reload <feature>` | - | feature | `.reload` | re-read the feature's config section |
| `help` | - | - | `.help` | (source only) |

Feature names (source): `damage_display`, `healing_display` ([S:plugin/features/*.java] `super("damage_display")`). Unknown -> `feature.does_not_exist`. Source: W:commands/features/*.

### 1.3 `/dh hologram` (aliases `holograms`, `holo`, `h`) - Classic holograms

Hologram name must match `[a-zA-Z0-9_-]+` ([S:api/utils/Common.java] `NAME_REGEX`), else `hologram.invalid_name`; existing -> `hologram.already_exists`; unknown -> `hologram.does_not_exist`.
Permission nodes in plugin.yml are `dh.command.holograms.<sub>` (group node `dh.command.holograms`); the wiki prints `dh.command.hologram.<sub>` **[DIFF]**. The source nodes are authoritative at runtime. Accept both (see FEASIBILITY.md).

| Sub | Aliases | Arguments | Behaviour / validation | Source |
|---|---|---|---|---|
| `create` | `c`, `new` | `<name> [-l:<world>:<x>:<y>:<z>] [--center] [content...]` | Anything not matching `-l:` (valid location) or `--center` is line content. Console must give `-l:`. No content -> `defaults.text`. Location defaults to player feet (`holograms-eye-level-positioning` -> eye). `--center` snaps X/Z to block centre. Saves file, registers, shows to all. Supports `<HAND>` token in content (replaced by held item as `#ICON`-style content, STONE if empty hand) | W:commands/hologram/create, S:HologramSubCommand |
| `delete` | `del`, `remove`, `rem` | `<hologram>` | deletes registered hologram and its file | W |
| `clone` | `copy` | `<hologram> <name> [temp] [-l:<world>:<x>:<y>:<z>]` | copy incl. lines, actions; `temp=true` -> not saved, gone after reload; console needs `-l:`; temp must be true/false (`Value of temp must be true or false.`) | W |
| `rename` | - | `<hologram> <new_name>` | | W |
| `enable` | `on` | `<hologram>` | `hologram.enabled` / `already_enabled` | W |
| `disable` | `off` | `<hologram>` | `hologram.disabled` / `already_disabled` | W |
| `info` | - | `<hologram>` | prints name, location, enabled, permission, page count, facing, down origin, update interval + range, display range, flags | W |
| `lines` | - | `<hologram> <page> [listPage]` | paginated line list of one page, with click-to-edit for players | W, S |
| `move` | `mv` | `<hologram> <x> <y> <z>` | supports relative `~` style via `Validator.getLocationValue` | W, S |
| `movehere` | `mvhr` | `<hologram>` | player only | W |
| `teleport` | `tele`, `tp` | `<hologram>` | player only; `hologram.world_does_not_exist` if world gone | W |
| `center` | - | `<hologram>` | snap to block centre (truncate, then +-0.5 depending on sign relation) | W |
| `align` | - | `<hologram> <X|Y|Z|XZ|FACING> <otherHologram>` | cannot align to itself (`align_self`); unknown axis `align_axis`; FACING copies facing | W, S |
| `near` | - | `<distance>` | player only; lists holograms within range | W |
| `update` | - | `<hologram>` | force refresh: hide and show again | W |
| `downorigin` | - | `<hologram> <true|false>` | anchor at bottom; new lines push the hologram up | W |
| `setfacing` | `facing`, `face`, `setface` | `<hologram> <-180..180|NORTH|EAST|SOUTH|WEST>` | affects heads/small heads/entities only, not text; `Facing must be a valid number between -180 and 180.` | W, S |
| `setdisplayrange` | - | `<hologram> <range>` | integer 1..64 in source (`Range must be a valid number between 1 and 64.`); config default clamps to 1..48 | S |
| `setupdaterange` | - | `<hologram> <range>` | 1..64 | W, S |
| `setupdateinterval` | `updateinterval` | `<hologram> <ticks>` | 1..1200 | W, S |
| `setpermission` | `permission`, `setperm`, `perm` | `<hologram> [permission]` | empty removes; `permission_set` / `permission_removed` | W |
| `addflag` / `removeflag` | - | `<hologram> <flag>` | flags: see section 8; unknown flag -> `Flag "x" wasn't found.` | W |

### 1.4 `/dh lines` (aliases `line`, `l`)

All take `<hologram> <page> ...` (page is 1-based in commands; `page.does_not_exist`, `line.does_not_exist` errors).

| Sub | Aliases | Args | Notes |
|---|---|---|---|
| `add` | `append` | `<hologram> <page> [content]` | default text if empty; `<HAND>` supported |
| `insert` | - | `<hologram> <page> <line> [content]` | line and all after move down |
| `set` | - | `<hologram> <page> <line> <content>` | |
| `remove` | `del`, `delete`, `rem` | `<hologram> <page> <line>` | |
| `swap` | - | `<hologram> <page> <line1> <line2>` | self-swap -> `line.swap_self` |
| `edit` | `e` | `<hologram> <page> <line>` | player only; sends clickable text that prefills `/dh lines set ...` with current content (hover shows content) |
| `info` | - | `<hologram> <page> <line>` | hologram name, index, location, content, height, offsets |
| `height` | `setheight` | `<hologram> <page> <line> <h>` | 0..2.5 inclusive |
| `offsetx` | `offx`, `xoff`, `xoffset` | `<hologram> <page> <line> <o>` | -2.5..2.5 inclusive |
| `offsetz` | `offz`, `zoff`, `zoffset` | same | -2.5..2.5 |
| `setfacing` | `facing`, `face` | `<hologram> <page> <line> <-180..180|NORTH|EAST|SOUTH|WEST>` | no effect on text lines |
| `align` | - | `<hologram> <page> <line1> <line2> <X|Z|XZ|FACING>` | `line.align_self`, `line.align_axis` |
| `setpermission` | `perm`, `permission`, `setperm` | `<hologram> <page> <line> [permission]` | per-line visibility permission |
| `addflag` / `removeflag` | - | `<hologram> <page> <line> <flag>` | |

Perm nodes `dh.command.lines.<sub>`; source: W:commands/hologram-lines/*, S:plugin/commands/LineSubCommand.java.

### 1.5 `/dh pages` (aliases `page`, `p`)

| Sub | Aliases | Args | Notes |
|---|---|---|---|
| `add` | `append` | `<hologram> [content]` | new page whose first line = content or default text |
| `insert` | - | `<hologram> <page> [content]` | page and following shift back |
| `remove` | `del`, `delete`, `rem` | `<hologram> <page>` | following pages move up; a hologram always keeps >= 1 page |
| `swap` | - | `<hologram> <page1> <page2>` | self-swap -> `page.swap_self` |
| `switch` | `go`, `view` | `<hologram> <page> [player]` | switches the viewed page for the target player (executor if omitted; console must name a player) |
| `actions` | - | `<hologram> <page> <click_type> [listPage]` | list actions (`action.no_actions` if none) |
| `addaction` | - | `<hologram> <page> <click_type> <action>` | action string, see 5 |
| `removeaction` | `remaction` | `<hologram> <page> <click_type> <index>` | |
| `clearactions` | - | `<hologram> <page> <click_type>` | |

Perm nodes `dh.command.pages.<sub>`. Errors: `action.click_type_does_not_exist`, `action.does_not_exist`. Source: W:commands/hologram-pages/*.

### 1.6 `/dh displays` (aliases `display`, `d`) - Display-entity holograms

Perm nodes `dh.command.displays.<sub>` (note: text-line subs are `dh.command.displays.text.addline|insertline|removeline|setline|swaplines`). Name regex as above.

| Sub | Aliases | Args | Notes |
|---|---|---|---|
| `help` | `?` | - | |
| `create` | `new`, `c` | `<TEXT|ITEM|BLOCK> <name> [content]` | content: text; item id (`minecraft:dirt`); block type. Item/block types require content (`display.missing_item_content` / `missing_block_content`); invalid type -> `display.invalid_type` listing valid types. `displays-eye-level-positioning` |
| `delete` | `del` | `<name>` | removes file too |
| `rename` / `clone` | - | `<name> <new>` | |
| `enable` / `disable` | - | `<name>` | |
| `move` | `mv` | `<name> <x> <y> <z>` | |
| `movehere` | `mvhr` | `<name>` | player only |
| `teleport` | `tp`, `tele` | `<name>` | player only |
| `center` | - | `<name>` | |
| `set-facing` | `setfacing`, `facing`, `face` | `<name> <yaw -180..180> [pitch -90..90]` | pitch defaults to current |
| `display-range` | `displayrange` | `<name> <1..256>` | |
| `update-interval` | `updateinterval` | `<name> <ticks>` | |
| `list` | - | `[page]` | player only |
| `nearby` | `near` | `<range> [page]` | player only |
| `attribute` | - | `<name> <attribute> [value...]` | get (no value) or set; tab-completion per attribute handler; see 11 |
| `reset-attribute` | - | `<name> <attribute>` | reverts to `attribute-defaults.yml` |
| `list-attributes` | `listattributes` | `<name>` | |
| `set-block` | - | `<name> <block_type>` | BLOCK displays only (`display.wrong_type`) |
| `set-item` | `setitem`, `item` | `<name> <namespace:id>` | ITEM displays only |
| `addline` | `appendline` | `<name> <text>` | TEXT only |
| `insertline` | - | `<name> <index> <text>` | |
| `removeline` | `remline` | `<name> <index>` | |
| `setline` | - | `<name> <index> <text>` | |
| `swap-lines` | `swaplines` | `<name> <i1> <i2>` | `cannot_swap_self` |

Source: W:commands/displays/*, S:display/command/*.

---------------------------------------------------------------------------------------------------

## 2. Permissions (S:plugin/src/main/resources/plugin.yml, W:commands/permissions)

| Node | Default | Meaning |
|---|---|---|
| `dh.admin` | op (parent of `dh.command`) | everything; also checked first by every command |
| `dh.default` | true | children `dh.command.decentholograms`, `dh.command.version` |
| `dh.command` | op | all command nodes |
| `dh.command.decentholograms`, `.version` | true | `/dh` base and version |
| `dh.command.reload|list|help|convert` | op | single commands |
| `dh.command.features[.list|info|enable|disable|reload|help]` | op | |
| `dh.command.holograms[.update|align|center|clone|create|delete|disable|setdisplayrange|downorigin|enable|setfacing|addflag|removeflag|help|info|lines|movehere|move|near|setpermission|teleport|setupdateinterval|setupdaterange|rename]` | op | |
| `dh.command.lines[.add|align|edit|addflag|removeflag|height|help|info|insert|offsetx|offsetz|setpermission|remove|set|swap|setfacing]` | op | |
| `dh.command.pages[.help|add|insert|remove|swap|switch|actions|clearactions|addaction|removeaction]` | op | |
| `dh.command.displays[.help|create|delete|move|rename|clone|enable|disable|displayrange|updateinterval|attribute|resetattribute|listattributes|center|movehere|teleport|facing|list|nearby|setblock|setitem|text.addline|text.insertline|text.removeline|text.setline|text.swaplines]` | op | |
| `dh.command.profiler[.help|start|stop|reset|stats]` | op | |
| user-defined | - | hologram `permission` / line `permission` / `PERMISSION:<node>` action, free-form nodes |

Group semantics: giving `dh.command.holograms` grants every `dh.command.holograms.*` child. Wiki also shows `dh.command.<command>.<subcommand>` pattern **[DIFF]** with `hologram` singular.

---------------------------------------------------------------------------------------------------

## 3. config.yml (S:plugin/src/main/resources/config.yml, S:api/Settings.java, W:configuration/config)

| Key | Default | Range / note |
|---|---|---|
| `defaults.text` | `Blank Line` | text of a new line when none is given |
| `defaults.display-range` | 48 | clamped 1..48 (Settings `@Key min/max`) |
| `defaults.update-range` | 48 | clamped 1..48 |
| `defaults.update-interval` | 20 (ticks) | clamped 1..1200 |
| `defaults.lru-cache-size` | 500 | 5..10000; cache of colour-pattern processing results |
| `defaults.height.text` | 0.3 | 0..2.5 |
| `defaults.height.icon` | 0.6 | 0..2.5 |
| `defaults.height.head` | 0.75 | 0..2.5 |
| `defaults.height.smallhead` | 0.6 | 0..2.5 |
| `defaults.down-origin` | false | |
| `update-checker` | true | startup check, message to `dh.admin` on join (`new_version_available`) |
| `click-cooldown` | 1 (ticks) | 1..300 per-player cooldown between handled clicks |
| `allow-placeholders-inside-animations` | false | resolve placeholders inside animation frames (CPU heavy) |
| `update-visibility-on-teleport` | false | hide all holograms for the player on teleport/respawn (they get re-shown by the visibility tick) |
| `holograms-eye-level-positioning` | true | create/move at eye height instead of feet |
| `displays-eye-level-positioning` | false | same for displays |
| `player-skin-connection-timeout` | 5 (s) | 1..60, skin/UUID fetch timeout |
| `damage-display.enabled` | false | feature, section 13 |
| `damage-display.players` / `.mobs` | true / true | |
| `damage-display.zero-damage` | false | show 0-or-less damage |
| `damage-display.duration` | 40 ticks | |
| `damage-display.appearance` | `&c{damage}` | `{damage}` placeholder; animations and placeholders work |
| `damage-display.critical-appearance` | `&4&lCrit!&4 {damage}` | |
| `damage-display.height` | 0 | extra Y offset (base is entity location +1) |
| `healing-display.enabled/players/mobs/duration/height` | false / true / true / 40 / 0 | |
| `healing-display.appearance` | `&a+ {heal}` | `{heal}` |
| `custom-replacements.<token>` | `[x]`,`[X]`->`█`; `[/]`->`▌`; `[,]`->`░`; `[,,]`->`▒`; `[,,,]`->`▓`; `[p]`,`[P]`->`•`; `[\|]`->`⎹` | arbitrary user tokens, plain `String.replace` applied to line content; non-string values skipped |

Command prefix (`Common.PREFIX`) default `&8[&3DecentHolograms&8] &7`. `lang.yml` keys: see section 17.

---------------------------------------------------------------------------------------------------

## 4. File layout and formats

Data folder `plugins/DecentHolograms/`:

| Path | Content |
|---|---|
| `config.yml`, `lang.yml`, `attribute-defaults.yml` | settings, messages, display defaults |
| `holograms/**.yml` | one Classic hologram per file, name = file name (recursive, name regex `[a-zA-Z0-9_-]+\.yml`) [S:HologramManager.loadHolograms] |
| `displays/*.yml` | one Display per file [S:display/config/DisplayRepository `DISPLAYS_DIR`] |
| `animations/*.yml` | custom animations, name = file name minus `.yml`, a leading `animation_` prefix is stripped [W:features/animations/custom-animations] |

### 4.1 Classic hologram file ([W:configuration/hologram], [S:api/holograms/Hologram.fromFile / save])

```yaml
location: world:0.500:100.0:0.500      # <world>:<x>:<y>:<z> (also accepts world UUID); unloaded world -> hologram deferred until WorldLoadEvent
enabled: true
permission: some.node                  # optional (source only; not in wiki example)
flags: [DISABLE_ACTIONS]               # optional list of EnumFlag names (source only)
display-range: 64                      # default config
update-range: 64
update-interval: 20
facing: 0.0                            # 0 south, 90 west, +-180 north, 270/-90 east
down-origin: false
pages:
- lines:
  - content: "Page Line"
    height: 0.3
    offsetX: 0.0
    offsetZ: 0.0
    facing: 90.0                       # written only when different from hologram facing
    permission: node                   # optional
    flags: [DISABLE_ANIMATIONS]        # optional
  actions:
    LEFT: ["MESSAGE:hi"]
    RIGHT: [...]
    SHIFT_LEFT: [...]
    SHIFT_RIGHT: [...]
```

Loading rules: missing `enabled` -> true; `display-range`/`update-range`/`update-interval` fall back to config defaults; legacy format with top-level `lines:` section (map of keyed sections) is migrated to `pages:`; first page object reuses page 0; invalid action string -> warning `Failed to parse action ...` and skip (rest loads); invalid flags on a line -> warning and line flags skipped; any exception -> `Failed to load hologram from file '...'` and the hologram is skipped; `LocationParseException` (world not loaded) stores the file under the world name in `toLoad` and loads on `WorldLoadEvent`.
`pitch` of the stored location is forced 0, yaw = `facing`.

### 4.2 Display file ([S:display/config/dto/*, display/DisplayBase])

```yaml
type: TEXT | ITEM | BLOCK     # required
location: {world, x, y, z, yaw, pitch}   # required
settings: {enabled: true, display-range: 256, update-interval: 20}
attributes:
  <attribute-name>: {value-type: "<type>", value: <typed value>}
pages: [{lines: ["text", ...]}]           # TEXT only (single page used)
item: "minecraft:..."                      # ITEM
block: "minecraft:..."                     # BLOCK
```

Value types: `billboard_constraints`, `vector3f {x,y,z}`, `float`, `integer`, `boolean`, `string`, `brightness {block-light, sky-light}`, `rgba {red,green,blue,alpha}`, `text_alignment`, `item_display_type`, `chroma` (animated colour). Defaults: display `display-range` 256, `update-interval` 20 (note: differs from classic).

### 4.3 Animation file ([W:features/animations/custom-animations], [S:api/animations/custom/CustomTextAnimation])

```yaml
speed: 2        # ticks per step (default 1)
pause: 20       # ticks to wait at the end (default 1)
steps: ['Example 1 {text}', 'Example 2']   # {text} = body between <#ANIM:..> tags
```
Step index uses `getCurrentStep(step, steps.size()-1)`; formatting/colours allowed; placeholders only when `allow-placeholders-inside-animations`.

---------------------------------------------------------------------------------------------------

## 5. Line content types (Classic) [W:features/line-content, S:api/holograms/HologramLine]

Type is chosen by case-insensitive prefix of the stored content; unknown/none = TEXT.

| Content | Type | Rendering in original | Default height (config) | Click-box Y offsets (S:HologramLineType `offsetY`, `clickableOffsetY`) |
|---|---|---|---|---|
| plain text | TEXT | armor stand custom-name (or NMS text renderer) | `defaults.height.text` 0.3 | -0.5, -2.45 |
| `#ICON: <item>[:<data>] [(<head-value>)] [{<nbt>}]` | ICON | dropped-item entity on a hidden stand; spins/floats like a dropped item | 0.6 | -0.55, -1.325 |
| `#HEAD: <item> ...` | HEAD | item/block on the head slot of a normal armor stand (no spin) | 0.75 | -2.0, -2.0 |
| `#SMALLHEAD: <item> ...` | SMALLHEAD | same on a small armor stand | 0.6 | -1.1875, -1.1875 |
| `#ENTITY: <entity>` | ENTITY | the mob (NoAI, sitting pose if available); height is computed from the entity type | computed | 0, -1.5 |

Details.
- `<item>` is a Bukkit material name (`PLAYER_HEAD`, `GRASS_BLOCK`, `LEATHER_CHESTPLATE`); `:<data>` only pre-1.13. `{...}` is item NBT (example `{display:{color:3847138}}`, `{CustomModelData:1}`) ([W]); source `HologramItem` also substitutes `{player}` inside extras.
- `(<value>)` head texture for `PLAYER_HEAD`: player name; placeholder resolving to name or texture (`({player})`, PAPI); Base64 `textures` value; `HEADDATABASE_<id>` with HeadDatabase plugin ([W:installation], [S:api/utils/HeadDatabaseUtils]).
- `#ENTITY:` names: Bukkit entity types (26.1 list), aliases via XSeries; blacklist (S:api/utils/entity/DecentEntityType): AREA_EFFECT_CLOUD, BLOCK_DISPLAY, CHEST/COMMAND_BLOCK/FURNACE/HOPPER/SPAWNER/TNT_MINECART, MINECART, DRAGON_FIREBALL, FIREBALL, SMALL_FIREBALL, EVOKER_FANGS, EXPERIENCE_ORB, FALLING_BLOCK, FIREWORK_ROCKET, FISHING_BOBBER, GLOW_ITEM_FRAME, ITEM_FRAME, INTERACTION, ITEM, ITEM_DISPLAY, TEXT_DISPLAY, LEASH_KNOT, LIGHTNING_BOLT, MANNEQUIN, MARKER, PAINTING, PLAYER, ... (list continues in source). Only types of the running server version are possible.
- Tab completion offers item materials after `#ICON:/#HEAD:/#SMALLHEAD:` and allowed entity names after `#ENTITY:`.
- Order of processing in a text line [S:HologramLine.parseContent...]: custom replacements (config) -> built-in replacements (`{player}`, `{page}`, `{pages}`) -> PlaceholderAPI -> animations (+ PAPI again if allowed in animations) -> colour/gradient pipeline (`IridiumColorAPI.processCached`, LRU cache `defaults.lru-cache-size`).
- Text line limits: no explicit line count limit in source/wiki (only chat length / client limits). Config clamps listed in section 3.

### 5.1 Colours and formatting (text lines) [W:features/line-content, S:api/utils/color/*]

| Syntax | Meaning |
|---|---|
| `&0-&f`, `&k-&o`, `&r` | legacy colour/format codes |
| `#rrggbb`, `&#rrggbb`, `<#rrggbb>`, `{#rrggbb}` | solid RGB (regex `[<{]#([A-Fa-f0-9]{6})[}>]` or `[&§]?#hex6`) |
| `<#rrggbb>text</#rrggbb>` (also `{#..}`/`{/#..}`) | gradient from first to second colour over `text` (regex: start tag, text w/o nested start tag, `[<{]/#hex6[}>]`) |
| `<RAINBOW<n>>text</RAINBOW>` | rainbow gradient, `n` 0..999 offset. Wiki writes `<RAINBOW:<int>>` **[DIFF]**; source regex is `<RAINBOW([0-9]{1,3})>(.*?)</RAINBOW>` (no colon). Accept both |
| `<#ANIM:colors>text</#ANIM>` or `&u` | animated rainbow ("HolographicDisplays style") |

---------------------------------------------------------------------------------------------------

## 6. Animations [W:features/animations, S:api/animations/*]

Syntax `<#ANIM:<name>>text</#ANIM>` and `<#ANIM:<name>:<arg1>,<arg2>>text</#ANIM>`. Source regex `[<{]#?ANIM:(\w+)(:\S+)?[}>](.*?)[<{]/#?ANIM[}>]` so `{ANIM:..}`, `<ANIM:..>` and `{#ANIM:..}` also match. Animations are global: one tick counter incremented every tick (`AnimationManager`, reset on reload). Step math: `step = tick / speed`; period = `maxSteps + pause/speed`; `currentStep = step mod period`, clamped to `maxSteps`.

| Name (aliases) | speed (ticks/step) | pause | Args | Behaviour |
|---|---|---|---|---|
| `colors` (`colours`) | 4 | 0 | optional list of colour codes (default `&c,&6,&e,&a,&b,&d`) | prefix colour cycles through the list |
| `wave` | 2 | 40 | `<primary>,<secondary>` (secondary default `&f`) | primary on all text; a window of `len/4` chars in secondary colour sweeps left to right |
| `burn` | 2 | 40 | `<before>,<after>` | text left of cursor gets arg[1] colour, rest arg[0]... (colours swap across cursor) |
| `typewriter` | 3 | 20 | - | reveals one char per step |
| `scroll` | 3 | 0 | - | window of `len/3*2` chars scrolling (wraps with a space) |
| custom (file) | file `speed`, `pause` | - | - | steps list, `{text}` substituted |

Colour/format codes inside the body are stripped for computation and the "special" formatting codes (`&l` etc.) re-applied per frame. Animations tick only when line has `containsAnimations` and no `DISABLE_ANIMATIONS`. Update cadence: animation frames are pushed every tick (`Hologram.tick` calls `updateAnimationsAll` on non-update ticks); full update (placeholders) every `update-interval` ticks.

---------------------------------------------------------------------------------------------------

## 7. Placeholders

| Form | Resolution | Source |
|---|---|---|
| `{player}` | viewing player's name (lines, actions MESSAGE/COMMAND/CONSOLE, skull textures, display lines) | S:HologramLine, ActionType |
| `{page}` | page number of the line's page, 1-based | S:HologramLine.parsePlaceholders |
| `{pages}` | page count of hologram | same |
| `%identifier_params%` | PlaceholderAPI, evaluated **per viewing player** at each update; exceptions logged and original string kept; null result -> empty | W:features/compatability, S:api/utils/PAPI |
| `{damage}`, `{heal}` | only in damage/healing display appearance; number formatted by `FeatureCommons.formatNumber` | S:plugin/features |
| `{text}` | only in custom animation steps | |
| `{papi: x}` | **not supported** natively; only a converter output rule (HolographicDisplays `{papi: x}` -> `%x%`) | W:features/compatability |

Notes: `DISABLE_PLACEHOLDERS` skips both builtins and PAPI; content without placeholders is rendered once and not refreshed (`containsPlaceholders` optimisation). Per-player text is cached in a per-line `playerTextMap`.
Display holograms resolve `{player}` and PAPI through `DisplayPlaceholderService` per viewer.

---------------------------------------------------------------------------------------------------

## 8. Flags [W:features/flags, S:api/holograms/enums/EnumFlag]

`DISABLE_UPDATING` (= no placeholder + animation refresh), `DISABLE_PLACEHOLDERS`, `DISABLE_ANIMATIONS`, `DISABLE_ACTIONS` (clicks ignored by actions but `HologramClickEvent` still fires). Settable on hologram, page (internal) and line. Stored in YAML as list of names.

---------------------------------------------------------------------------------------------------

## 9. Actions and clicks [W:features/actions, S:api/actions/*]

Click types: `LEFT`, `RIGHT`, `SHIFT_LEFT`, `SHIFT_RIGHT` (sneaking variants). Actions per page per click type, executed in order; an action returning false stops the chain (only `PERMISSION` and a failing `TELEPORT` parse return false). Stored as strings `TYPE:data` (split at first `:`); type name case-insensitive; unknown type -> `IllegalArgumentException("Invalid action type")` (command: `action.does_not_exist`).

| Action | Data | Behaviour |
|---|---|---|
| `MESSAGE:<msg>` | text | send to clicker; `{player}`, PAPI, colour codes |
| `COMMAND:<cmd>` | text | player chat: starting with `/` runs command; otherwise sends chat message; `{player}` + PAPI |
| `CONSOLE:<cmd>` | command | run from console (no proxy commands); `{player}` + PAPI |
| `CONNECT:<server>` | proxy server name | BungeeCord plugin message `Connect` |
| `TELEPORT:[<world>:]<x>:<y>:<z>[:<yaw>:<pitch>]` | 3 or 5 parts => current world prefixed | teleport clicker; yaw/pitch default current |
| `SOUND:<sound>[:<volume>:<pitch>]` | Bukkit sound name | volume/pitch default 1.0; both must be given together; bad name logs a warning |
| `PERMISSION:<node>` | node | false (stop) if missing/empty node or lacking permission |
| `NEXT_PAGE[:<hologram>]` | optional name | next page for that player only; ignored at last page |
| `PREV_PAGE[:<hologram>]` | | previous page; ignored at first |
| `PAGE:[<hologram>:]<page>` | 1-based | go to page if 1..size |
| `NONE` | - | no-op |

Defaults: omitted hologram name in `*_PAGE`/`PAGE` is filled with the clicked hologram.

Click handling pipeline [S:HologramManager.onClick, Hologram.onClick, nms DecentHologramsNmsPacketListener]:
1. Packet-level interact/attack on an entity id owned by a visible hologram.
2. Player cooldown `click-cooldown` ticks (per-player timestamp).
3. For each visible hologram: same world; player within 5 blocks in X and Z of the hologram location (anti entity-id exploit).
4. `Hologram.onClick`: use player's current page; entity id must belong to that page (line entity or clickable helper); fire cancellable `HologramClickEvent`; unless `DISABLE_ACTIONS`, run page actions for click type; on success set cooldown, return handled.
5. Clickable helper entities (invisible, ~1.8 apart, `(int)(pageHeight/2)+1` of them, at Y floor(loc.y - (downOrigin ? 0 : pageHeight)) + 0.5) are spawned per viewer only if the page has actions or a `HologramClickEvent` listener exists.

---------------------------------------------------------------------------------------------------

## 10. Pages and per-player state [S:Hologram, HologramPage]

- A hologram has >= 1 page; each page: lines, actions, flags. Page switching is **per player** (`viewerPages` UUID -> page index, default 0). Switching: `show(player, pageIndex)` hides old page lines and clickables, shows new. Empty pages (0 lines) are not shown.
- Quit: hide from player, remove show/hide state, forget page.
- Per-player visibility lists (API): `defaultVisibleState` (default true), `showPlayers`, `hidePlayers`. Show rules: not disabled, not in hidePlayers, and (defaultVisible or in showPlayers); then `canShow` (hologram `permission`) and in display range. Lines additionally check line `permission`.

## 11. Visibility, update and tick logic

| Mechanism | Rule | Source |
|---|---|---|
| Visibility tick | `HologramManager` ticks every **20 ticks**: for every hologram x online player: show if not visible and (permitted and in display range), hide if visible and not (permitted and in range); respects hide/show lists | HologramManager.updateVisibility |
| Join | async `updateVisibility(player)` | PlayerListener.onJoin |
| Quit | async cleanup, cooldown removal | |
| Teleport/respawn | only if `update-visibility-on-teleport`: `hideAll(player)` (visibility tick re-shows) | |
| World unload | all enabled holograms of that world: `disable(WORLD_UNLOAD)`; WorldLoad: load deferred files, `showAll`, `realignLines`, and `enable()` those disabled by WORLD_UNLOAD | WorldListener |
| Range | `isInRange`: same world and squared 3D distance <= range^2; any exception -> false | Hologram.isInRange |
| Hologram tick | 1-tick ticker: counter reaches `update-interval` -> `updateAll()` (resolve placeholders per viewer; send only changed lines) and reset; otherwise `updateAnimationsAll()` | Hologram.tick |
| Update range | only viewers within `update-range` get updates | Hologram.isInUpdateRange |
| Down origin | layout starts at `location` upward by page height; otherwise the first line is at the location and lines go down by each line's `height` | HologramPage.realignLines |
| Line position | `x = base.x + offsetX`, `y = base.y + offsetY(type) ...`, each line lowered by its `height`; `facing` rotates head/entity lines | |
| Persistence | `save()` after every command mutation (async), file per hologram; `temp` clones never saved; API `createHologram(..., persistent)` | |
| Temporary lines | `spawnTemporaryHologramLine(location, content, duration)` used by damage/healing displays; shown to all, destroyed after duration | HologramManager |
| Display (attribute) holograms | per Display: `shouldBeShown = settings.enabled && same world && dist^2 <= display-range^2`; re-render every `update-interval` ticks for placeholders | DisplayVisibilityService, DisplayUpdateScheduler |

## 12. Display holograms: attributes [S:plugin/src/main/resources/attribute-defaults.yml, S:display/attribute/*, W:configuration/attribute-defaults, W:guides/setting-attributes]

New displays copy `attribute-defaults.yml` entries with `enabled: true`; `reset-attribute` restores from the same file. `enabled: false` = unset (vanilla default).

| Attribute | Types | Value type | Default (enabled) | Constraints / command syntax |
|---|---|---|---|---|
| `billboard` | all | enum `CENTER|VERTICAL|HORIZONTAL|FIXED` | TEXT CENTER; ITEM/BLOCK FIXED | |
| `scale` | all | vector3f | 1,1,1 (on) | 1 value = uniform or 3 values; each > 0 and <= 100 |
| `translation` | all | vector3f | 0,0,0 (on) | exactly 3 values, each in (-8, 8] |
| `yaw` | all | float | off | -180..180 (overrides location yaw) |
| `pitch` | all | float | off | -90..90 |
| `brightness` | all | block-light, sky-light | off (15,15) | both 0..15 |
| `shadow-radius` | all | float | 0 (on) | 0..32 |
| `shadow-strength` | all | float | 1 (on) | >7 = black |
| `alignment` | TEXT | enum LEFT/CENTER/RIGHT | CENTER | |
| `background-color` | TEXT | colour | rgba 0,0,0,64 | `TRANSPARENT`, `DEFAULT` keywords |
| `line-width` | TEXT | int >= 1 | 300 | |
| `text-opacity` | TEXT | int 0..255 | 255 | |
| `see-through` | TEXT | bool | false | |
| `text-shadow` | TEXT | bool | false | |
| `glow-color` | ITEM, BLOCK | colour | off (255,128,255,255) | |
| `display-type` | ITEM | enum NONE, THIRD_PERSON_LEFT_HAND, THIRD_PERSON_RIGHT_HAND, FIRST_PERSON_LEFT_HAND, FIRST_PERSON_RIGHT_HAND, HEAD, GUI, GROUND, FIXED | NONE | |
| `enchanted` | ITEM | bool | false | glint |
| `leather-color` | ITEM | colour | off | |
| `skull-texture` | ITEM | string | off (`{player}`) | player name, Base64 value, placeholders, `HEADDATABASE_<id>` |

Colour argument formats (S:DecentColorCommandHelper): `RGB r g b`, `RGBA r g b a`, `HEX rrggbb`, `HEXA rrggbbaa`, `HSV h(0-360) s(0-100) v(0-100)`, `HSVA h s v a(0-255)`, `NAMED` (TRANSPARENT, DEFAULT, BLACK, DARK_BLUE, DARK_GREEN, DARK_AQUA, DARK_RED, DARK_PURPLE, GOLD, GRAY, DARK_GRAY, BLUE, GREEN, AQUA, RED, LIGHT_PURPLE, YELLOW, WHITE), or `CHROMA [period 1..200] [alpha 0..255] [saturation 0..100] [value 0..100]` (animated hue cycle). Display text lines use the same colour/animation/placeholder pipeline.

## 13. Features (toggleable)

| Feature | Trigger | Behaviour |
|---|---|---|
| `damage_display` | `EntityDamageEvent` (living, not armor stand); skip if finalDamage <= 0 unless `zero-damage`; players/mobs toggles | temp line at entity location +1 +`height` (randomised offset), `appearance` or `critical-appearance` (attacker is player and falling, not on ground/vehicle/blind/ladder/vine/slow-falling) with `{damage}`, lifetime `duration` |
| `healing_display` | `EntityRegainHealthEvent` | `{heal}`, same options without critical |

Feature state is saved by config `enabled` key; `/dh features enable|disable` toggles runtime state.

## 14. Compatibility, converters, integrations [W:features/compatability, W:installation]

PlaceholderAPI (soft), HeadDatabase (soft). Converters: CMI (`plugins/CMI/holograms.yml`; `ICON:x` -> `#ICON:x`; `!nextpage!` -> new page; names starting `#<`/`#>` skipped), FutureHolograms (`plugins/FutureHolograms/holograms.yml`), GHolo (`plugins/GHolo/data/h.data`; `ICON:`/`ENTITY:`; `[x]`,`[X]`,`[|]` -> unicode; `[#rrggbb text #rrggbb]` -> `<#rrggbb>text</#rrggbb>`), Holograms (`plugins/Holograms/holograms.yml`; `ITEM:` -> `#ICON:`), HolographicDisplays (`plugins/HolographicDisplays/database.yml`; `ICON:`; `{papi: x}` -> `%x%`; `{empty}` -> colour-code empty line). Update checker (Spigot/GitHub), Folia supported (`folia-supported: true`).

## 15. API (mirror targets) [W:api/*, S:api/DHAPI.java, event/*]

Events (all extend `DecentHologramsEvent`): `DecentHologramsReloadEvent` (on `/dh reload`), `HologramClickEvent` (cancellable; `getPlayer`, `getHologram`, `getHologramPage`, `getClickType` (LEFT/RIGHT + sneaking), `getEntityId`), `HologramEnableEvent`, `HologramDisableEvent` (disable cause: `NONE`, `API`, `WORLD_UNLOAD`, ...), `HologramRegisterEvent`, `HologramUnregisterEvent` (since 2.9.6).
DHAPI (0-based indices): `createHologram(name, loc[, persistent][, lines])` (duplicate name throws), `getHologram`, `getHologramPage(h, i)`, `getHologramLine(page, i)`, `addHologramLine`/`setHologramLine`/`setHologramLines`/`insertHologramLine`/`removeHologramLine` (String, Material or ItemStack overloads), `addHologramPage`/`insertHologramPage`/`removeHologramPage`, plus visibility API on `Hologram`: `setDefaultVisibleState`, `setShowPlayer/removeShowPlayer`, `setHidePlayer/removeHidePlayer`, `show(player, page)`, `hide(player)`, `update`, `delete`, `enable/disable(cause)`. [W:api/faq]

## 16. Performance behaviour

Visibility tick 1/s; updates only for holograms with placeholders/animations and only within update-range; per-line change detection (send only if text differs); animations run every tick; LRU colour cache; click cooldown; async execution of join/quit/world handling; display-range default 48 for classic (vanilla client render limits still apply), 256 for displays.

## 17. Messages (lang.yml) [S:api/Lang.java]

Default prefix `&8[&3DecentHolograms&8] &7`; keys grouped: general (`prefix`, `no_perm`, `only_player`, `reloaded`, `new_version_available`), `command.*` (`use_help`, `usage`, `unknown_sub_command`), `hologram.*` (does_not_exist, already_exists, invalid_name, created, cloned, deleted, updated, renamed, teleported, world_does_not_exist, moved, aligned, align_self, align_axis, down_origin_set, down_origin_does_not_exist, facing_set, flag_add, flag_remove, permission_set, permission_removed, display_range_set, update_range_set, update_interval_set, disabled, already_disabled, enabled, already_enabled), `page.*` (added, inserted, deleted, swapped, swap_self, swap_failed, does_not_exist, add_failed, insert_failed), `action.*` (click_type_does_not_exist, does_not_exist, added, removed, cleared, no_actions), `line.*` (added, add_failed, set, edit, edit_hover, inserted, insert_failed, removed, swapped, swap_self, swap_failed, aligned, align_self, align_axis, height_set, offsetx_set, offsetz_set, flag_added, flag_removed, does_not_exist, permission_set, permission_removed, facing_set), `feature.*`, `display.*` (does_not_exist, already_exists, invalid_type, invalid_name, created, deleted, moved, renamed, cloned, enabled, disabled, display_range_set, update_interval_set, facing.set/invalid_yaw/invalid_pitch, attribute.does_not_exist/invalid_value/set/reset/get/get_not_set/list.*, teleported, world_does_not_exist, list.no_displays, nearby.no_displays, wrong_type, invalid_block_type, missing_block_content, block_set, invalid_item_type, missing_item_content, item_set, text.line.*), `profiler.*`. Placeholder `{prefix}` and `%1$s` style args. Message text uses `&` colour codes.

## 18. Validation and error cases (summary)

Names `[a-zA-Z0-9_-]+`; ranges: display-range 1..64 (cmd), update-range 1..64, update-interval 1..1200, line height 0..2.5, offsets -2.5..2.5, facing -180..180 or cardinal, display range for displays 1..256; invalid integer -> `Page must be a valid integer.` style messages; console-only restrictions (needs `-l:`); duplicate names; page/line index out of range; page swap/line swap with itself; invalid action type; invalid flag; world gone; display wrong type; attribute errors (`display.attribute.invalid_value` with parse message).

## 19. Open points for the re-implementation

1. Wiki vs source permission naming (hologram vs holograms): register both.
2. RAINBOW tag form (colon or not): accept both.
3. Source default of display `display-range` is 256 but classic is 48: keep both.
4. `/dh profiler` and `/dh features help`: optional.
5. Classic armor-stand specifics (hidden stand, nametag, sitting entity) have no equivalent; section FEASIBILITY.md maps them to display entities.
6. The wiki states display holograms have no pages/actions; an improvement (not in original) would be to allow them.
