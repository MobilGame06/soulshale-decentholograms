# config.yml

Written with defaults on the first start; same keys as DecentHolograms. Wrong types keep the
default and log a warning; numbers outside the range are clamped (and logged).

| Key | Default | Range / meaning |
|---|---|---|
| `defaults.text` | `Blank Line` | text of a new line |
| `defaults.display-range` | 48 | 1..48 blocks |
| `defaults.update-range` | 48 | 1..48 |
| `defaults.update-interval` | 20 | ticks, 1..1200 |
| `defaults.lru-cache-size` | 500 | 5..10000, colour cache |
| `defaults.height.text` / `icon` / `head` / `smallhead` | 0.3 / 0.6 / 0.75 / 0.6 | 0..2.5 |
| `defaults.down-origin` | false | anchor new holograms at the bottom |
| `update-checker` | **false** | opt-in, see below |
| `click-cooldown` | 1 | ticks, 1..300 |
| `allow-placeholders-inside-animations` | false | CPU heavy |
| `update-visibility-on-teleport` | false | hide all on teleport, the next pass shows again |
| `holograms-eye-level-positioning` | true | create and move at eye height |
| `displays-eye-level-positioning` | false | same for displays |
| `player-skin-connection-timeout` | 5 | seconds, 1..60 |
| `layout.text-line-height-factor` | 1.0 | 0.1..5, multiplies the pitch of text lines (calibration, this plugin only) |
| `layout.text-y-offset` | 0.0 | -5..5 blocks, shifts text entities up or down (calibration) |
| `layout.teleport-duration` | 0 | 0..59 ticks, smooth movement of moved entities (0 jumps) |
| `click.hitbox-width` | 1.2 | 0.1..64 blocks, width of the click box of a page with actions |
| `click.hitbox-min-height` | 0.3 | 0..64 blocks, minimum height of the click box |
| `custom-replacements.<token>` | `[x]` `[X]` full block, `[/]`, `[,]`, `[,,]`, `[,,,]`, `[p]` `[P]` bullet, `[\|]` | plain text replacement in lines |

## editor

The web editor opened with `/dh editor` (see [COMMANDS.md](COMMANDS.md#dh-editor)). The HTTP server
only runs while a session is open. Changes of `bind` and `port` apply the next time it starts;
`session-minutes`, `max-sessions` and `allow-delete` apply to the next `/dh editor`.

| Key | Default | Range / meaning |
|---|---|---|
| `editor.enabled` | true | `false` switches `/dh editor` off |
| `editor.bind` | `0.0.0.0` | IP address the listener binds to; `127.0.0.1` for local use only (then use a reverse proxy or an SSH tunnel) |
| `editor.port` | 8765 | 1..65535; if it is taken, `/dh editor` says so and logs one warning |
| `editor.public-url` | empty | address in the link, e.g. `https://holo.example.org` (empty: `http://<bind address or localhost>:<port>`); must start with `http://` or `https://` |
| `editor.session-minutes` | 30 | minutes without a request until a session ends, 1..1440 |
| `editor.max-sessions` | 8 | sessions at once, 1..64 |
| `editor.allow-delete` | true | `false`: the editor cannot delete holograms |
| `editor.assets` | true | `false`: the editor never downloads or serves Minecraft assets (items, heads and mobs are then drawn as plain placeholders) |
| `editor.client-jar` | empty | path of a Minecraft client jar you placed by hand (relative: inside the plugin folder); it is used instead of downloading one |
| `editor.assets-cache` | `cache` | folder for the downloaded client jar and the skin cache; relative paths are inside the plugin folder, `..` is refused |

### Minecraft assets

The editor preview draws items, blocks, player heads, mobs and the game font from the Minecraft
client resources. These files are not part of this plugin and are never distributed with it. On
the first use the plugin downloads the client jar of the server's Minecraft version from Mojang
(`piston-meta.mojang.com` and `piston-data.mojang.com`, through the system `curl`, verified with the
SHA-1 from the version manifest) and caches it in `editor.assets-cache`. The assets are subject to
the Minecraft EULA; they are only shown to the editor session and nothing is written to the
holograms. Set `editor.assets: false` to switch this off, or `editor.client-jar` to use a jar you
provide. Player skins for `#HEAD:` lines are fetched only from `textures.minecraft.net`, at most 10
lookups per minute, and cached for 24 hours. A failed download is retried at the earliest after 10
minutes.

The page and the API speak plain HTTP. For a server reachable from the internet put a reverse proxy
with HTTPS in front and set `public-url`, or keep `bind: 127.0.0.1` and use a tunnel. The token in
the link is 256 bits of randomness; every session is limited to 60 API requests per minute (the asset files of the preview have their own
limit of 600 per minute).

## damage-display / healing-display

| Key | Default | Meaning |
|---|---|---|
| `enabled` | false | feature switch at start and on reload |
| `players` / `mobs` | true / true | show for players / for other living entities |
| `zero-damage` | false | damage only: also show 0 or less |
| `duration` | 40 | ticks the text stays (1..72000) |
| `appearance` | `&c{damage}` / `&a+ {heal}` | text; colours, placeholders and animations work |
| `critical-appearance` | `&4&lCrit!&4 {damage}` | damage only: used for critical hits |
| `height` | 0 | extra height above the entity (a block above its feet plus this) |

`{damage}` and `{heal}` are written with at most one decimal and no trailing `.0`. The shown
damage is the final damage after armour, Resistance, protection enchantments and absorption,
computed from the values of the damage event. A hit is critical when the attacker is a player
who is falling, not on the ground, not riding, not blind, not on a ladder or vine and not slow
falling. Armor stands are ignored; healing at full health is not shown. The text is a temporary
hologram (`dh_temp_<n>`, never saved) placed within half a block of one block above the entity.

## update-checker

Default **false**: the plugin makes no network call. With `update-checker: true` it asks
`https://api.github.com/repos/MobilGame06/soulshale-decentholograms/releases/latest` once at start
(through the system `curl`, https only, 10 second limit). A newer release is logged and shown to
players with `dh.admin` when they join. Nothing is downloaded or installed.
