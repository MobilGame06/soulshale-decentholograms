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
