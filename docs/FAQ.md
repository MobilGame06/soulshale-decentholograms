# FAQ

**Does the update checker phone home?** Only if you set `update-checker: true`. The default is
`false` and then the plugin opens no network connection.

**The update checker finds nothing.** It needs `curl` on the server's PATH. Failures are logged
once at info level and are harmless.

**Can I move holograms from HolographicDisplays or another plugin?** Yes, `/dh convert`, see
[COMMANDS.md](COMMANDS.md). Nothing is overwritten; run it again after fixing the notes.

**Why is a converted CMI hologram different from what the original converter makes?** The
original loses earlier pages when a CMI hologram has `!nextpage!`; this plugin keeps all of them.

**The damage numbers differ from the damage I dealt.** `{damage}` is the final damage after
armour, effects and absorption. It is computed from the damage event; unusual damage types may
differ slightly.

**Damage text does not appear.** Set `damage-display.enabled: true` (or `/dh features enable
damage_display`). The hologram appears for players within the display range of the entity.

**Placeholders show as `%dh_page_shop%`.** `page_` needs a player and an existing hologram; the
name is case sensitive first, then case insensitive.

**What is `/dh profiler` for?** Finding what costs server time; leave it stopped normally.

**Features list shows OFF after I enabled one.** `enable` is not saved; set `enabled: true` in
`config.yml` to keep it.
