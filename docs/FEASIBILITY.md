# Feasibility: `soulshale-decentholograms` on the Soulshale plugin SDK (beta.38, MC 26.4.1)

SDK used: tag `v0.1.0-beta.38+mc26.4.1` of the Soulshale repository (abbreviated `SDK/`). Rust SDK: `SDK/crates/soulshale-plugin/src` (`P/`), ABI: `SDK/crates/soulshale-abi/src` (`A/`), server side of fakes: `SDK/crates/soulshale-plugin-bridge/src/client_views/fakes.rs` (`B/fakes.rs`).
Docs read: `docs/plugins.md`, `plugins-concepts.md`, `plugins-packets.md`, `plugins-commands.md`, `plugins-scheduler.md`, `plugins-providers.md`, `plugins-items.md`, `plugins-paper.md`. Sibling reference: the `soulshale-veinminer` plugin (`src/commands.rs`).
Statements marked **[verify]** were not provable from source and need a runtime test on a beta.38 server before relying on them.

## 0. Verdict

Everything a hologram plugin needs exists. There are two ways to put entities in front of single players and both are supported by documented APIs:

| Backend | API | Who manages respawn / range / world change | Per-viewer content | Limit |
|---|---|---|---|---|
| **A. Host fakes** | `FakeEntity::builder(kind, at).nbt(..).range(r).spawn()`, `.show(&PlayerView)`, `.hide`, `.move_to`, `.merge_data`, `.equipment` (`P/view.rs:631-745`, `A/client.rs:480-494`) | the server (`B/fakes.rs` `tick`/`sync`: spawns when the viewer is in the fake's world within range, re-spawns after respawn, world change, reconfiguration) | **no** (one shared data set; `fake_data` changes it for all viewers) | 4096 fakes per plugin (`client_limits::MAX_HANDLES`, `A/client.rs:138`) |
| **B. Packet entities** | `server::next_entity_id` (`A/server.rs:189`), `packets::add_entity / entity_data / equipment / teleport_entity / remove_entities` (`P/packets.rs`), `OutPacket::send(player)` | the plugin (must resend on join, respawn, world change, leaving/entering range) | **yes** (per-player packets) | none (client-side only) |

Recommended: **B as the primary backend** (it is exactly the original's model: per-player, per-page, per-placeholder content, no 4096 cap), with a thin `Backend` trait so that **A** can be used for static, non-personalised, non-paged lines later (server-managed, survives plugin bugs). All clicking is done with packet listeners either way (there is no event for fake entities, section 7).

Feasible: all commands, config, files, text pipeline, animations, per-player pages/visibility/permissions, placeholders, actions, BungeeCord connect, damage/healing displays, API events, converters, Display holograms with the full attribute set. Not feasible exactly: armor-stand rendering pixel parity (replaced by display entities), HeadDatabase ids, vanilla-exact text hitbox width. Details and mitigations below.

## 1. Building blocks

Legend: Y = yes, P = partial, N = no.

| # | Building block | Supp. | Exact SDK names (file) | Limits | Recommended approach |
|---|---|---|---|---|---|
| 1 | Text lines as display entities | Y | `packets::add_entity(id, uuid, "minecraft:text_display", Vec3)` `.rotation()` `.build()`, `packets::entity_data(id).display_text(&Text)` etc. (`P/packets.rs:135-200, 476-680`); alt. `FakeEntity::builder(Key::of("minecraft:text_display")?, at).nbt(..)` (`P/view.rs:640`) | 1 entity per line (keeps per-line height, offset, permission) | text display per line; merge only on opt-in |
| 2 | Item lines (`#ICON`, `#HEAD`, `#SMALLHEAD`, items) | Y/P | `EntityData::display_item(&ItemStack)`, `display_item_context(u8)` (0 none ... 8 fixed), `ItemStack::of("minecraft:..",1)`, `ItemMeta::profile(&Profile)` (`P/item/meta.rs:141,519`) ; `packets::equipment(id, &[(slot,&ItemStack)])` | ICON spin/bob is client-side behaviour of the vanilla `minecraft:item` entity | `#ICON` -> `minecraft:item` entity via `add_entity` + `entity_data.item(8,"item_stack",..)` + `no_gravity` (client animates it like a dropped item); `#HEAD`/`#SMALLHEAD` -> `item_display` (context HEAD, scale 0.6 for small) or armor stand + `equipment` for exact parity |
| 3 | Entity lines (`#ENTITY:`) | Y | `add_entity(id, uuid, "<entity>", at)` + `entity_data(..).pose(..)`, `silent`, `no_gravity`; size via `raw::data` `EntityTypeInfo{width,height,eye_height}` (`A/data.rs:133`) | client-side mob has no AI so no NoAI needed; blacklist enforced by plugin | mirror DH's blacklist; compute line height from `EntityTypeInfo.height`; sitting pose only where vanilla has one **[verify]** |
| 4 | Per-player visibility (hide/show to one player) | Y | B: only send/`remove_entities` to chosen players. A: `fake.show(&PlayerView::of(uuid))` / `.hide` (`P/view.rs:654-661`, `PlayerView::for_all(&[..])`). Real entities: `PlayerView::hide_entity(ctx, uuid)` / `show_entity` (`P/view.rs:215-221`) | `EntityView` (`P/entity_view.rs`) only toggles glowing/invisible/name/pose flags of REAL entities; it cannot change display text, so it is not used | per hologram keep `HashMap<Uuid, ViewerState{page, shown_entities}>` |
| 5 | Entity metadata: text, billboard, background, shadow, scale, transform, brightness, view range | Y | `EntityData`: `display_text`, `display_billboard(0 fixed,1 vertical,2 horizontal,3 center)`, `display_background(argb)`, `display_text_opacity`, `display_text_flags` (1 shadow, 2 see-through, 4 default background, 8 left, 16 right), `display_line_width`, `display_shadow(radius,strength)`, `display_scale`, `display_translation`, `display_left_rotation/right_rotation`, `display_brightness(block<<4\|sky<<20, -1)`, `display_view_range`, `display_size`, `display_glow_color`, `display_interpolation_delay/duration`, `display_teleport_duration`, generic `.item(index,type,value)` (`P/packets.rs:476-680`) | indices are fixed to the server's version (named setters cover all display entities) | direct 1:1 map of the 21 DH display attributes (section 4) |
| 6 | Click detection | P | No SDK event for fake/packet entities. Serverbound packet listener: `network::packet_id(packet_state::PLAY, false, "interact" / "attack")`, `network::listen(false, PLAY, id).handle(|packet| { packet.value()? ... })` (`P/network.rs:145-260`; packet defs `SDK/crates/soulshale-protocol/src/packets/play/mobs.rs:9-24`: `attack{entity_id}`, `interact{entity_id, hand, location, using_secondary_action}`) | listener runs on the network thread without plugin state/context; must hand off via `scheduler::run_on` | see section 7 |
| 7 | Hitbox | Y | `minecraft:interaction` entity (fake kind is modelled: Bedrock mapping mentions it; client width/height via NBT `width`,`height`,`response` or metadata indices 8,9,10 by `.item(8,"float",..)` **[verify indices]**) | one hitbox can cover a whole page (replaces DH's stack of invisible armor stands at 1.8 spacing) | 1 interaction entity per visible page, height = page height, width = configurable (default 1.2), `response = true` so the client swings and does not also fire the off hand |
| 8 | Left / right / shift clicks | Y | left = `attack`, right = `interact` (+ `using_secondary_action` = sneaking); for `attack` sneaking from `event::PlayerToggleSneak` (`A/events/kinds.rs:43`, `PLAYER_TOGGLE_SNEAK`) tracked in a shared set, or `ctx.player(uuid).state()` (`P/player.rs:275`) in the handed-off task | `interact` arrives per hand: accept only `hand == main_hand`; plus DH `click-cooldown` | cancel the packet (`packet.cancel()`) when the id is ours so the server never sees an unknown entity id **[verify server does not warn]** |
| 9 | Per-player pages / per-player placeholders | Y with backend B | state per (hologram, player); render per player with `services::resolve_placeholders(Some(uuid), text)` / `resolve_bracket_placeholders` (`P/services.rs:154-161`) then `packets::entity_data(id).display_text(..).build().send(uuid)` | cost = 1 `set_entity_data` per changed line per viewer per update; skip when text equal to last sent (as DH) | broadcast optimisation: when the rendered text is identical for several viewers, `encode()` once and `network::send(player, &body, 0)` for each (`P/network.rs:262`) |
| 10 | Move / teleport lines | Y | `packets::teleport_entity(id, Vec3, yaw, pitch, on_ground)`, A: `fake.move_to(&Location)` (also across worlds) | | on `move`, `movehere`, `center`, offset/height changes: recompute positions, send teleports; for smooth sliding set `display_teleport_duration(n)` |
| 11 | Chunk load/unload, spawn when near | P | A: server tick checks `world == fake.world && dist <= range` (`B/fakes.rs` `sync`). B: plugin task every N ticks over `Player::positions()` (`P/player.rs:210`, from any thread, no world wait); events `ChunkLoad/ChunkUnload` (`A/events/kinds.rs`), `PlayerChunkSend`, `PlayerChangeWorld`, `PlayerRespawn`, `WorldLoad/WorldUnload` | the client drops its entities on respawn/world change/reconfiguration: resend on `PLAYER_RESPAWN`, `PLAYER_CHANGE_WORLD`, `PLAYER_JOIN` and (unless `update-visibility-on-teleport`) not on teleport inside a world **[verify]**; client-side entity in a chunk the client has not loaded is not drawn | display-range <= server view distance in practice; hologram data lives in the plugin, never in chunks |
| 12 | Persistence | Y | `soulshale_plugin::data_dir()` (`P/data.rs:73`), `plugin.toml` `uses = ["files"]` (informational), std::fs; YAML crate chosen by us (the SDK `Config` is TOML only: `load.config(include_str!("config.toml"))`) | | keep DH's YAML layout bit-compatible (`holograms/*.yml`, `displays/*.yml`, `animations/*.yml`, `config.yml`, `lang.yml`) so servers can copy files; write atomically (tmp + rename) on a `scheduler::run_async` task; `threading = "concurrent"` as veinminer does |
| 13 | Scheduler for animations/updates | Y | `scheduler::every(Owner::Global, delay, period, \|ctx\| ..)` (`P/scheduler.rs:116`), `run_on(Owner::of_entity(uuid), ticks, ..)`, `run_async` | tasks get no plugin state: capture `Arc`s; a Global task has no world but can send packets and read `Player::positions()` | one 1-tick Global task: animation step counter + due-hologram scan (min-heap by next update tick); one 20-tick visibility pass (as DH) plus event-driven immediate reaction on join/respawn/world change |
| 14 | Commands, sub-command trees, tab completion | Y | `Command::<P>::literal/argument(name, ArgType::{Word,String,GreedyString,Integer{min,max},Double,Float,Bool,Player..})`, `.then`, `.requires`, `.requires_level`, `.executes`, `.suggests(\|this, ctx, req\| Ok(Vec<String>))`, `Invocation::{string,int,float,bool,players,block_pos,vec3,sender,player,reply,line,remaining}` (`P/command.rs:43-720`), `load.command(..)`; reference `soulshale-veinminer/src/commands.rs` (`ROOTS`, table driven, pure `execute` returning reply lines) | no alias API: register one tree per root name (`dh`,`holo`,`hologram`,`holograms`,`decentholograms`) and one literal node per sub-command alias, generated from a static table; `requires("node")` on a literal hides it from players without the exact node, so do the DH rule `dh.admin OR any node` inside `executes` and leave nodes unrestricted in the tree | table-driven command spec (name, aliases, args, node, handler) used for registration, help, tab completion and tests |
| 15 | Permission registration | Y | `load.permission("dh.command.holograms.create", PermissionDefault::Op)` (`P/load.rs:62`, `PermissionDefault::{False,True,Op,NotOp}`), `Player::has_permission(node)` (`P/player.rs:183`) | no parent/child inheritance in `Load::permission`: expand it in our own `has(player, node)` (admin -> `dh.command` -> group -> leaf) | register every node from `plugin.yml` (list in FEATURES section 2) with default Op; `dh.default`, `dh.command.version`, `dh.command.decentholograms` default True; register both `...holograms.*` (source) and `...hologram.*` (wiki) |
| 16 | Placeholders in | Y | `services::resolve_placeholders(Option<Uuid>, &str)` replaces `%ns_params%`; unresolved stay as is (`P/services.rs:154`, docs `plugins-providers.md:245-265`); works with PlaceholderAPI expansions through the Open Bukkit Layer | can be slow; call from our Global/Background task, never inside a packet listener | resolve only when the line `containsPlaceholders` (cheap `%`-scan) and not flagged; `{player}`, `{page}`, `{pages}` are plugin-internal replacements done first |
| 17 | Placeholders out | Y (extra) | `services::register_placeholders("dh", ServicePriority::Normal, \|player, params\| ..)` | original registers none | optional: `%dh_page_<holo>%`, `%dh_count%` (not in the original; low priority) |
| 18 | Text and colours | Y | `Text::legacy("&6Hi")` (reads `&#rrggbb`, `&x&r&r..`), `Text::mini("<gradient:#a:#b>..")`, `Component` builder, `packets::text_value(&Text)` (`P/text.rs:49-63`, `P/text/*`) | no DH syntax: `<#rrggbb>`, `{#rrggbb}`, `<#a>x</#b>`, `<RAINBOW<n>>`, `<#ANIM:..>`, `&u` must be converted | own `format::render(content, ctx) -> Text`: custom replacements -> `{player}`.. -> PAPI -> animation expansion -> colour pass that emits explicit `&#rrggbb` per character for gradients/rainbow -> `Text::legacy`; LRU cache like DH (`defaults.lru-cache-size`) |
| 19 | Sounds | Y | `Player::sound(name, source, pos, volume, pitch)` (`P/player.rs:121`, `players::sound_source`) | DH uses Bukkit enum names (`ENTITY_CREEPER_PRIMED`), the API takes vanilla ids (`entity.creeper.primed`) | accept both; build an UPPER_SNAKE -> vanilla id table at build time from `SDK/crates/soulshale-keys/names.txt` (`sound_event` registry) |
| 20 | BungeeCord `Connect` | Y | `Player::plugin_message("bungeecord:main", data)` (`P/player.rs:188`); payload = Java `writeUTF("Connect")` + `writeUTF(server)` (big endian u16 length); Soulshale proxy answers `Connect` (`SDK/crates/soulshale-proxy/src/bungee.rs:17,33,93`) | channel name must be `bungeecord:main` (modern id); backend `proxy.bungeecord` setting is for forwarding only | write the 2 strings, send from the player's task; fallback `Player::transfer(host, port)` (`P/player.rs:173`) only if `servers` map in our config |
| 21 | Teleport / message / console / command actions | Y | `Player::move_to(&Location)` (cross-world safe), `Player::send(Text)`, `run_console(line)` (`P/command.rs:711`), player command: `PlayerCommand` event path not needed: use `ctx.world(..).run_command(Sender::Player(uuid), line)` (`P/world.rs:263`) **[verify sender variants]** | `COMMAND:text` without `/` is a chat message: no direct "say as player" API found **[verify]**; nearest: broadcast formatted message | |
| 22 | Economy | not needed | | | |
| 23 | Plugin API / events for other plugins | Y | `load.on_custom("decentholograms:click")` and `ctx.fire(kind, &payload)` returning cancelled (`docs/plugins-events.md:182-196`); services (`find_service`, `provides`) | no Java classes: Paper plugins cannot call `DHAPI` | fire cancellable events `decentholograms:click|reload|enable|disable|register|unregister` with NBT payload; expose a Rust crate `soulshale-decentholograms-api` later (phase 3) |
| 24 | Damage / healing display | Y | `event::EntityDamage` (0x201), `EntityRegainHealth` (0x210); crit check from `PlayerState{fall_distance, flags}` (`A/players.rs:281`) | final damage and attacker available **[verify fields]** | temp lines with lifetime in ticks via `scheduler::run_on` |
| 25 | Join/quit/world/teleport hooks | Y | `PLAYER_JOIN 0x101`, `PLAYER_LEAVE 0x102`, `PLAYER_TELEPORT 0x108`, `PLAYER_RESPAWN 0x11D`, `PLAYER_CHANGE_WORLD 0x11E`, `WORLD_LOAD 0x707`, `WORLD_UNLOAD 0x708` | | per-event handler -> enqueue a "resync player" job |
| 26 | Smooth animations (extra) | Y | `display_interpolation_delay/duration`, `display_translation/scale/left_rotation`, `display_teleport_duration` | 1 packet per change; client interpolates | see section 3 |
| 27 | Skins for heads | P | `Profile::textures(base64)`, `Profile::named(name)`, `Profile::id(uuid)` (server completes the skin); `lookup_profile` in `soulshale.players` 1.21 (`docs/plugins-items.md:277-289`) with `profile_flag::CACHED` | HeadDatabase `HEADDATABASE_<id>` cannot be resolved (no HDB plugin/API) | support name, UUID, Base64; for `HEADDATABASE_<id>` log a warning and use a placeholder head; optional `heads.yml` id -> texture map in the data dir |
| 28 | Reload / hot swap | Y | `plugins.development` reload with `save_state/restore_state`; own `/dh reload` | plugins are never unloaded at runtime | on reload send `remove_entities` to all viewers then re-sync |

## 2. What cannot be done (and the nearest alternative)

| Original feature | Why not | Nearest alternative |
|---|---|---|
| Armor stand rendering (name tag text, head item, small stand), exact line spacing | Soulshale has real display entities; a vanilla armor stand name tag is a different look | text_display (default background alpha 64 = vanilla name tag 0x40000000), item_display; `#HEAD` can still use an armor stand + `packets::equipment` if pixel parity is wanted |
| Java `DHAPI`, `HologramClickEvent` as Bukkit events for Paper plugins | no Java in the plugin | Soulshale plugin events `decentholograms:*` + exported Rust API; optional Paper-layer shim is out of scope |
| HeadDatabase ids | no HDB integration | base64 / name / UUID; optional `heads.yml` |
| Exact text width for the click hitbox | server cannot measure client fonts | configurable width plus estimate `chars * 0.1 * scale` **[tune]**; heights are exact (sum of line heights) |
| Per-viewer different content on host fakes | `fake_data` is shared (`B/fakes.rs:425`) | use packet entities (backend B) |
| Click on a hologram when the client has not loaded the surrounding chunk | entity not rendered | irrelevant for normal ranges |
| Cross-version NBT item strings (`{display:{color:..}}`, `CustomModelData:1`) | 26.x uses data components | translate the common ones into `ItemStack::set_component` calls (`leather color` -> `dyed_color`, `CustomModelData` -> `custom_model_data`); document unsupported ones |
| `COMMAND:text` as chat from the player without `/` | no "force chat" API found | send as message to everyone through server broadcast format, or treat as command (documented deviation) **[verify]** |
| Update checker for Spigot/GitHub | optional | skip or GitHub releases HTTP via `run_async` |
| Profiler (`/dh profiler`) | internal tool | simple per-operation timers, optional |

## 3. Extras the SDK gives over the original

| Capability | Use |
|---|---|
| Text display background/shadow/opacity/alignment/line width/see-through, per-line scale and translation | per-hologram and per-line visual options beyond DH classic (DH Display holograms expose them as attributes; offer them for Classic too behind opt-in keys) |
| Interpolation (`display_interpolation_delay/duration`, `display_teleport_duration`, scale/translation/rotation) | smooth page transitions (slide/fade via `text_opacity` + translation), smooth `move`, pop-in on show; far cheaper than re-sending text every tick |
| Billboard modes + brightness override | `fixed` holograms readable from one side; always-lit holograms |
| One Interaction entity per page | 1 entity instead of `height/2+1` stands |
| Bedrock: the Soulshale Bedrock frontend maps `minecraft:text_display` and `minecraft:interaction` (`soulshale-bedrock/src/session/play/entities.rs:179,213`) | holograms for Bedrock players too **[verify packet-spawned (backend B) entities are translated]** |
| `Player::positions()` from any thread without world wait | range checks from a plain Global/Background task, no region hopping |
| `OutPacket::encode()` + `network::send` | send one pre-encoded packet to many viewers |
| Animation precomputation | built-in animations are deterministic in (tick, text, args): precompute frames, share per distinct text across viewers |
| Plugin events with cancel + services | clean inter-plugin API without Java |
| `ctx.fire` custom events and `register_placeholders` | `%dh_*%` placeholders |

## 4. Mapping of DH concepts to SDK calls

| DH concept | Implementation |
|---|---|
| hologram `location` + `facing` | `Vec3` base; text lines use billboard center (facing irrelevant, as in DH); head/entity lines use `rotation(yaw, 0)` / item_display left rotation |
| line height / `down-origin` / offsets | own layout function reproducing `HologramPage.realignLines` (FEATURES section 11); text line pitch calibrated to display geometry: default 0.3 block gives a small gap (one text line is about 0.25 block tall at scale 1 **[calibrate in game]**); a config key `layout.text-line-height-factor` lets servers match the old look |
| `display-range` | B: plugin check (squared 3D distance, same world); A: `FakeSpawn::range(r)` |
| `update-range`, `update-interval` | plugin scheduler per hologram; viewers outside update-range skipped |
| `flags` | evaluated before placeholder/animation steps exactly as in FEATURES section 8 |
| `permission` (hologram, line) | `Player::has_permission` evaluated at visibility pass (every 20 ticks and on join), cached per viewer for the pass |
| `defaultVisibleState`, show/hide lists | `HologramViewers { default: bool, show: HashSet<Uuid>, hide: HashSet<Uuid> }` |
| pages per player | `viewer_page: HashMap<(HologramId, Uuid), usize>`; switching = `remove_entities` of old page then spawn of new |
| `Hologram.tick` (animations every tick, placeholders every `update-interval`) | single Global 1-tick task |
| Display holograms (`/dh displays`) | text_display (one entity, newline-joined lines, attributes -> metadata), item_display, block_display (`display_block("minecraft:..")`); display-range default 256 |
| clickable entity ids | set of ids per (viewer, hologram, page) in a lock-free map read by the network-thread listener |

## 5. Click handling design

1. At `enable`: two listeners (`attack`, `interact`) with a shared `Arc<ClickIndex>` (`DashMap`-like or `RwLock<HashMap<i32, ClickTarget{holo, page}>>` plus per-viewer set). No plugin state in listeners (`docs/plugins-packets.md`).
2. In the listener: decode with `packet.value()` (field names `entity_id`, `hand`, `using_secondary_action`), look up the id; unknown -> return untouched; ours -> `packet.cancel()`, build `ClickType` (attack = LEFT; interact main hand = RIGHT; shift from `using_secondary_action` or the sneak set), then `scheduler::run_on(Owner::Global, 0, ...)` or an owner of the player to run the DH pipeline: cooldown (`click-cooldown` ticks), same world, within 5 blocks X/Z, current page contains the entity, fire `decentholograms:click` event (cancellable), run actions in order, stop on a false result.
3. Anti-exploit parity: the 5-block X/Z distance check and per-player cooldown are kept.
4. Risk: server behaviour for unknown entity ids when we do NOT cancel; therefore cancel ours **[verify]**.

## 6. Cost model

| Operation | Cost |
|---|---|
| spawn a page for a viewer | per line: `add_entity` + `entity_data`; plus 1 interaction entity (2 packets) and, if a line moves, 1 teleport |
| refresh | 1 `set_entity_data` per changed line per viewer; unchanged lines skipped; identical rendered text shared via `encode()` once |
| animation | built-in animations change text every `speed` ticks (2 to 4): 1 packet per animated line per viewer per step; mitigation: precomputed frames and shared encode; colour-only animation (`colors`, `wave`, `burn`) could alternatively use `text_opacity`/`background` interpolation, but text rewrite is the faithful path |
| visibility pass | O(holograms x online players) every 20 ticks with squared distance on `Player::positions()` (one call per pass); permissions only evaluated for holograms with a permission |
| memory | per viewer per hologram: entity ids + last sent text per line |
| backend A server cost | per tick every fake with viewers does a distance check per viewer (`B/fakes.rs` `tick`): fine for hundreds, avoid thousands of lines with many viewers |

Entity ids from `next_entity_id` are never reused by the server counter, so removing and recreating entities in the same tick (a DH 1.8 problem) is not an issue; still use a fresh id per spawn.

## 7. Proposed module layout (`soulshale-decentholograms`)

```
Cargo.toml  plugin.toml (id soulshale-decentholograms, uses ["files"], threading "concurrent", api 1.0)
src/
  lib.rs            export_plugin!, load/enable/disable, wiring
  config.rs         config.yml (typed, clamps), lang.yml, attribute-defaults.yml loaders
  lang.rs           Phrase table + {prefix}, %1$s formatting, reply helpers
  model/
    hologram.rs     Hologram, Page, Line, LineKind, Flags, Facing, Location parsing ("world:x:y:z")
    display.rs      DisplayHologram, DisplayType, Attribute, AttributeValue, Color (rgba/hsv/chroma)
    action.rs       Action parse/serialize, ClickType, execution
    animation.rs    built-ins + custom file animations, step math
  store/
    yaml.rs         DH-compatible read/write, legacy `lines:` migration, atomic save
    repo.rs         holograms/, displays/, animations/ scanning, deferred-by-world loading
  text/
    format.rs       replacements, placeholders, colour/gradient/rainbow pass, cache
    content.rs      #ICON/#HEAD/#SMALLHEAD/#ENTITY/<HAND> parsing, item component translation
  render/
    backend.rs      trait ViewerBackend { spawn, update_text, move_to, remove, set_metadata }
    packets_backend.rs  (B) next_entity_id + packets::*
    fakes_backend.rs    (A) FakeEntity (phase 3)
    layout.rs       realignLines port, hitbox size
    session.rs      per (hologram, viewer) state, page, entity ids
  engine/
    tick.rs         Global 1-tick task, due queue, animation step
    visibility.rs   20-tick pass, join/quit/respawn/world/teleport resync
    click.rs        packet listeners + dispatch
  commands/
    spec.rs         static command table (names, aliases, args, node)
    tree.rs         builds Command trees per root alias, tab completion
    hologram.rs lines.rs pages.rs displays.rs features.rs general.rs convert.rs
  features/         damage.rs healing.rs
  convert/          cmi.rs ftholograms.rs gholo.rs holograms.rs hd.rs
  api/              events (custom event names/payloads), placeholders `%dh_*%`
  perms.rs          node registration + has(player, node) with admin/group expansion
  bungee.rs         bungeecord:main Connect writer
  sound.rs          UPPER_SNAKE -> vanilla id table (generated)
tests/              pure unit tests (command parse, formatting, actions, layout, yaml round trip), like veinminer's *_tests.rs
```

## 8. Prioritised plan

**Phase 1 - core classic holograms (MVP, releasable as 1.0.0-beta)**
1. Model + YAML store (DH-compatible), config/lang, deferred world loading.
2. Backend B text lines, per-viewer spawn/despawn, display-range, 20-tick visibility pass, join/quit/respawn/world change resync.
3. Colour pipeline (legacy, hex forms, gradients, rainbow), custom replacements, `{player}`, `{page}`, `{pages}`, PAPI via `resolve_placeholders`, update-interval/update-range, down-origin, heights, offsets.
4. Commands: `hologram`, `lines`, `pages`, `list`, `reload`, `version`, `help`; permissions with admin/group expansion; tab completion.
5. Pages (per player) and click pipeline with Interaction hitbox; actions MESSAGE, COMMAND, CONSOLE, TELEPORT, SOUND, PERMISSION, NEXT_PAGE, PREV_PAGE, PAGE, CONNECT; flags; events `click/reload/enable/disable/register/unregister`.
6. Tests: pure logic unit tests plus a manual in-server checklist.

**Phase 2 - content types and animations**
1. `#ICON`, `#HEAD`, `#SMALLHEAD`, `#ENTITY`, `<HAND>`, head textures (name/UUID/base64).
2. Animations: colors, wave, burn, typewriter, scroll, custom files, `&u`, `allow-placeholders-inside-animations`; frame precompute + shared encode.
3. Damage/healing display features and `/dh features`; line facing/align/flag/permission commands; `near`, `info`, `align`, `clone` (temp), `convert` (CMI, FutureHolograms, GHolo, Holograms, HolographicDisplays).
4. Display holograms (`/dh displays` complete, attribute system with all value types and handlers, `attribute-defaults.yml`).

**Phase 3 - polish and extras**
1. Backend A (host fakes) for static public holograms; benchmark A vs B.
2. Interpolation extras (smooth move, page transitions), per-hologram visual options for classic holograms, `%dh_*%` placeholders, profiler, update checker.
3. Rust API crate for other Soulshale plugins; docs and README; Bedrock verification.

## 9. Top risks

1. **Unknown-entity interact packets**: packet-spawned entities are unknown to the server; behaviour of the server on `interact`/`attack` for such ids (and that listeners see them before the server acts) must be proven; mitigation: cancel in the listener. **[verify]**
2. **Client entity loss**: resync correctness on respawn, world change, configuration phase, long teleports; missed cases give invisible holograms. Mitigation: periodic reconcile (cheap per-viewer "expected vs spawned" check every second) and a `/dh update` command.
3. **Geometry calibration**: text display line height, origin and hitbox width differ from armor stand name tags; users will compare to old holograms. Mitigation: calibration constants in config, in-game test pass.
4. **Per-update packet volume** with animations and many viewers (1 packet per animated line per viewer per step). Mitigation: shared pre-encoded packets, change detection, frame precompute, optional slower animation rate config.
5. **Compatibility surface**: DH syntax (colour tags, RAINBOW forms, Bukkit sound/material/entity names, NBT items, `HEADDATABASE_`) needs translation tables for MC 26.x; some items cannot map. Mitigation: warn on load, document unsupported tokens.
6. Minor: no SDK alias/permission inheritance helpers (handled in our own tree builder), 4096 fake cap if backend A is used, Bedrock translation of packet-spawned entities unverified.
