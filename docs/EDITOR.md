# Web editor

The web editor is a browser page for editing holograms, in the spirit of the LuckPerms web editor.
You change holograms as drafts in the browser, look at a live preview, review a diff and apply
everything in one step. The protocol between page and plugin is in
[EDITOR-API.md](EDITOR-API.md).

## Requirements and opening the editor

The editor is a page of [Soul2Web](https://github.com/megapanelcloud/soul2web) (0.2.1 or newer),
the web interface that Soulshale plugins share. Put Soul2Web into `plugins/` next to this plugin.
It needs Soulshale 0.1.0-beta.39 or newer, as this plugin does. Without Soul2Web the editor is off:
the log says so once after the start, `/dh editor` tells you that it needs Soul2Web, and everything
else of the plugin works as before.

Run `/dh editor` in the game or on the console. Soul2Web sends you a link that works once and logs
you in with your account (players get it in the chat, the console in the answer). Open it in a
browser. By default Soul2Web listens on `127.0.0.1:7160`, so only the server's own machine can
open it; for other machines put a reverse proxy with HTTPS in front
([Soul2Web's SETUP.md](https://github.com/megapanelcloud/soul2web/blob/main/docs/SETUP.md)).
`/web` (operators) gives a login link to Soul2Web's overview, where the editor is listed too.

* You need `dh.command.editor` and Soul2Web's `soul2web.use` (both are for operators by default).
* `/dh editor close` tells you how to end the login: `/web disconnect soulshale-decentholograms`
  ends your editor, `/web logout` all your sessions. The login also ends after Soul2Web's
  `login.session-hours` without use. Then the page shows a "Session ended" screen: run
  `/dh editor` again. Drafts stay in the tab (see below).
* Settings (`config.yml`, `editor:`): `enabled`, `allow-delete` and the asset keys. The address,
  port and limits are Soul2Web's. The old keys `bind`, `port`, `public-url`, `session-minutes` and
  `max-sessions` are ignored with a warning.

## A tour of the page

**Top bar.** Plugin version, server name, connection state with the server revision, the number of
holograms with unsaved changes, undo and redo, appearance, help, and **Review & Apply**. The bar is
translucent, so the content scrolls softly beneath it. On narrow windows (under about 860 px) the list
of holograms moves into a slide-over panel that opens with the menu button at the left of the bar.

**Appearance.** The editor follows your device: light or dark mode, reduced motion, reduced
transparency and higher contrast. The appearance button offers **Auto** (follow the device, the
default), **Light** and **Dark**. The choice is remembered in the browser (`localStorage`).

**Sidebar.** All holograms grouped by world. Search matches names and the text of lines
(`/` focuses the search). Filter chips: enabled, disabled, permission, modified (the row of chips
scrolls sideways when the sidebar is narrow). Badges show disabled, permission, page count, new,
temporary and unsaved. Tick the circles to enable, disable or delete several at once. The `...`
button, a right click or the menu key opens the context menu: open, enable or disable, rename, clone,
teleport to it, export as YAML, delete. **New hologram** creates a draft, the upload button imports
DecentHolograms YAML. The rows keep their DOM nodes when the list refreshes, and the list never
redraws between a press and its click, so a click always lands.

**Overview card.** Grouped lists like the Settings app: name, world, the switches for enabled and
down origin, x/y/z, facing (drag the compass dial, hold Shift to snap to 15 degrees, or use the
S/W/N/E segmented control), permission, display range, update range, update interval and the flags
with a help text. The small `i` buttons next to a label explain the field. Ranges come from the
server.

**Pages and lines.** Tabs for pages: add, duplicate, delete and reorder (drag a tab with the mouse, or
use the page menu). Each line has a drag handle, a type button, a plus button (insert a line below)
and a more menu (duplicate, move up, move down, delete). Dragging works with a mouse, a pen and a
finger: press the handle and move; the list scrolls when you reach the top or bottom edge, Esc
cancels. With the keyboard use Alt+Up and Alt+Down on the handle or in the line. The chevron opens
the details: height, offsets, own facing, line permission and flags. A line is text, an icon, a head,
a small head or an entity; click the type button to convert it.

**Preview.** Shows the current page like in the game: colours, bold, italic, underline,
strikethrough, obfuscated text, gradients, rainbow, `&u`, and the built-in animations `colors`,
`wave`, `burn`, `typewriter` and `scroll` on a 50 ms tick with the same step arithmetic as the
plugin. Custom animation files are not known to the page and show their plain text. Line spacing is
proportional to the line heights and the origin marker moves with "down origin". With the Minecraft
assets (see below) the text uses the real bitmap font with the game's formatting (colours, bold,
italic, underline, strikethrough, obfuscated, shadow) and the text display background, drawn at an
integer scale; `#ICON` lines show the item like a dropped item (spinning and bobbing, enchanted
glint), `#HEAD` and `#SMALLHEAD` show the item as worn on a head (helmets as armor, skulls, player heads
with the skin of a name or a Base64 texture), and `#ENTITY` lines show the mob model. Click such a
line to open a larger view that you can rotate (drag or arrow keys), zoom (wheel or plus and minus) and
switch between "In the world", "Inventory" and "On a head". Without the assets, items, heads and
mobs are drawn as labelled placeholders and the text uses a monospace font. Placeholders show sample values (`{player}` is
Steve, `{page}`, `{pages}`, a few common `%papi%` ones); the **Rendered / Raw** segmented control
shows the text as stored. Animated previews have a pause button; with "reduce motion" set on the
device the preview starts paused.
Click a preview line to jump to its editor row. Below the preview a list shows what each click type
does on this page.

**Minecraft assets.** The chip in the top bar shows the state of the assets: ready, downloading with
a percentage, off, or an error with the message. When they are missing the bar shows a
**Download Minecraft assets** button; the plugin then downloads the client jar of the server's
Minecraft version from Mojang, verifies it and keeps it in `plugins/soulshale-decentholograms/cache/`
(or uses `editor.client-jar`, a jar you placed by hand). The page only receives textures, models and
fonts for drawing the preview. The files are Mojang's property: the plugin and this repository do not
contain or redistribute them, they are fetched from Mojang's servers on your server, subject to the
Minecraft EULA, and they are never sent anywhere else. `editor.assets: false` turns the feature off
and the editor keeps its placeholders. With assets, the **Browse** buttons of item, head and entity
lines open a searchable grid with real icons and mob pictures (the plain text field and its list stay
available).

**Click actions.** Four columns (left, right, shift left, shift right). Every action has a type, an
argument and a help text. `SOUND` has name, volume and pitch, `TELEPORT` world and coordinates,
`PAGE` a page selector, `NEXT_PAGE`/`PREV_PAGE` an optional hologram, `MESSAGE`, `COMMAND` and
`CONSOLE` a text field with a placeholder button. Drag actions by their handle to reorder them or to move them to
another click type (or press Alt+Up and Alt+Down on the handle to reorder within a click type).

## Formatting helpers

Focus a text line to see its toolbar. With selected text the helpers wrap the selection.

| Button | Writes |
|---|---|
| Colour | `&0` to `&f` with names. With a selection: the code before it and `&r` after it |
| Hex | `<#rrggbb>` |
| B, I, U, S, ?k | `&l`, `&o`, `&n`, `&m`, `&k` (Ctrl+B, Ctrl+I, Ctrl+U for the first three) |
| `&r` | reset |
| Gradient | `<#rrggbb>text</#rrggbb>`. With three or more stops the text is split into segments |
| Rainbow | `<RAINBOW:n>text</RAINBOW>` with a hue offset `n` (0 to 360) |
| Animation | `<#ANIM:name:args>text</#ANIM>` from the server's animation list, with a live preview |
| Replacements | tokens such as `[x]` from `custom-replacements` |
| Placeholders | `{player}`, `{page}`, `{pages}` and any `%papi_placeholder%` |

Item lines (`#ICON:`, `#HEAD:`, `#SMALLHEAD:`) have a material field with suggestions, an
"enchanted glint" switch, a head texture field (player name, `{player}`, Base64, `HEADDATABASE_<id>`)
and an NBT field. Entity lines use a list of the entity types of the server.

## Drafts, undo and applying

* Every change is a draft in the browser. Changed fields get an orange mark, changed holograms a
  dot in the sidebar. Nothing reaches the server before you apply.
* Undo and redo with Ctrl+Z and Ctrl+Y (at least 100 steps). Typing is merged into one step.
* Drafts are kept in the browser tab (session storage). A reload keeps them, closing
  the tab drops them. Leaving the page with unsaved changes asks for confirmation.
* Fields are checked in the page (names, ranges from the server limits) and, after a short delay,
  by the server. Problems are listed at the top of the hologram and marked at the field.
* **Review & Apply** (Ctrl+S) opens a sheet that lists every changed hologram with a diff: changed
  fields, added, removed and changed lines, lines that only moved (shown as "moved", not as a removal
  plus an addition), changed actions, and the operations that will be sent (create, clone,
  rename, update, enable or disable, delete). Untick a hologram to leave it out. Apply sends one
  batch. Each change succeeds or fails on its own; failed ones stay as drafts with the error and the
  affected fields highlighted. A renamed and edited hologram is sent as a rename followed by an
  update.
* Another editor, a command or a reload can change a hologram while you edit. The page follows the
  server (long poll) and shows a toast. If you have a draft of that hologram it is flagged as a
  conflict: **See diff** (server version against yours), **Keep mine** (your version replaces theirs
  on the next apply) or **Use theirs** (drop your draft). A hologram deleted by someone else can
  be re-created from your version.
* Temporary holograms (not saved to a file) are marked and cannot be renamed.

## Import and export

Export writes a hologram as DecentHolograms YAML (`holograms/<name>.yml`) that you can copy.
Import takes such a text and a name and creates a draft. Only the current file format with
`pages:` is read; keys the page does not know are ignored.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | undo, redo |
| Ctrl+S | open Review & Apply (Ctrl+Enter applies inside it) |
| `/` | focus the search |
| `?` | shortcut help |
| Esc | close a menu, popover, dialog or the review sheet, or cancel a drag |
| Alt+Up, Alt+Down | move the focused line or action |
| Ctrl+D | duplicate the focused line |
| Up, Down, Enter | move through the hologram list and open the focused hologram |
| Space | tick the focused hologram in the list (bulk actions) |
| Menu key, Shift+F10 | context menu of the focused hologram |
| F2 | rename the focused hologram in the list |
| Left, Right, Home, End | switch pages when a page tab has focus |

## Accessibility

* Native controls and visible keyboard focus everywhere (a 3 px focus ring in the accent colour).
  Sheets and dialogs are modal, trap Tab, close with Esc and give focus back to what opened them. The
  page behind them is made inert.
* Page tabs follow the tabs pattern (roving tab stop, arrow keys). The hologram list is a list with
  `aria-current` on the open hologram. Switches use `role="switch"`, toggle buttons use
  `aria-pressed`, the facing dial is a slider. Toasts are announced politely (errors assertively).
* Colours are the Apple system colours for light and dark. Text contrast is at least 4.5:1 in both
  appearances; dark mode uses the `#1c1c1e` and `#2c2c2e` steps, never pure black.
* Sizes are in `rem`, so the browser's text size setting scales the whole page. On touch screens
  (`pointer: coarse`) all controls are at least 44 px high.
* `prefers-reduced-motion` turns transitions and animations off (the preview animation stays, with a
  pause button; it starts paused), `prefers-reduced-transparency` replaces the blurred bars and
  sheets with solid colours, `prefers-contrast: more` strengthens separators and outlines, and
  `forced-colors` (Windows high contrast) falls back to system colours and visible borders. Safe-area
  insets are respected on devices with a notch.

## Security notes

* The login is Soul2Web's: a one-time link, a session cookie that scripts cannot read, checked with
  every request. Anyone who gets your link before you use it acts with your permissions until the
  login ends, so do not post it. Use `/web disconnect soulshale-decentholograms` when done.
* Every change is checked on the server against the permission nodes of the logged-in user, when it
  is applied. The console may do everything. A player who went offline is denied.
  A `forbidden` result names the missing node.
* Soul2Web speaks plain HTTP on its own port. For access over the internet put it behind a reverse
  proxy with TLS (see its SETUP.md); without HTTPS everybody on the way can read the login.
* The page makes no external requests; Soul2Web sends a strict Content-Security-Policy and
  `nosniff`, and the editor's routes take JSON only.
* Set `editor.allow-delete: false` to forbid deleting from the editor.

## Troubleshooting

| Problem | What to do |
|---|---|
| "Session ended" | Run `/dh editor` again. The login may have expired, been disconnected or ended with `/web logout` |
| `/dh editor` says it needs Soul2Web | Put Soul2Web 0.2.1 or newer into `plugins/` and restart. The log has a line about it after the start |
| The link does not open | Check `editor.enabled`, Soul2Web's `web.bind` and `web.port` (default `127.0.0.1:7160`, the server's machine only), its `web.public-url` behind a proxy, and the firewall |
| "Cannot reach the server" | The page retries with increasing delays and keeps your drafts; **Try now** forces a try |
| A change fails with `invalid` | The field names are listed in the review; fix and apply again |
| `conflict` | Someone changed it. Use See diff, then Keep mine or Use theirs |
| `forbidden` | The message names the missing permission node of your account |
| `limit` | A page, line, action or text length limit of the server was hit |
| Texts look different in the game | Without the Minecraft assets the preview is an approximation (monospace font, placeholder icons). Download the assets from the top bar for the real font and models. Resource packs, per-player skins and custom model data are not applied |
| Assets stay "missing" or show an error | The server needs outbound HTTPS to `piston-meta.mojang.com` and `piston-data.mojang.com`; or place the client jar by hand and set `editor.client-jar`. Downloads are retried after ten minutes |
| An item or mob shows a placeholder | The preview has no model for it (new mobs, some special blocks such as the dragon head details or banners with patterns are simplified) |
