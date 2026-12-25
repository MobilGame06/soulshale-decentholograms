# Live test checklist

One ordered session on a beta.39 (or newer) Soulshale server with the plugin installed. Use a real
client (to see entities) and a headless bot (to join, leave, respawn, change world, click, and to
act as a second viewer). Items marked **[verify]** are the assumptions of
[FEASIBILITY.md](../FEASIBILITY.md) that no unit test can prove; a failure there needs a code
change, not a config change. A client disconnect ("invalid entity data") at any step means a wrong
metadata index or serializer in `render/indices.rs`: stop and report the step.

Setup: a second world (a world plugin or `World::create`), the player with `dh.admin`, a second
player without any node, `curl` on the PATH if the update checker is tested. Watch the server log for
`[verify]` or `hologram engine:` warnings the whole time.

## 0. Start

1. First start: the data folder has `config.yml`, `lang.yml`, `holograms/`, `displays/`, `animations/`.
   The startup line counts holograms, waiting files and permissions. No warning in the log.
2. `/dh version` answers. As a player without nodes, `/dh frobnicate` shows only the version line.
3. Copy a real DecentHolograms `holograms/*.yml` (pages, actions, flags, a `hologram_` prefix, a sub
   folder) into `holograms/`, restart: all load, `/dh list` shows them (15 per page, pager arrows work).

## 1. Rendering (first look)

4. `/dh create test Hello`: a one-line hologram shows centred text with a dark translucent
   background and turns towards the player (billboard centre). **[verify]** text does not wrap on
   100+ characters.
5. Three lines: no overlap and no large gap. **[verify]** If wrong, tune `layout.text-line-height-factor`
   and `layout.text-y-offset` in `config.yml`, `/dh reload`, and note the values that look like the
   original.
6. `downorigin` on: the last line sits at the location and the page grows upwards.
7. A line with only `&r` or a space shows nothing, no stray background box. Changing a line from
   text to blank and back (a placeholder that becomes empty) toggles the box correctly.
8. `#ICON: DIAMOND_SWORD`: the item spins and bobs like a dropped item, does not fall, no pickup.
   **[verify]**
9. `#HEAD: DIAMOND_HELMET` and `#SMALLHEAD:`: item display in head context, the small one is 60 percent.
   Check the vertical centre against the slot and the rotation with `setfacing`. Also
   `#HEAD: <player name>` and a Base64 texture.
10. `#ENTITY: ZOMBIE`: the mob stands at the bottom of its slot, silent, no AI, not damageable.
11. Move: `move`, `movehere`, `center`: entities move without flicker; with `layout.teleport-duration`
    above 0 they slide.
12. `/dh create t2 <HAND>` with an enchanted item in hand keeps the components (name, enchantments).
13. Edit while watching: `lines set`, `lines add`, `lines remove`, `lines swap`, `lines height`,
    `offsetx`: only the changed entity updates, no respawn flicker; alignment follows heights.

## 2. Text, colours, placeholders, animations

14. Colours: `&a`, `&l`, `<#ff8800>`, `{#00ff00}`, `#rrggbb`, a gradient `<#ff0000>text</#0000ff>`,
    `<RAINBOW:3>text</RAINBOW>`, `&u`. Each looks right; the line is not re-sent every tick.
15. `[x]`, `[p]` replacements, `{player}`, `{page}/{pages}` per viewer (two clients see their own name).
16. A host placeholder such as `%player_name%` (if a provider is installed) resolves per viewer and
    refreshes after `update-interval` ticks.
17. Animations: `<#ANIM:colors>text</#ANIM>`, `<#ANIM:wave:&f,&b>text</#ANIM>`, `burn`, `typewriter`,
    `scroll` (each needs its closing `</#ANIM>`, otherwise the tag stays as text), nested tags, a custom file in
    `animations/` (`/dh reload` picks up a new or edited file). Smooth, no flooding in the log; with
    `DISABLE_ANIMATIONS` the tag stays as text.
18. Line permission: a line with `setpermission` is visible only with the node; granting or revoking
    it while standing there updates within a second.

## 3. Clicks and actions

19. `pages addaction` for each of `MESSAGE`, `COMMAND`, `CONSOLE`, `TELEPORT`, `SOUND`, `PERMISSION`,
    `CONNECT` (needs a proxy), `NEXT_PAGE`, `PREV_PAGE`, `PAGE`, `NONE` on `LEFT`, `RIGHT`,
    `SHIFT_LEFT`, `SHIFT_RIGHT`. Each fires on the right click type once per click.
20. **[verify]** Clicking a hologram never causes a server error or an unknown-entity kick, and the
    attack/interact packet does not hurt or open anything.
21. **[verify]** The interaction box covers the page (width 1.2 by default, height from the lines) and
    the client swings its arm on click (response). Tune `click.hitbox-width` if wrong.
22. Cooldown (`click-cooldown`), distance (more than 5 blocks in X/Z does nothing), `DISABLE_ACTIONS`.
23. A `PERMISSION:` action stops the chain for a player without the node. A failing `TELEPORT` stops it.
24. `COMMAND:` with a leading `/` runs as the player. **[verify]** `COMMAND:text` without `/` (documented
    deviation: run as a command).
25. `SOUND:ENTITY_CREEPER_PRIMED`, `SOUND:name:0.5` and `SOUND:name:0.5:2` all play. Old files with
    `SOUND:name:volume` load.
26. Another plugin that subscribes to `decentholograms:click` can cancel the click.

## 4. Pages and visibility

27. Pages: `pages add`, `insert`, `remove`, `swap`; `NEXT_PAGE` click switches only for the clicker (the
    bot keeps its own page). `pages switch test 2 <player>` as admin.
