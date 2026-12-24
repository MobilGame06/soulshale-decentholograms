# Web editor: design and HTTP contract

`/dh editor` opens a browser editor for holograms, like the LuckPerms editor does for permissions.
The plugin starts a small HTTP server on demand, creates a session with a random token and prints a
clickable link. The editor is a static page of three files (no external requests, works offline) that talks
JSON to the plugin. Changes are applied in one batch, checked by the same code as the commands.

## Session and security

* `/dh editor` (node `dh.command.editor`, console too) creates a session and prints
  `http://<host>:<port>/e/<token>/`. The token is 32 random bytes, hex encoded (64 chars).
* A session belongs to the sender (name, or `console`). Every change is checked against the
  permissions of that sender at apply time (the same nodes as the commands). Console may do all.
* Sessions expire after `editor.session-minutes` (default 30) of inactivity; `/dh editor close`
  closes all of the sender's sessions; reload keeps sessions. At most `editor.max-sessions` (8).
* The server starts with the first session and stops when the last one has ended.
* No cookies. The token is part of the path; all API calls are under `/e/<token>/api/`. Unknown or
  expired token: `404` with an empty body (do not reveal whether a token ever existed). Compare tokens
  in constant time. Check `Host` header is present; no CORS headers (same origin only).
* Limits: request line and headers 16 KiB, body 2 MiB, 16 connections at once, 10 s read timeout,
  60 API requests per minute per session (asset routes: a separate limit of 600 per minute),
  apply batch at most 500 changes.
* Config (`config.yml`, `editor:` section): `enabled: true`, `bind: "0.0.0.0"`, `port: 8765`,
  `public-url: ""` (e.g. `https://holo.example.org`; empty = `http://<bind address, or localhost for 0.0.0.0>:<port>`),
  `session-minutes: 30`, `max-sessions: 8`, `allow-delete: true`, and for the preview assets
  `assets: true`, `client-jar: ""`, `assets-cache: "cache"` (see "Asset endpoints").
* HTTP/1.1 only, `Connection: close`, `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`,
  `Content-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:`,
  `Referrer-Policy: no-referrer`.

## Endpoints (all JSON, UTF-8)

`GET  /e/<token>/` -> the editor page (`text/html`); `GET /e/<token>/app.css` (`text/css`) and
`GET /e/<token>/app.js` (`text/javascript`) are the page's style and script (see "Editor page").

`GET  /e/<token>/api/state` -> full state:

```json
{
  "protocol": 1,
  "plugin": {"version": "1.0.1"},
  "server": {"name": "Lobby", "minecraft": "26.4.1", "worlds": ["world", "world_nether"]},
  "user": {"name": "Steve", "console": false, "can": {"create": true, "edit": true, "delete": true,
           "rename": true, "clone": true, "convert": false}},
  "revision": 17,
  "limits": {"maxName": 128, "coordinate": 30000000, "displayRange": [1, 64], "updateRange": [1, 64],
             "updateInterval": [1, 1200], "lineHeight": [0, 2.5], "lineOffset": [-2.5, 2.5],
             "clickCooldown": [1, 300], "maxPages": 100, "maxLines": 200, "maxActions": 64,
             "maxContent": 4096, "maxChanges": 500},
  "defaults": {"displayRange": 48, "updateRange": 48, "updateInterval": 20, "downOrigin": false,
               "text": "Blank Line", "height": {"text": 0.3, "icon": 0.6, "head": 0.75, "smallhead": 0.6}},
  "catalog": {
    "clickTypes": ["LEFT", "RIGHT", "SHIFT_LEFT", "SHIFT_RIGHT"],
    "actions": [{"type": "MESSAGE", "arg": "text", "help": "Send a message to the player."}, ...],
    "flags": [{"name": "DISABLE_ANIMATIONS", "help": "..."}, ...],
    "animations": [{"name": "wave", "args": "<color1>,<color2>", "builtin": true}, ...],
    "replacements": {"[x]": "█", "[p]": "•"},
    "placeholders": ["player", "page", "pages"],
    "entityTypes": ["ZOMBIE", "..."]
  },
  "holograms": [ <Hologram>, ... ]
}
```

`<Hologram>` (classic hologram; exact copy of what is in `holograms/<name>.yml`, plus `revision`):

