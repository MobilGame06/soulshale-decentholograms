# Web editor

The web editor is a browser page for editing holograms, in the spirit of the LuckPerms web editor.
You change holograms as drafts in the browser, look at a live preview, review a diff and apply
everything in one step. The protocol between page and plugin is in
[EDITOR-API.md](EDITOR-API.md).

## Opening the editor

Run `/dh editor` in the game or on the console. The plugin starts its small HTTP server (if it is not
running yet) and prints a clickable link like `http://host:8765/e/<64 hex characters>/`. Open it in a
browser on any machine that can reach the port.

* `/dh editor close` ends all of your sessions.
* A session ends after `editor.session-minutes` without requests (default 30). Then the page shows a
  "Session ended" screen: run `/dh editor` again. Drafts stay in the tab (see below).
* Settings (`config.yml`, `editor:`): `enabled`, `bind`, `port`, `public-url`, `session-minutes`,
  `max-sessions`, `allow-delete`.

## A tour of the page

**Top bar.** Plugin version, server name, connection state with the server revision, the number of
holograms with unsaved changes, undo and redo, theme toggle (dark is the default, the choice is
remembered), help, and **Review & Apply**.

**Sidebar.** All holograms grouped by world. Search matches names and the text of lines
(`/` focuses the search). Filter chips: enabled, disabled, permission, modified. Badges show
disabled, permission, page count, new, temporary and unsaved. Tick the boxes to enable, disable or
delete several at once. The `...` button or a right click opens the context menu: open, enable or
disable, rename, clone, teleport to it, export as YAML, delete. **New hologram** creates a draft,
the upload button imports DecentHolograms YAML.

**Overview card.** Name, world, enabled, down origin, x/y/z, facing (drag the compass dial, hold
Shift to snap to 15 degrees, or use the S/W/N/E buttons), permission node, display range, update
range, update interval and the flags with a help text. Ranges come from the server.

**Pages and lines.** Tabs for pages: add, duplicate, delete and reorder (drag a tab or use the page
menu). Each line has a drag handle (or Alt+Up and Alt+Down), a type button, duplicate, move, insert
and delete. The chevron opens the details: height, offsets, own facing, line permission and flags. A
line is text, an icon, a head, a small head or an entity; click the type button to convert it.

**Preview.** Shows the current page like in the game: colours, bold, italic, underline,
strikethrough, obfuscated text, gradients, rainbow, `&u`, and the built-in animations `colors`,
`wave`, `burn`, `typewriter` and `scroll` on a 50 ms tick with the same step arithmetic as the
plugin. Custom animation files are not known to the page and show their plain text. Line spacing is
proportional to the line heights, items, heads and entities are drawn as labelled placeholders,
and the origin marker moves with "down origin". Placeholders show sample values (`{player}` is
Steve, `{page}`, `{pages}`, a few common `%papi%` ones); switch **Raw** to see the text as stored.
Click a preview line to jump to its editor row. Below the preview a list shows what each click type
does on this page.

**Click actions.** Four columns (left, right, shift left, shift right). Every action has a type, an
argument and a help text. `SOUND` has name, volume and pitch, `TELEPORT` world and coordinates,
`PAGE` a page selector, `NEXT_PAGE`/`PREV_PAGE` an optional hologram, `MESSAGE`, `COMMAND` and
`CONSOLE` a text field with a placeholder button. Drag actions to reorder them or to move them to
another click type.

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
* Drafts are kept in the browser tab (session storage, per editor link). A reload keeps them, closing
  the tab drops them. Leaving the page with unsaved changes asks for confirmation.
* Fields are checked in the page (names, ranges from the server limits) and, after a short delay,
  by the server. Problems are listed at the top of the hologram and marked at the field.
* **Review & Apply** (Ctrl+S) lists every changed hologram with a diff: changed fields, added,
  removed and changed lines, changed actions, and the operations that will be sent (create, clone,
  rename, update, enable or disable, delete). Untick a hologram to leave it out. Apply sends one
  batch. Each change succeeds or fails on its own; failed ones stay as drafts with the error and the
  affected fields highlighted. A renamed and edited hologram is sent as a rename followed by an
  update.
* Another editor, a command or a reload can change a hologram while you edit. The page follows the
  server (long poll) and shows a toast. If you have a draft of that hologram it is flagged as a
  conflict: **See diff** (server version against yours), **Keep mine** (your version replaces theirs
  on the next apply) or **Reload theirs** (drop your draft). A hologram deleted by someone else can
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
| Esc | close menu, dialog or drawer |
| Alt+Up, Alt+Down | move the focused line |
| Ctrl+D | duplicate the focused line |
| F2 | rename the focused hologram in the list |

## Security notes

* The link is the credential: 32 random bytes in the path. Anyone with the link acts with your
  permissions until the session ends, so do not post it. Use `/dh editor close` when done.
* Every change is checked on the server against the permission nodes of the user who opened the
  session, when it is applied. The console may do everything. A player who went offline is denied.
  A `forbidden` result names the missing node.
* The server speaks plain HTTP. For access over the internet put it behind a reverse proxy with TLS
  and set `editor.public-url`; or bind it to `127.0.0.1` and use an SSH tunnel.
* The page makes no external requests; the server sends a strict Content-Security-Policy, no CORS
  headers, `no-store` and `no-referrer`. Requests are limited to 60 per minute per session.
* Set `editor.allow-delete: false` to forbid deleting from the editor.

## Troubleshooting

| Problem | What to do |
|---|---|
| "Session ended" | Run `/dh editor` again. It may have timed out or been closed |
| The link does not open | Check `editor.enabled`, the port and the firewall; set `editor.public-url` if the printed host is wrong |
| "Connection to the server lost" | The page retries with increasing delays and keeps your drafts; **Retry now** forces a try |
| A change fails with `invalid` | The field names are listed in the review; fix and apply again |
| `conflict` | Someone changed it. Use See diff, then Keep mine or Reload theirs |
| `forbidden` | The message names the missing permission node of your account |
| `limit` | A page, line, action or text length limit of the server was hit |
| Texts look different in the game | The preview is an approximation: fonts, spacing and the head and entity models are not rendered |
