# Commands

Root command `/dh`; aliases `/holo`, `/hologram`, `/holograms`, `/decentholograms`. All aliases
behave the same. Hologram names match `[a-zA-Z0-9_-]+`. This page is derived from the command
table in `src/commands/spec.rs` (and `displays.rs`, `features.rs`, `convert.rs`); where
[FEATURES.md](FEATURES.md) differs, the code is right and the difference is listed in
[Differences from FEATURES.md](#differences-from-featuresmd).

Contents: [Conventions](#conventions), [General](#general), [/dh hologram](#dh-hologram),
[/dh lines](#dh-lines), [/dh pages](#dh-pages), [/dh displays](#dh-displays),
[/dh features](#dh-features), [/dh profiler](#dh-profiler), [/dh convert](#dh-convert), [/dh editor](#dh-editor),
[Text formatting quick reference](#text-formatting-quick-reference), [Try it](#try-it).

## Conventions

* `<arg>` is required, `[arg]` is optional. Without a required argument the command answers with
  its usage line.
* **Permission.** A command runs when the sender has `dh.admin`, or the command's node, or a group
  node above it (`dh.command` for all, `dh.command.<group>` for a group); see
  [PERMISSIONS.md](PERMISSIONS.md). Node of a command: `dh.command.<name>` for general commands,
  `dh.command.holograms.<name>`, `dh.command.lines.<name>`, `dh.command.pages.<name>`,
  `dh.command.displays.<name>`, `dh.command.features.<name>`, `dh.command.profiler.<name>` for the
  groups (the `dh.command.hologram.*` spelling is accepted too). The node is the command name
  unless the table says otherwise. The console may run everything.
* **Group words.** `hologram` = `holograms`, `holo`, `h`; `lines` = `line`, `l`; `pages` = `page`,
  `p`; `displays` = `display`, `d`; `features` = `feature`, `f`; `profiler` has none.
  Sub command words and aliases ignore case.
* **Player only** commands answer "can only be executed by player" for the console. The console
  needs `-l:<world>:<x>:<y>:<z>` where a position is required (`create`, `clone`).
* **Shortcuts.** These hologram commands also work directly after `/dh`: `create`, `delete`,
  `clone`, `enable`, `disable`, `align`, `center`, `info`, `near`, `teleport`, `move`, `movehere`
  (`/dh create test Hi` is `/dh hologram create test Hi`). They use the hologram node.
* **Numbers.** `<page>` and `<line>` are 1-based. Coordinates accept `~` (keep the current value)
  and `~<offset>` (`~2`, `~-0.5`), up to 30,000,000 away from zero.
* **Facing** values: `NORTH`, `EAST`, `SOUTH`, `WEST` or a number from -180 to 180 (north = 180,
  east = -90, south = 0, west = 90).
* **Flags**: `DISABLE_UPDATING`, `DISABLE_PLACEHOLDERS`, `DISABLE_ANIMATIONS`, `DISABLE_ACTIONS`.
* **Click types**: `LEFT`, `RIGHT`, `SHIFT_LEFT`, `SHIFT_RIGHT`.
* **Content** (lines, pages, `create`) is the rest of the command line; several spaces in it are
  kept. Without content the default text `Blank Line` (`defaults.text`) is used. The token
  `<HAND>` is replaced by the item in your main hand (`#ICON: STONE` for an empty hand); after
  `#ICON:`, `#HEAD:` or `#SMALLHEAD:` only the item name is inserted. See the
  [text formatting reference](#text-formatting-quick-reference) for what content may contain.
* **Lists** show 15 entries per page. Players get a clickable pager; the page number is clamped
  into range for `/dh list` and `/dh hologram lines`.

## General

| Command | Aliases | Arguments | Node | Player only |
|---|---|---|---|---|
| `/dh` | | | `dh.default` | no |
| `/dh version` | `ver`, `about` | | `dh.command.version` (everyone) | no |
| `/dh help` | `?` | | `dh.command.help` | no |
| `/dh reload` | | | `dh.command.reload` | no |
| `/dh list [page]` | | `[page]` integer, default 1 | `dh.command.list` | no |
| `/dh convert <plugin> [file]` | | see [/dh convert](#dh-convert) | `dh.command.convert` | no |
| `/dh editor [close]` | | `close` ends your sessions | `dh.command.editor` | no |

* `/dh` alone, and any unknown word for a sender without `dh.admin`, shows the version line.
  Admins get "unknown sub command" plus the hint to use `/dh help`.
* `/dh help` lists only the commands the sender may use (general, with the group help hints).
  Each group has its own `help` (`/dh hologram help`, `lines help`, `pages help`, `displays help`,
  `features help`, `profiler help`).
* `/dh reload` re-reads `config.yml`, `lang.yml`, holograms, displays, animations and `heads.yml`.
  Result: `Successfully reloaded in 12 ms!`. Temporary holograms (`clone ... true`) are gone after it.
* `/dh list` prints `name | world, x, y, z` per hologram, disabled ones in red, and says
  "There are currently no holograms." when there are none. Example: `/dh list 2`.

## /dh hologram

Group word `hologram` (`holograms`, `holo`, `h`). Node prefix `dh.command.holograms`. `<hologram>`
is the name of an existing hologram. Every change is saved at once and shown to all viewers.

| Syntax | Aliases | Node suffix | Player only |
|---|---|---|---|
| `help` | `?` | `help` | no |
| `create <name> [-l:world:x:y:z] [--center] [content]` | `c`, `new` | `create` | no (console needs `-l:`) |
| `delete <hologram>` | `del`, `remove`, `rem` | `delete` | no |
| `clone <hologram> <name> [temp] [-l:world:x:y:z]` | `copy` | `clone` | no (console needs `-l:`) |
| `rename <hologram> <new_name>` | | `rename` | no |
| `enable <hologram>` | `on` | `enable` | no |
| `disable <hologram>` | `off` | `disable` | no |
| `info <hologram>` | | `info` | no |
| `lines <hologram> <page> [listPage]` | `line`, `l` | `lines` | no |
| `move <hologram> <x> <y> <z>` | `mv` | `move` | no |
| `movehere <hologram>` | `mvhr` | `movehere` | yes |
| `teleport <hologram>` | `tele`, `tp` | `teleport` | yes |
| `center <hologram>` | | `center` | no |
| `align <hologram> <axis> <otherHologram>` | | `align` | no |
| `near <range>` | | `near` | yes |
| `update <hologram>` | | `update` | no |
| `downorigin <hologram> <true\|false>` | `setdownorigin` | `downorigin` | no |
| `setfacing <hologram> <facing>` | `facing`, `setface`, `face` | `setfacing` | no |
| `setdisplayrange <hologram> <range>` | `displayrange` | `setdisplayrange` | no |
| `setupdaterange <hologram> <range>` | `updaterange` | `setupdaterange` | no |
| `setupdateinterval <hologram> <interval>` | `updateinterval` | `setupdateinterval` | no |
| `setpermission <hologram> [permission]` | `permission`, `setperm`, `perm` | `setpermission` | no |
| `addflag <hologram> <flag>` | | `addflag` | no |
| `removeflag <hologram> <flag>` | `remflag` | `removeflag` | no |

Details, examples and results:

* **create.** The first word is the name (invalid name or an existing hologram is refused). All
  later words are content, except `-l:<world>:<x>:<y>:<z>` (a location; the world must be loaded)
  and `--center` (snap X and Z to the block centre). Without `-l:` the hologram is placed at your
  position, at eye height (+1.62) because `holograms-eye-level-positioning` is `true` by default;
  set it to `false` to use your feet. It faces the way you look (rounded into -180..180). The
  content becomes the first line of page 1.
  `/dh create test Hello World` gives `Hologram has been created!` and a one-line hologram.
  `/dh hologram create lobby -l:world:100:65:-20 --center &aWelcome` places it at the centre of that block.
* **delete / rename / enable / disable.** `/dh hologram rename test shop` renames and moves the
  file. `enable` on an enabled hologram answers that it is already enabled (same for `disable`).
* **clone.** Copies lines, pages, actions and settings to your position (or `-l:`). `temp` must be
  `true` or `false` (`Value of temp must be true or false.` otherwise); `true` means the copy is
  not saved and is gone after a reload. `/dh hologram clone test test2 true`.
* **info.** Prints name, location, enabled, permission (if set), page count, facing, down origin,
  update interval, update range, display range and flags (if any).
* **lines.** Lists the lines of one page with their numbers (`/dh hologram lines test 1 2` = list
  page 2 of the lines of page 1). A click on a line suggests `/dh l set ...` with its content.
  `<page>` is required here.
* **move.** `/dh hologram move test ~ ~1 ~` raises it by one block; `/dh hologram move test 10 64 -5`.
  A bad number answers "... is not a valid number". Result: `Hologram has been moved!`.
* **movehere / center.** `movehere` moves it to your position (eye level, see `create`) in your world.
  `center` snaps X and Z to the block centre and keeps Y.
* **teleport.** Teleports you to the hologram, facing its facing angle.
* **align.** `<axis>` is `X`, `Y`, `Z`, `XZ` (also `ZX`), `FACE` or `FACING` (copies facing). The
  hologram takes that value from `<otherHologram>`; aligning with itself is refused.
  `/dh hologram align test2 XZ test`.
* **near.** `<range>` is an integer 1..1000. Lists the holograms in your world within that many
  blocks. `/dh near 20`.
* **update.** Hides and re-shows the hologram for everyone (a forced refresh).
* **downorigin.** `true` anchors the location at the bottom of the hologram, so the text grows
  upwards from it; `false` (the default) anchors at the top. Prints `Origin has been set to 'true'!`.
  `/dh hologram setdownorigin test true`.
* **setfacing.** Facing of the hologram (see Conventions). It only turns heads, small heads and
  entities, not text. `/dh hologram setfacing test SOUTH`.
* **setdisplayrange.** Integer 1..64: players farther away do not see it. `setupdaterange`: integer
  1..64, players farther away get no updates. `setupdateinterval`: integer 1..1200 ticks between
  placeholder updates. Out-of-range values answer with the allowed range.
* **setpermission.** Players need that node to see the hologram. Without a permission (or an empty
  one) the permission is removed. `/dh hologram setperm test shop.vip`.
* **addflag / removeflag.** Unknown flag: `Flag "x" wasn't found.`.
  `/dh hologram addflag test DISABLE_ANIMATIONS` makes animation tags stay as text.

## /dh lines

Group word `lines` (`line`, `l`). Node prefix `dh.command.lines`. Every command takes
`<hologram> <page>` first; `<page>` and `<line>` are 1-based and must exist (otherwise
"page/line does not exist").

| Syntax | Aliases | Node suffix | Player only |
|---|---|---|---|
| `help` | `?` | `help` | no |
| `add <hologram> <page> [content]` | `append` | `add` | no |
| `insert <hologram> <page> <line> [content]` | | `insert` | no |
| `set <hologram> <page> <line> <content>` | | `set` | no |
| `remove <hologram> <page> <line>` | `rm`, `rem`, `del`, `delete` | `remove` | no |
| `swap <hologram> <page> <line1> <line2>` | | `swap` | no |
| `edit <hologram> <page> <line>` | `e` | `edit` | yes |
| `info <hologram> <page> <line>` | | `info` | no |
| `height <hologram> <page> <line> <height>` | `setheight` | `height` | no |
| `offsetx <hologram> <page> <line> <offset>` | `xoffset`, `offx`, `xoff` | `offsetx` | no |
| `offsetz <hologram> <page> <line> <offset>` | `zoffset`, `offz`, `zoff` | `offsetz` | no |
| `setfacing <hologram> <page> <line> <facing>` | `facing`, `setface`, `face` | `setfacing` | no |
| `align <hologram> <page> <line1> <line2> <axis>` | | `align` | no |
| `setpermission <hologram> <page> <line> [permission]` | `permission`, `setperm`, `perm` | `setpermission` | no |
| `addflag <hologram> <page> <line> <flag>` | | `addflag` | no |
| `removeflag <hologram> <page> <line> <flag>` | | `removeflag` | no |

* **add** appends a line at the end of the page: `/dh lines add test 1 &aSecond line` gives
  `Line has been added!`. `insert` puts the line before `<line>`, the old line and all after move down.
  `set` replaces the content (the line height is reset only when the line type changes, for
  example text to `#ICON:`).
* **remove** removes the line; when it was the last line of a page and the hologram has more
  pages, that page is removed too (you also get `Page has been deleted!`).
* **swap** exchanges two different lines (`Cannot swap a line with itself!`).
* **edit** (player) sends a clickable message that fills the chat field with
  `/dh l set <hologram> <page> <line> <current content>`.
* **info** prints hologram, line number, world/x/y/z of the line, content, height, offsets.
* **height** is a decimal 0..2.5 (vertical space of the line; the default is 0.3 for text, 0.6 for
  icons, 0.75 for heads). **offsetx** and **offsetz** are decimals from -2.5 to 2.5.
  `/dh lines height test 1 1 0.5`.
* **setfacing** sets the facing of one line (no effect on text lines).
* **align** copies from `<line2>` to `<line1>`: `<axis>` is `X` (copy the X offset), `Z`, `XZ`
  (also `ZX`), `FACE` or `FACING` (copy facing). A line cannot be aligned with itself.
* **setpermission** / **addflag** / **removeflag** work like the hologram versions, per line.

## /dh pages

Group word `pages` (`page`, `p`). Node prefix `dh.command.pages`. A hologram always keeps at least
one page. Click actions belong to a page and a click type.

| Syntax | Aliases | Node suffix | Player only |
|---|---|---|---|
| `help` | `?` | `help` | no |
| `add <hologram> [content]` | `append` | `add` | no |
| `insert <hologram> <page> [content]` | | `insert` | no |
| `remove <hologram> <page>` | `rm`, `rem`, `del`, `delete` | `remove` | no |
| `swap <hologram> <page1> <page2>` | | `swap` | no |
| `switch <hologram> <page> [player]` | `go`, `view` | `switch` | no (console must give a player) |
| `actions <hologram> <page> <click_type> [listPage]` | | `actions` | no |
| `addaction <hologram> <page> <click_type> <action>` | | `addaction` | no |
| `removeaction <hologram> <page> <click_type> <index>` | `remaction` | `removeaction` | no |
| `clearactions <hologram> <page> <click_type>` | | `clearactions` | no |

* **add** appends a page whose first line is the content. `/dh pages add test Page two` gives
  `Page has been added!`. **insert** puts a new page at `<page>` (1 to page count + 1); later pages shift back.
* **remove** refuses to remove the last page. **swap** refuses the same page twice.
* **switch** shows a page to yourself. With `dh.admin` you may name another online player;
  without it the player argument is ignored and you switch your own view. The switch is per
  player and not saved. `/dh pages switch test 2`.
* **addaction** takes the rest of the line as the action string `TYPE:data`; the type ignores
  case. A bad string answers "action does not exist". Actions:

  | Action | Meaning |
  |---|---|
  | `MESSAGE:<text>` | message to the clicker |
  | `COMMAND:<command>` | the clicker runs it (a leading `/` runs a command) |
  | `CONSOLE:<command>` | the console runs it |
  | `CONNECT:<server>` | sends the clicker to a proxy server |
  | `TELEPORT:[world:]x:y:z[:yaw:pitch]` | teleports the clicker |
  | `SOUND:<name>[:<volume>[:<pitch>]]` | plays a sound (default 1 and 1) |
  | `PERMISSION:<node>` | stops the following actions unless the clicker has the node |
  | `NEXT_PAGE[:<hologram>]`, `PREV_PAGE[:<hologram>]` | next or previous page for the clicker |
  | `PAGE:[<hologram>:]<page>` | goes to a page (1-based) |
  | `NONE` | does nothing |

  `{player}` and `%placeholders%` work in `MESSAGE`, `COMMAND` and `CONSOLE`.
  `/dh pages addaction test 1 RIGHT NEXT_PAGE` gives `Action has been added.`.
* **actions** lists the actions of that click type (`There are no actions set on that click type.` when none).
  **removeaction** removes number `<index>` (1-based, as in the list); **clearactions** removes all
  of that click type.

## /dh displays

Group word `displays` (`display`, `d`). Node prefix `dh.command.displays`. Display holograms use
display entities (TEXT, ITEM, BLOCK). `<name>` is the name of an existing display (same name rules
as holograms). Text content may use `\n` for a line break in `create`.

| Syntax | Aliases | Node suffix | Player only |
|---|---|---|---|
| `help` | `?` | `help` | no |
| `create <type> <name> [content]` | `new`, `c` | `create` | yes |
| `delete <name>` | `del` | `delete` | no |
| `rename <name> <new>` | | `rename` | no |
| `clone <name> <new>` | | `clone` | yes |
| `enable <name>` / `disable <name>` | | `enable` / `disable` | no |
| `move <name> <x> <y> <z>` | `mv` | `move` | no |
| `movehere <name>` | `mvhr` | `movehere` | yes |
| `teleport <name>` | `tp`, `tele` | `teleport` | yes |
| `center <name>` | | `center` | no |
| `set-facing <name> <yaw> [pitch]` | `setfacing`, `facing`, `face` | `facing` | no |
| `display-range <name> <range>` | `displayrange` | `displayrange` | no |
| `update-interval <name> <ticks>` | `updateinterval` | `updateinterval` | no |
| `list [page]` | | `list` | yes |
| `nearby <range> [page]` | `near` | `nearby` | yes |
| `attribute <name> <attribute> [value...]` | | `attribute` | no |
| `reset-attribute <name> <attribute>` | `resetattribute` | `resetattribute` | no |
| `list-attributes <name>` | `listattributes` | `listattributes` | no |
| `set-block <name> <block>` | `setblock`, `block` | `setblock` | no |
| `set-item <name> <item>` | `setitem`, `item` | `setitem` | no |
| `addline <name> <text>` | `appendline` | `text.addline` | no |
| `insertline <name> <index> <text>` | | `text.insertline` | no |
| `removeline <name> <index>` | `remline` | `text.removeline` | no |
| `setline <name> <index> <text>` | | `text.setline` | no |
| `swap-lines <name> <line1> <line2>` | `swaplines` | `text.swaplines` | no |

* **create.** `<type>` is `TEXT`, `ITEM` or `BLOCK`. TEXT: content is the text (default
  `Default Line`). ITEM and BLOCK need content: an item or block id such as `minecraft:diamond`
  or `stone`. The display appears at your position (feet by default, eye level with
  `displays-eye-level-positioning: true`). `/dh displays create TEXT sign &6Hello\n&7World`.
* **clone** puts the copy at your feet and keeps the facing of the source.
* **set-facing** yaw -180..180, optional pitch -90..90 (default: keep the current pitch).
  **display-range** 1..256 (decimals allowed). **update-interval** 1..1200 ticks.
* **list** / **nearby** print `name | world, x, y, z`, 15 per page. `nearby <range>` uses blocks
  in your world, nearest first.
* **attribute** without a value shows the current value; with a value it sets it:
  `/dh displays attribute sign scale 2`. `reset-attribute` goes back to
  `attribute-defaults.yml`; `list-attributes` shows all attributes of the display type.
* **set-block** works on BLOCK displays and **set-item** on ITEM displays only (otherwise
  "wrong type"). The text line commands work on TEXT displays only; `index` is 1-based.

## /dh features

`/dh features` (`feature`, `f`), node prefix `dh.command.features`: `list`, `info <feature>`,
`enable <feature>` (`on`), `disable <feature>` (`off`), `reload <feature>`, `help` (`?`). Nodes
are the sub command names. Features: `damage_display`, `healing_display`. `enable` and `disable`
change the running state only; `config.yml` decides the state at start and on `reload`.
`reload` re-reads `config.yml`. Example: `/dh features enable damage_display`.

## /dh profiler

`/dh profiler help|start|stop|reset [timer]|stats [timer]` (node prefix `dh.command.profiler`) is
an internal timing tool for debugging performance. It records nothing until started. `stats` lists
all timers by total time (average, calls, P50/P95/P99 as histogram buckets); `stats <timer>` shows
one timer in detail. Timer names: `render.diff`, `render.platform`, `post_process.*`,
`feature.display`, `placeholder.resolve`.

## /dh editor

`/dh editor` (node `dh.command.editor`, default op) asks [Soul2Web](https://github.com/megapanelcloud/soul2web)
for a one-time link to the web editor: players get it in the chat, the console in the answer. Open
it in a browser; the page lists every hologram and saves your changes as one batch. Soul2Web
(0.2.1 or newer, on Soulshale beta.39 or newer) owns the login, the address and the port; by
default it listens on `127.0.0.1:7160` (see its SETUP.md for a reverse proxy).
`/dh editor close` tells you how to end your login: `/web disconnect soulshale-decentholograms`
(or `/web logout` for all your sessions).

* The link works once and logs you in with your account; Soul2Web needs `soul2web.use` and
  `dh.command.editor` for it. Do not share it before you use it.
* Every change is checked when it is applied, against the permissions you have **at that moment**,
  with the nodes of the equivalent commands: `dh.command.holograms.create` / `delete` / `rename` /
  `clone` / `enable` / `disable` for those operations, and for an update one node per kind of
  difference (`move`, `setfacing`, `setdisplayrange`, ..., `dh.command.lines.set` / `height` /
  `add` / `remove`, `dh.command.pages.add` / `addaction` ...). `dh.admin`, `dh.command` and group
  nodes grant as usual. The console may do everything. A player who went offline can change
  nothing.
* Answers: "the editor is switched off" (`editor.enabled: false`), or, without a fitting Soul2Web,
  that the editor needs it (the rest of the plugin works). Soul2Web tells a user without
  `soul2web.use` itself.
* Configuration: the `editor:` section, see [CONFIG.md](CONFIG.md). The HTTP interface is described
  in [EDITOR-API.md](EDITOR-API.md).

## /dh convert

`/dh convert <plugin> [file]` (node `dh.command.convert`) reads the data file of another hologram
plugin and creates holograms in `holograms/*.yml`. The other plugin does not have to be installed
or running.

| Plugin | Default file (under the server's `plugins` folder) | Support |
|---|---|---|
| `CMI` | `CMI/Saves/holograms.yml`, else `CMI/holograms.yml` | limited |
| `FutureHolograms` (`fh`) | `FutureHolograms/holograms.yml` | limited |
| `GHolo` (`gh`) | `GHolo/data/h.data` | full |
| `Holograms` | `Holograms/holograms.yml` | limited |
| `HolographicDisplays` (`hd`) | `HolographicDisplays/database.yml` | full |

* `[file]` is a path to a copy of the file. The file must have the original name
  (`holograms.yml`, `h.data`, `database.yml`) and be at most 16 MiB. A path with spaces works.
* The command prints `Converted N hologram(s) in X ms!` and the counters `successful`, `skipped`
  and `failed`. Skipped: a hologram of that name already exists (nothing is overwritten) or, for
  CMI, an auto-generated `#<`/`#>` page hologram. Failed: invalid location, invalid name or a
  missing section. Notes say which and why (at most 50 are printed).
* Converted holograms are enabled at once and saved. A world that is not loaded yet is accepted;
  the hologram waits for its world.

Rewrites:

| Source | Rewrite |
|---|---|
| CMI | `ICON:x` becomes `#ICON:x`; `!nextpage!` starts a new page (each page gets `PREV_PAGE` on left click and `NEXT_PAGE` on right click) |
| FutureHolograms | every page section with `lines` becomes a page (same page actions); `location`, `default`, `refresh`, `cooldown`, `refreshRate` are not pages |
| GHolo | `[x]`, `[X]` become a full block, `[\|]` a thin bar; `ICON:` and `ENTITY:` get a `#`; `[#rrggbb word #rrggbb]` becomes `<#rrggbb>word</#rrggbb>` |
| Holograms | `ITEM:x` becomes `#ICON:x` |
| HolographicDisplays | `ICON:x` becomes `#ICON:x`; `{papi: x}` becomes `%x%`; `{empty}` becomes an empty line; the 3.x `position` section is read |

Differences from the original: CMI pages are kept as written (the original loses all but the last
page), several `{papi: ..}` in one line are converted separately, and a world that does not exist
yet does not fail the hologram.

## Text formatting quick reference

Used in the content of lines, pages and `create`, and in display text. **Tags that wrap text need
their closing tag.** An opening `<RAINBOW:..>` or `<#ANIM:..>` without its closing tag is not
resolved: it stays in the line as literal text (the rest renders as plain text, usually white).
An unknown animation name also stays as written. Everything below is verified against
`src/text/color.rs` and `src/model/animation/`.

| Syntax | Result | Example |
|---|---|---|
| `&0`-`&f`, `&k` `&l` `&m` `&n` `&o`, `&r` | legacy colour, format and reset codes (`§` works too) | `&a&lGreen bold` |
| `{#rrggbb}`, `<#rrggbb>`, `&#rrggbb`, `#rrggbb` | one solid RGB colour for the text after it | `{#ff8800}Orange` |
| `<#rrggbb>text</#rrggbb>` | gradient from the first to the second colour over `text` (`{#..}text{/#..}` also works) | `<#ff0000>Hello</#0000ff>` |
| `<RAINBOW:3>text</RAINBOW>` | rainbow over `text`; the number is a hue offset 0..999 degrees; `<RAINBOW3>` and `<RAINBOW>` (offset 0) also work, any case | `<RAINBOW:3>Regenbogen</RAINBOW>` |
| `&u` | animated rainbow from the code up to the next colour or reset code | `&uMoving rainbow` |
| `<#ANIM:colors>text</#ANIM>` | colour cycles through the default list; `colors:&c,&e,&a` gives your own list (alias `colours`) | `<#ANIM:colors>Hello</#ANIM>` |
| `<#ANIM:wave:&f,&b>text</#ANIM>` | primary colour with a window in the second colour sweeping over the text | `<#ANIM:wave:&f,&b>Wave</#ANIM>` |
| `<#ANIM:burn:&c,&e>text</#ANIM>` | text changes colour from left to right | `<#ANIM:burn:&c,&e>Burn</#ANIM>` |
| `<#ANIM:typewriter>text</#ANIM>`, `<#ANIM:scroll>text</#ANIM>` | one character per step, or a scrolling window | `<#ANIM:typewriter>Typing</#ANIM>` |
| `<#ANIM:name>` with a custom file | `animations/<name>.yml`, `{text}` is replaced by the body | |
| `#ICON: <item>` | spinning item; `[(<head>)] [{nbt}]` may follow | `#ICON: DIAMOND_SWORD` |
| `#HEAD: <item>`, `#SMALLHEAD: <item>` | item or block (also a player head) on a head, normal or small | `#HEAD: PLAYER_HEAD (Notch)` |
| `#ENTITY: <entity>` | a mob without AI | `#ENTITY: ZOMBIE` |
| `{player}`, `{page}`, `{pages}` | viewer name, page number, page count (per viewer) | `Welcome {player}!` |
| `%identifier_param%` | PlaceholderAPI style placeholder, per viewer | `%player_name%` |
| `%dh_count%` etc. | built-in placeholders, see [PLACEHOLDERS.md](PLACEHOLDERS.md) | `%dh_count%` |

Notes:

* Animation tag rules: `<#ANIM:name[:arg1,arg2]>body</#ANIM>`. The arguments are one run without
  spaces (separate them with commas only); the body may contain spaces. `{#ANIM:..}`/`{/#ANIM}`
  braces also work, and tags nest. Lines with `DISABLE_ANIMATIONS` keep the tag as text.
* `#ICON:`, `#HEAD:`, `#SMALLHEAD:` and `#ENTITY:` must start the line (the prefix is case-insensitive); they
  cannot be mixed with text in the same line.
* The default animation colours are `&c &6 &e &a &b &d`; `wave` without arguments uses `&7` and `&f`.
* `[x]` and the other `custom-replacements` of `config.yml` are replaced before the colour pass.

## Try it

Copy and paste as a player with `dh.admin`, standing where you can see the result. The hologram
appears at eye height in front of you.

```
/dh create test Hello World
/dh lines add test 1 &aGreen &lbold
/dh lines add test 1 <RAINBOW:3>Regenbogen</RAINBOW>
/dh lines add test 1 <#ff0000>Gradient</#0000ff>
/dh lines add test 1 <#ANIM:wave:&f,&b>Welle</#ANIM>
/dh lines add test 1 <#ANIM:colors>Colours</#ANIM>
/dh lines add test 1 &uMoving rainbow
/dh lines add test 1 #ICON: DIAMOND_SWORD
/dh lines set test 1 1 &6&lWelcome {player}!
/dh lines info test 1 2
/dh pages add test &ePage two
/dh pages addaction test 1 RIGHT NEXT_PAGE
/dh pages addaction test 2 RIGHT PREV_PAGE
/dh pages addaction test 1 LEFT MESSAGE:&aHello {player}!
/dh hologram setdownorigin test true
/dh hologram move test ~ ~1 ~
/dh info test
/dh delete test
```

Right click the hologram to go to page two and back; left click prints the message. The last
command removes the test hologram.

## Differences from FEATURES.md

Found while writing this page; the code is right.

* Extra aliases in the code: `hologram lines` (`line`, `l`), `downorigin` (`setdownorigin`),
  `setdisplayrange` (`displayrange`), `setupdaterange` (`updaterange`), `removeflag` (`remflag`),
  lines `remove` (`rm`), lines `setfacing` (`setface`).
* `align` (hologram and lines) also accepts `FACE` as a synonym of `FACING` and `ZX` for `XZ`.
* `/dh displays create` and `/dh displays clone` are player only (the table of FEATURES.md does not say so).
* `displays display-range` accepts decimals between 1 and 256.
* In `/dh pages switch` the `[player]` argument only counts for senders with `dh.admin`; others
  always switch their own view.
* `<RAINBOW:n>` and `<RAINBOWn>` forms: the code accepts the wiki spelling `<RAINBOW:3>` and the
  source spelling `<RAINBOW3>`; both need `</RAINBOW>`. `<RAINBOW>` alone means offset 0.
* `holograms-eye-level-positioning` is `true` by default in this plugin (the original: `false`);
  `/dh create`, `clone` and `movehere` therefore use eye height unless it is set to `false`.