```json
{
  "name": "shop",
  "revision": 3,
  "enabled": true,
  "location": {"world": "world", "x": 10.5, "y": 64.0, "z": -3.25},
  "facing": 0.0,
  "downOrigin": false,
  "displayRange": 48,
  "updateRange": 48,
  "updateInterval": 20,
  "permission": "",
  "flags": ["DISABLE_ACTIONS"],
  "pages": [
    {
      "lines": [
        {"content": "&aWelcome", "height": 0.3, "offsetX": 0.0, "offsetZ": 0.0,
         "permission": "", "flags": []}
      ],
      "actions": {"LEFT": [{"type": "NEXT_PAGE", "arg": ""}], "RIGHT": []}
    }
  ]
}
```

Line `content` is stored text (`&a`, `<#rrggbb>`, `<RAINBOW:3>..</RAINBOW>`, `<#ANIM:wave>..</#ANIM>`,
`#ICON: DIAMOND_SWORD`, `#HEAD: ...`, `#SMALLHEAD: ...`, `#ENTITY: ZOMBIE`, placeholders).
A line has `"facing": <degrees>` only when it has its own facing (send it back unchanged to keep it).
`actions` has the four click types (all four keys are always sent); every action is
`{"type","arg"}` (`type` one of the catalog, upper case; `arg` is the text after `TYPE:` in the file;
the server writes it back in the normalised form of the file, e.g. `SOUND:x:1:1` becomes `SOUND:x`).
A hologram that is not saved (`clone ... temp`) has `"temporary": true`; it stays temporary on update.
Keys of the file that this contract does not name are not sent; they stay in the file on every save.
Missing optional fields of an incoming hologram take the configured defaults; `location` and `pages`
are required, and a `name` inside the hologram must equal the name of the change.

`GET  /e/<token>/api/poll?since=<revision>` -> long poll (up to 25 s). Returns `{"revision": n,
"changed": ["name", ...], "removed": ["name", ...]}` as soon as the revision is greater than `since`,
else the same body unchanged after the timeout. The editor then reloads the named holograms with
`GET /e/<token>/api/hologram/<name>`. Changes made by commands, a reload or other editors count
too. If `since` is greater than the current revision (the plugin restarted), the answer comes at
once with `"reset": true` and the editor must load `api/state` again.

`GET  /e/<token>/api/hologram/<name>` -> `<Hologram>`, `404` if missing.

`POST /e/<token>/api/apply` with

```json
{"baseRevision": 17, "changes": [
  {"op": "create", "hologram": <Hologram>},
  {"op": "update", "name": "shop", "baseRevision": 3, "hologram": <Hologram>},
  {"op": "rename", "name": "shop", "newName": "store"},
  {"op": "clone",  "name": "shop", "newName": "shop2"},
  {"op": "delete", "name": "shop", "baseRevision": 3},
  {"op": "setEnabled", "name": "shop", "enabled": false}
]}
```

answers `200`:

```json
{"revision": 19, "results": [
  {"ok": true, "name": "shop", "revision": 4},
  {"ok": false, "name": "store", "error": "conflict", "message": "Changed by Alex since you loaded it."}
]}
```

`revision` of a result is the new revision of the hologram (for `delete` its last one). `clone`
keeps the location of the source; `create` and `clone` make persistent, enabled holograms.
`baseRevision` of a change is optional (without it nothing is compared).

Each change is checked and applied on its own (a failing one does not stop the others), in order, on
the server thread. Error codes: `invalid` (field errors in `fields`: `{"path":"pages[0].lines[2].height",
"message":"..."}`), `conflict` (the stored `revision` differs from `baseRevision`), `exists`,
`missing`, `forbidden` (the sender lacks the node, or `editor.allow-delete` is false for a delete),
`limit` (only size limits were hit: pages, lines, actions, content length). `update` replaces the
whole hologram; it keeps unknown keys of the file the same way saves do. `fields` paths are relative
to the hologram (`pages[0].lines[2].height`, `location.world`, `flags[1]`,
`pages[0].actions.LEFT[0].arg`), or the key of the change itself (`newName`, `op`, `baseRevision`).
Names follow the commands: letters, digits, `_` and `-`, at most 128, not a Windows device name,
and no other hologram may have the same name ignoring case. Ranges are the ones of the commands
and the file loader (see `limits`). The permission of an `update` is the set of command nodes for
the kinds of difference between the stored and the new hologram (location: `move`, facing:
`setfacing`, line text: `lines.set`, ...); the first missing node is named in the message. The
nodes are checked when the change is applied, for the player named by the session; a player who is
offline is denied, the console may do everything.
A request with more than 500 changes is refused whole with `400 bad_request`.

`POST /e/<token>/api/validate` with `{"hologram": <Hologram>}` -> `{"ok": true}` or
`{"ok": false, "fields": [...]}`. Same checks as apply, nothing is changed.