28. Viewer per page: leaving and rejoining resets pages. `{page}` and `{pages}` update.
29. `setdisplayrange 10`: the hologram appears at 10 blocks and disappears beyond. `setupdaterange`
    and `setupdateinterval` affect placeholders only.
30. `hologram setpermission`, `disable`, `enable`: removes and restores for all viewers at once.
31. **[verify]** Resync: the bot or client dies and respawns, changes world and back, relogs: the
    hologram is there each time within a few ticks, with no duplicates (check `/dh info` and the
    entity count). With `update-visibility-on-teleport: true` a long teleport re-syncs too.
32. 20 viewers on one hologram (bots): nobody sees doubles, the tick time stays low (see performance).

## 5. Persistence, worlds, reload

33. Edit a hologram by command: its file changes within a second; keys you added by hand (a `note:`
    at top level, on a page, on a line) stay; a `*.yml.bak` appears only when the old file was not
    valid YAML.
34. Hammer one hologram with a macro of 50 `lines set`: the file is never empty or torn (`tail -f`),
    the last value wins.
35. Put a hologram into the extra world, restart with that world not loaded: the startup line says
    "waiting". Load the world: the hologram appears and a player in that world sees it.
36. Unload the extra world: its holograms disappear and `/dh info` shows `enabled: false`, but the file
    still says `enabled: true`; edit one meanwhile: the file keeps `enabled: true`. Load the world
    again: they are enabled again. A hologram you disabled yourself stays disabled.
37. A file with a world UUID in `location:` loads when that world loads.
38. `/dh reload` after editing `config.yml` (change `layout.text-line-height-factor`), `lang.yml`, a
    hologram file, a new hologram file, a deleted file, an animation file and `heads.yml`: every change is
    visible at once without a restart; entities of deleted holograms vanish; a `clone ... true`
    (temporary) hologram vanishes; viewers see no doubles.
39. Break a file (`location: [`): the log shows `Failed to load hologram from file`, the others load.
40. Stop the server right after an edit: the edit is in the file. All holograms vanish for connected
    clients on `/stop` or plugin disable (no orphan entities after re-enabling).

## 6. Commands and permissions

41. `/dh help`, `hologram help`, `lines help`, `pages help`, `displays help`, `features help`,
    `profiler help`: only allowed commands are listed. A player with only `dh.command.holograms.near`
    can run only `near`.
42. Tab completion: sub commands, hologram names, page and line numbers, `true/false`, flags, click
    types, coordinates (`~`), `#ICON:` item names, `#ENTITY:` names, display attributes.
43. `lines`/`list` pagers are clickable and run the right command.
44. `create` with `-l:world:x:y:z` and `--center`; `teleport` (also into another world), `near 20`,
    `align`, `lines edit` (click suggests `/dh l set ...`).
45. Console: player-only commands answer "can only be executed by player", nothing crashes.

## 7. Displays

46. `/dh displays create TEXT d1 Hello`, `ITEM`, `BLOCK`: each spawns the right entity at the
    location; `attribute d1 scale 2` changes it live; `list-attributes`, `reset-attribute`,
    `set-facing`, `display-range`, `move`, `rename`, `clone`, `delete`.
47. Colour syntax `RGB`, `RGBA`, `HEX`, `HEXA`, `HSV`, `HSVA`, named, `CHROMA` for background and glow.
    `attribute-defaults.yml` changes apply after `/dh reload`.
48. Displays survive respawn, world change and reload like classic holograms.

## 8. Features, converters, API

49. `/dh features enable damage_display`: hits show damage numbers (crit with a fall hit), healing shows
    `+ n`; text disappears after `duration` ticks; no files are written for `dh_temp_*`.
50. `/dh convert` each of CMI, FutureHolograms, GHolo, Holograms, HolographicDisplays with a real
    sample file: the counters match the number of holograms, rewrites (colours, placeholders,
    `<HAND>` items) look right.
51. `%dh_count%`, `%dh_version%`, `%dh_page_<name>%`, `%dh_enabled_<name>%` through a placeholder
    consumer (a line using them).
52. Update checker: set `update-checker: true` and restart: one log line; with no network or no `curl`
    only an info line. Default off: no process or network call.
53. Another plugin listening to `decentholograms:reload|register|unregister|enable|disable` receives
    them (within 5 ticks of the change).

## 9. Compatibility and load

54. **[verify]** A Bedrock player (Geyser style bridge) sees text displays and interactions; the bridge
    reads width and height from indices 8 and 9 and the text from index 23.
55. `/dh profiler start`, play for a minute with 50 holograms and animations, `/dh profiler stats`:
    the 1-tick task stays well under a millisecond per hologram batch; no log spam.
56. No `[verify]` warning in the log and no client disconnect on any step above.

## 10. Web editor on Soul2Web

Needs beta.39 and the Soul2Web package (0.2.1 or newer) in `plugins/`.

57. Without Soul2Web: the log has one line that the web editor is off; `/dh editor` tells the sender
    that it needs Soul2Web; no `curl` process and no thread is started; everything else works.
58. With Soul2Web: `/dh editor` as an operator prints a one-time link; it opens the editor; the
    link does not work a second time. The console gets the link as text.
59. The top bar shows the connection as live. Change a hologram with a command: the open editor
    shows the change within a second (live channel). `/web logout` ends the live connection.
60. Apply a batch with a create, an update, a rename and a delete; viewers see each at once. A
    player with only `dh.command.holograms.create` gets `forbidden` for the others.
61. Switch the editor off with `editor.enabled: false` and `/dh reload`: `/dh editor` says it is off.
    Switch it on again: it works without a restart.
62. Press the download of the assets: the download runs, other requests stay fast, the preview shows
    real items. Stop the server during the download: it stops within a few seconds.
63. Behind a reverse proxy with a sub-path the page, the live channel and the assets work.