`POST /e/<token>/api/teleport` with `{"name": "shop"}` -> teleports the session owner to the
hologram (needs `dh.command.hologram.teleport`, player only) -> `{"ok": true}` or an error.

`POST /e/<token>/api/close` -> ends the session.

Errors outside `apply`: `400 {"error":"bad_request","message":"..."}` (also a body that is not
valid UTF-8 JSON, a `POST` without `Content-Length` or without `Content-Type: application/json`),
`404` empty (unknown or expired token, unknown path), `405` wrong method, `408` slow request, `413`
body over 2 MiB, `429 {"error":"rate_limited"}` with `Retry-After`, `431` head over 16 KiB, `503`
when 16 connections are open, `505` for other HTTP versions, `500 {"error":"internal"}` (no
details; also when the server thread does not answer within 10 s). `teleport` answers `200` with
`{"ok":false,"error":"forbidden|missing|invalid","message":...}` for its own failures.

## Asset endpoints (Minecraft client assets for the preview)

The assets come from the Minecraft client jar, which the plugin downloads from Mojang (not
distributed with the plugin, subject to the Minecraft EULA) or takes from `editor.client-jar`. All
routes are behind the token, count against a separate limit of 600 requests per minute and session
(not the 60 of the API), and never block other connections. Only `GET` (and `POST` for `prepare`).

* `GET assets/status` -> `{"state":"off|missing|downloading|ready|error","version":"1.21.4","message":"","progress":0.0}`.
  `off`: `editor.assets` is false. `missing`: nothing downloaded yet. `error`: the last download
  failed (`message`); the next attempt is possible 10 minutes later (the state shows `missing` again then).
* `POST assets/prepare` (body `{}`) starts the download on a background thread when the state is
  `missing`; always answers like `assets/status`. Concurrent calls start one download.
* `GET assets/f/<path>` -> a file of the jar below `assets/minecraft/`, e.g.
  `assets/f/textures/item/diamond_sword.png`. Allowed prefixes: `textures/`, `models/`, `items/`,
  `blockstates/`, `font/`, `atlases/`, `texts/` and `lang/en_us.json`. Content types: `image/png`,
  `application/json` (also `.mcmeta`), `text/plain; charset=utf-8`, `font/ttf`, `font/otf`, else
  `application/octet-stream`. `Cache-Control: private, max-age=3600`. `404` with an empty body for
  everything else (also `..`, `%`, backslashes, absolute paths, entries over 8 MiB). `503
  {"error":"not_ready"}` while the state is not `ready`.
* `GET assets/index?prefix=textures/item/` -> JSON array of the full relative names (below
  `assets/minecraft/`, sorted, at most 20000) that start with the prefix. The prefix must start with
  an allowed prefix; otherwise `400`. The value may be percent-encoded (`items%2F`) and is decoded
  before the check.
  The downloaded jar is stored with a `.sha1` file; a cached jar that no longer matches it is deleted
  and the state is `missing` again.
* `GET assets/skin/<name-or-value>` -> `image/png` skin (64x64 or 64x32). `<name-or-value>` is a
  player name (`[A-Za-z0-9_]{1,16}`), a UUID (32 hex digits, or dashed), a 64 hex digit texture
  hash, or a Base64 texture value of a profile (URL-safe alphabet, with or without `=`).
  Names and UUIDs are resolved through `api.mojang.com` and `sessionserver.mojang.com`; the texture
  is fetched only from `https://textures.minecraft.net/` (size cap 64 KiB, PNG signature checked,
  dimensions checked, no redirects). A Base64 value is decoded, its `textures.SKIN.url` must
  point at that host or it is refused (`400`). Skins are cached on disk by texture hash for 24 hours;
  at most 10 network lookups per minute (`429` with `Retry-After`), `404` for an unknown player,
  `502 {"error":"upstream"}` when Mojang does not answer, `503` when assets are off.
  The same `Cache-Control` as files.
* `GET api/state` has `"assets": {"state": "...", "version": "..."}` (same values as `assets/status`).

## Editor page

Static files in `editor/`: `index.html`, `app.css`, `app.js` and the preview modules `mc-assets.js`,
`mc3d.js`, `mobs.js` and `mcfont.js` (all `text/javascript` next to `app.js`) (no inline script, which the
CSP would block; no CDN, no fonts or images from outside, no external requests at all). They are
embedded in the plugin with `include_str!` and served as they are at
`GET /e/<token>/` (`index.html`), `GET /e/<token>/app.css` (`text/css`) and
`GET /e/<token>/app.js` (`text/javascript`), each with the token check and the security headers
above. Reference them with relative URLs (`app.css`, `app.js`) from `index.html`; API calls go to
`api/...` relative to the same path.
