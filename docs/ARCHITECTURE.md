# Architecture

`soulshale-decentholograms` re-implements the behaviour and the file formats of DecentHolograms for
Soulshale (SDK `soulshale-plugin`, tag `v0.1.0-beta.39+mc26.4.1`). The behaviour is specified in
[FEATURES.md](FEATURES.md); what the SDK can and cannot do is in [FEASIBILITY.md](FEASIBILITY.md);
which work package owns which feature is in [FEATURES-PLAN.md](FEATURES-PLAN.md).

The original is GPL-3.0. This plugin is written from its documentation and observed behaviour only;
no code is copied. Contributors must not paste code from the original.

## 1. Principles

1. **Pure core, thin adapter.** Everything that decides something is plain Rust over plain data
   and is unit tested with mocks. The SDK is touched only in `src/lib.rs` and `src/host/*.rs`
   (the same split as `soulshale-veinminer`: `engine.rs` pure, `host.rs` SDK).
2. **Packet entities (backend B) per viewer.** Holograms are client-side display entities sent to
   single players (`ViewerBackend`). Host fakes (backend A) can implement the same trait later.
3. **DH-compatible files.** `holograms/*.yml`, `animations/*.yml`, `displays/*.yml`, `config.yml`,
   `lang.yml`, `attribute-defaults.yml` keep the original layout so servers can copy files.
4. **No `todo!()`/`unimplemented!()` in reachable code.** Unfinished pieces return
   `NotImplemented` error values or a "not implemented yet" message.
5. `#![forbid(unsafe_code)]`, edition 2024, rustc 1.99.0, `cargo clippy -- -D warnings` clean.

YAML crate: `serde_yaml_ng` 0.10 (maintained fork of `serde_yaml`; serde derives, keeps mapping order,
matches the original's block style `- lines:`). Its libyaml is a Rust translation, no C is compiled;
the DTO layer in `store/yaml.rs` is the only place that names it, so swapping to `yaml-rust2` is a
one-file change if a fully safe parser is ever required. Other crates: `serde` only. No other
dependency; the SDK provides everything else.

## 2. Module map

| Module | Kind | Purpose |
|---|---|---|
| `model/` | pure | `Hologram`, `Page`, `Line`, `LineKind`, `FlagSet`, `Facing`, `Location` (`world:x:y:z[:yaw:pitch]`), `Action`/`ClickType`/`TeleportTarget`, animation timing + custom animation, display attribute vocabulary, `PlayerId`, `Vec3` |
| `config.rs` | pure | `Config`, `Defaults`, `DisplayFeature`, `DEFAULT_CONFIG_YAML`, clamps and warnings |
| `lang.rs` | pure | phrase table `PHRASES`, `Lang` (`{prefix}`, `%1$s`), `fill` |
| `store/` | pure + std::fs | `yaml.rs` text <-> `Hologram` (incl. legacy `lines:` migration), `repo.rs` scan, deferred by world, atomic save/delete |
| `text/` | pure | `format.rs` formatter pipeline, `content.rs` `#ICON/#HEAD/#SMALLHEAD/#ENTITY` and `<HAND>` parsing |
| `render/` | pure | `backend.rs` `ViewerBackend` trait + `Meta`/`EntitySpawn`/`RecordingBackend`, `layout.rs` line offsets + hitbox, `session.rs` `SessionTable` |
| `engine/` | pure | `visibility.rs` (`should_show`, `plan_pass`, resync reasons), `tick.rs` (`TickState`, `DueQueue`), `click.rs` (`ClickIndex`, `plan_click`, `run_chain`) |
| `commands/` | pure | `spec.rs` static command table types + tables, `mod.rs` dispatcher `run(env, args)`, `features.rs`/`convert.rs`/`displays.rs` own their tables |
| `perms.rs` | pure | node table `all_nodes()`, `grants(node)`, `has(check, node)` with admin/group expansion |
| `api.rs` | pure | `ApiEvent` (custom event names + payload fields), `%dh_*%` resolver |
| `bungee.rs`, `sound.rs` | pure | `bungeecord:main` `Connect` payload, Bukkit/vanilla sound name table |
| `features.rs`, `convert.rs` | pure | `Feature` trait, `Converter` trait + `Report` |
| `contracts.rs` | pure | `HologramView`/`HologramEdit` (+ `MemoryRegistry`), `EngineControl` (+ `IdleEngine`), `PlayerDirectory` (+ `NoPlayers`), `Persist` (+ `NoPersist`) |
| `runtime.rs` | pure | `Runtime`: the shared objects and `Slot<T>` (replaceable services: core (config, lang), backend, engine, players, persist, resolver, colors, animations, items; the ones the engine shares are `Arc<Slot<..>>`), the `DisplayHub` |
| `plugin.rs` | pure + std::fs | `Core`: loads config/lang, creates folders, scans holograms, startup line |
| `host/` | **SDK** | `mod.rs` plugin value + permission registration + `register_all`; one file per adapter (below) |
| `lib.rs` | **SDK** | `ConcurrentPlugin` impl, `export_plugin!` |

Adapter files in `host/` (each has `pub fn register(load, rt: &Arc<Runtime>) -> Result<()>`;
`register_all` calls them in this order: world, players, resolver, items, packets, events, clicks,
displays, features, provider, commands; `reload.rs` is not an adapter but the `/dh reload` routine,
the animation load at start and the shutdown on disable):

| File | Work package | Adapter for |
|---|---|---|
| `world.rs` | WP1 | world load/unload events, `WorldProbe`, `Persist` implementation install |
| `resolver.rs` | WP2 | `PlaceholderResolver` over `services::resolve_placeholders` |
| `packets.rs` | WP3 | `ViewerBackend` over `packets::*`, installs into `rt.backend` |
| `events.rs` | WP4 | join/leave/respawn/teleport/world-change, 1-tick scheduler task, `EngineControl` install |
| `players.rs` | WP4 | `PlayerDirectory` over `Player::positions()` etc. |
| `clicks.rs` | WP5 | `attack`/`interact` packet listeners, click events, `ActionExecutor` |
| `commands.rs` | WP6 | command trees (one per root word) |
| `items.rs` | WP7 | `ItemResolver` over the SDK item API |
| `displays.rs` | WP9 | display holograms |
| `features.rs` | WP10 | damage/healing handlers |
| `provider.rs` | WP10 | `%dh_*%` placeholder provider, update checker |

## 3. Data flow

```
 plugin load
   Core::load(dir)            config.yml, lang.yml, folders, scan holograms/**.yml
     -> Runtime::new(core)    registry filled, slots (backend/engine/players/persist) idle
   host::register_all         adapters install real services into the slots, register events,
                              listeners, commands, services

 visibility (every 20 ticks, and at once on join/respawn/world change/teleport*)
   PlayerDirectory::snapshots()          one call: world + position of every player
   engine::visibility::plan_pass(...)    -> Vec<Planned { hologram, viewer, Show|Hide }>
   for Show:  render page (layout, text via Formatter, content types)
              ViewerBackend::next_entity_id / spawn / update          (per viewer)
              SessionTable::ensure(hologram, viewer) records ids
              ClickIndex::register(hitbox ids, ClickTarget)           (only if the page has actions)
   for Hide:  ViewerBackend::remove(ids); ClickIndex::unregister; SessionTable::remove

 refresh (1-tick task)
   TickState::advance() -> { tick, due holograms, visibility_pass }
   animations: lines with <#ANIM:..> are re-rendered every tick (frames cached per distinct text)
   due holograms: re-render lines with placeholders per viewer in update-range; send only changed
   text (SessionTable keeps last_text); TickState::reschedule(hologram, update_interval)

 click
   network thread (listener): look up entity id in ClickIndex (read lock only), packet.cancel(),
     build ClickRequest { viewer, entity_id, click: ClickType::from_input(right, sneaking), .. }
   scheduler::run_on task: engine::click::plan_click(...)  cooldown, world, 5-block X/Z, page
     -> Accepted { actions } | Rejected(reason)
   fire `decentholograms:click` (cancellable); if not cancelled: run_chain(actions, executor)
     executor: MESSAGE, COMMAND, CONSOLE, CONNECT, TELEPORT, SOUND, PERMISSION (stop), pages
     page actions -> EngineControl::show_page(viewer, hologram, page)

 command
   host/commands.rs builds Env { lang, config, has_node, sender, registry, persist, engine, players }
   commands::run(&env, "hologram create shop Hello") -> Vec<String>  (reply lines, `&` colours)
   handlers mutate the registry (HologramEdit::update), call Persist::save, then
   EngineControl::refresh(name)
```

\* teleport only with `update-visibility-on-teleport`; see `engine::visibility::forgets_sessions`.

## 4. Threading and re-entrancy rules

The plugin is `threading = "concurrent"`: handlers get `&P` and may run on different threads.

1. **State is shared through `Runtime`.** Mutable state sits behind `Mutex`/`RwLock` inside it.
   Lock order: `sessions`, then `cooldown`, then `tick`. Never hold a lock across a backend
   call, a `scheduler` call or any SDK call; copy what you need, drop the guard, then call.
2. **Packet listeners run on the network thread without plugin state or context.** They may only
   read `ClickIndex` (cloneable handle), cancel the packet and hand the work to
   `scheduler::run_on(Owner::Global, 0, ..)`. They never call `resolve_placeholders`, permission
   checks or other plugins.
3. **Handlers must not trigger nested plugin calls.** An event handler or command handler must not
   call back into the host in a way that fires another event of this plugin synchronously
   (for example `Ctx::fire` inside a `decentholograms:click` handler, `run_command` of a `/dh`
   command from an action, `Player::move_to` inside a teleport handler). Queue the follow-up with
   `scheduler::run_on(owner, 1, ..)` instead (one tick later). `COMMAND:` actions that run a player
   command, `CONSOLE:` actions and `TELEPORT:` actions are always executed from a scheduled task,
   never from inside the packet listener or an event handler.
4. **File I/O is off the hot path.** `Persist::save` serialises on the caller (cheap) and writes on a
   `scheduler::run_async` task; reads happen on load/reload only.
5. **Placeholders** (`services::resolve_placeholders`) can be slow: call them from the 1-tick task
   or a background task, only for lines that contain `%`, never from a listener.
6. **Reload** builds a new `Core` and replaces registry content; it removes all entities from all
   viewers first (`remove_entities`) and re-syncs afterwards, so no stale entity stays on a client.
7. **Entity ids** come from `server::next_entity_id` and are never reused; a respawn always takes
   fresh ids, so a click on an old id is simply unknown.

## 5. Interface contracts

Exact signatures live in the code; this section is the stable summary. A work package may add
items to files it owns but must not change a signature listed here (ask the coordinator).

**Registry** (`contracts.rs`): `HologramView { names, get(name) -> Option<Arc<Hologram>>, all, len,
is_empty }`; `HologramEdit: HologramView { insert(Hologram) -> Result<Arc<Hologram>, EditError>,
update(name, &mut dyn FnMut(&mut Hologram)) -> Result<Arc<Hologram>, EditError>, remove(name),
rename(old, new), clear }`. Snapshots are `Arc`; an edit replaces the value. `MemoryRegistry` is both
the runtime registry and the test double.

**Engine** (`contracts.rs`): `EngineControl { show_page(viewer, hologram, page0) -> Result<(),
EngineError>, page_of(viewer, hologram) -> usize, refresh(hologram), hide_everywhere(hologram),
reload() -> Result<(), EngineError> }`. WP4 implements it and installs it with `rt.engine.set(..)`.

**Persistence** (`contracts.rs`): `Persist { save(&Hologram) -> Result<(), StoreError>, delete(name) ->
Result<bool, StoreError> }`. WP1 implements it over `store::repo` and installs it with
`rt.persist.set(..)`.

**Players** (`contracts.rs`): `PlayerDirectory { name_of, find(name), online_names, snapshots }`.

**Backend** (`render/backend.rs`): `ViewerBackend { next_entity_id, spawn(viewer, &EntitySpawn),
update(viewer, id, &[Meta]), teleport(viewer, id, pos, yaw, pitch), remove(viewer, &[id]) }`, all
`&self`, `Send + Sync`, returning `Result<(), BackendError>`. `Meta` is the vocabulary of metadata
changes (text, billboard, background, text flags, line width, opacity, scale, translation,
brightness, view range, item, item context, block, interaction size, no gravity, silent, glow
colour, teleport duration). WP3 installs the real one with `rt.backend.set(..)`; others test with
`RecordingBackend`.

**Visibility** (`engine/visibility.rs`): `should_show(&Hologram, &ViewerRules, &PlayerSnapshot, &dyn
PermissionCheck) -> bool`; `plan_pass(holograms, rules_fn, players, perms, is_shown_fn) ->
Vec<Planned>`; `ResyncReason` + `forgets_sessions`.

**Tick** (`engine/tick.rs`): `TickState { advance() -> TickWork { tick, due, visibility_pass },
reschedule(hologram, interval), cancel, reset }`, `VISIBILITY_PERIOD = 20`.

**Click** (`engine/click.rs`): `ClickIndex { register(ids, &ClickTarget), unregister(ids), lookup(id) }`,
`ClickCooldown { ready, mark, forget }`, `plan_click(&ClickRequest, &ClickTarget, &Hologram,
viewer_page, &mut ClickCooldown, cooldown_ticks) -> ClickPlan`, `trait ActionExecutor { execute(viewer,
hologram, &Action) -> ActionOutcome }`, `run_chain(actions, viewer, hologram, &dyn ActionExecutor) ->
(ran, failures)`.

**Text** (`text/format.rs`): `Formatter { replacements, placeholders: &dyn PlaceholderResolver,
animations: &dyn FrameSource, colors: &dyn ColorPass, placeholders_in_animations }.format(content,
&FormatContext) -> Formatted { legacy, dynamic_placeholders, dynamic_animations }`. The result
`legacy` is `&`-code text for `Text::legacy`. Order: custom replacements, `{player}`/`{page}`/`{pages}`,
host placeholders, animations, colour pass. `text/content.rs`: `parse_content(&str) -> Content`,
`trait ItemResolver { resolve(&ItemSpec, viewer_name) -> Result<ResolvedItem, String> }`.

**Animations** (`model/animation.rs`): `step_at(tick, Timing, max_step)`, `CustomAnimation`,
`trait FrameSource { frame(&AnimationTag, tick) -> Option<String> }`.

**Commands** (`commands/mod.rs`): `run(&Env, args) -> Vec<String>`; `Env` carries lang, config,
`has_node`, `Sender`, registry, persist, engine, players. Tables: `spec::SPECS` (general, hologram,
lines, pages), `features::SPECS`, `convert::SPECS`, `displays::SPECS`; `commands::specs()` iterates
all, `commands::find(group, word)` looks one up. A group file exposes `run(env, spec, rest_words)`.

**Permissions** (`perms.rs`): `all_nodes()`, `grants(node)`, `has(&dyn Fn(&str)->bool, node)`.

**API** (`api.rs`): `ApiEvent` (names `decentholograms:click|reload|enable|disable|register|unregister`),
`resolve_placeholder(params, &Stats)`.

**Slots** (`runtime.rs`): `Slot<T: ?Sized> { new, set, get }`. The runtime holds `backend`, `engine`, `players`,
`persist`, `resolver`, `colors`, `animations`, `items`; each adapter installs its implementation in `register`
and every consumer calls `rt.<slot>.get()` per use (a cheap `Arc` clone).

**Adapters** (`host/*.rs`): `pub fn register(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()>`.

**Rendering** (`engine/render_composer.rs`): the engine's `PageComposer` is `RenderComposer`, which
calls `render::compose::compose_page` with the formatter, the item resolver, the line permission
predicate and `RenderOptions::from_config` (the `layout.*` and `click.*` keys). The engine assigns
entity ids when it spawns and diffs old and new spawns (`engine/diff.rs`) for flicker-free edits.

**Reload** (`host/reload.rs`): `/dh reload` calls `Engine::reload`: all entities are removed, the
hook re-reads `config.yml`/`lang.yml` (the core slot is replaced), the packet backend forgets its
table, `holograms/` is re-scanned, `heads.yml`, `animations/` and `displays/` are re-read, the features
are reloaded, then every viewer is synced again. The `reload` API event is fired by the 1-tick task.
`register`/`unregister`/`enable`/`disable` events come from `engine/changes.rs` (registry diff every
5 ticks, fired from the same task).

**Disable** (`lib.rs`): `host::reload::shutdown` removes every entity of the engine and of the display
engine from every viewer, then flushes queued saves.

## 6. Ownership and merge rules

Every file has exactly one owner. A work package changes only its own files (and creates new files
inside the folders/prefixes it owns). **Coordinator-only files** (changed only when a work package
reports a needed change): `Cargo.toml`, `plugin.toml`, `src/lib.rs`, `src/runtime.rs`,
`src/contracts.rs`, `src/plugin.rs`, `src/config.rs`, `src/model/mod.rs`, `src/model/location.rs`,
`src/model/flags.rs`, `src/model/facing.rs`, `src/model/hologram.rs`, `src/host/mod.rs`, `docs/ARCHITECTURE.md`, `docs/FEATURES*.md`, `docs/FEASIBILITY.md`, `README.md`, `CHANGELOG.md`,
`.github/`. A new top-level module needs a `pub mod` line in `lib.rs`: that is why every package
owns a folder or a file with `mod.rs`/submodule room already (see the table). New SDK code goes into
the package's `host/*.rs` file only. Tests live in the same file as the code (`#[cfg(test)] mod
tests`) or in `<file>_tests.rs` declared by the owning `mod.rs`.

Cross-package needs are met by the traits above, never by editing another package's file. If a
trait is not enough, report it; the coordinator changes `contracts.rs` and tells the others.

## 7. Work packages

Dependencies: WP1..WP3 are independent (they mock each other through the contracts); WP4 uses the
contracts of WP1/WP2/WP3; WP5..WP10 are independent of each other. Integration order for the
coordinator: WP1, WP2, WP3, WP4, WP5, WP6, then WP7..WP10.

All packages: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, no new
dependencies without asking, no `unwrap()` on user input, no `todo!()`.

| WP | Title | Owned files |
|---|---|---|
| WP1 | YAML store, repo, deferred loading, migration, reload | `src/store/**`, `src/host/world.rs` |
| WP2 | Text pipeline | `src/text/mod.rs`, `src/text/format.rs`, `src/text/color.rs`, `src/text/cache.rs`, `src/text/replace.rs`, `src/host/resolver.rs` |
| WP3 | Render backend B, layout, sessions | `src/render/**`, `src/host/packets.rs` |
| WP4 | Engine: tick, visibility, join/quit/respawn/world resync, pages per player | `src/engine/mod.rs`, `src/engine/tick.rs`, `src/engine/visibility.rs`, new `src/engine/*.rs` (not `click*`), `src/host/events.rs`, `src/host/players.rs` |
| WP5 | Click pipeline, actions, CONNECT, sounds, events | `src/engine/click.rs`, `src/engine/click/**`, `src/model/action.rs`, `src/bungee.rs`, `src/sound.rs`, `src/host/clicks.rs` |
| WP6 | Commands (general, hologram, lines, pages), tab completion, permissions, lang | `src/commands/mod.rs`, `src/commands/spec.rs`, new `src/commands/*.rs` except `displays.rs`, `features.rs`, `convert.rs`; `src/perms.rs`, `src/lang.rs`, `src/host/commands.rs` |
| WP7 | Content types | `src/text/content.rs`, `src/text/content/**`, `src/host/items.rs` |
| WP8 | Animations | `src/model/animation.rs`, `src/model/animation/**` |
| WP9 | Display holograms | `src/model/display.rs`, `src/model/display/**`, `src/commands/displays.rs`, `src/host/displays.rs` |
| WP10 | Features, converters, `%dh_*%`, update checker, profiler, user docs | `src/features.rs`, `src/convert.rs`, `src/convert/**`, `src/api.rs`, `src/commands/features.rs`, `src/commands/convert.rs`, `src/host/features.rs`, `src/host/provider.rs` |

### WP1: YAML store, repo, deferred loading, migration, reload

- **Implements:** `Persist` (file-backed `FilePersist` in `store/service.rs`), `WorldProbe` over the SDK,
  the reload routine (`store::reload`: scan, replace registry content), world-load handling
  (`repo::load_deferred` then registry insert + engine refresh).
- **Spec:** FEATURES 4 (all of 4.1 to 4.3 for classic and animations files; display files are WP9),
  11 (World unload/load, persistence), 18.
- **Details:** save every mutation on `run_async` with coalescing (latest value per name wins);
  `temp` holograms never saved; `/dh reload` equals `Core::load` + registry swap; world UUID in
  `location` accepted; unknown/extra keys of a file are kept when re-saving (round trip a
  `serde_yaml_ng::Mapping` of unknown keys); world unload disables holograms of that world with cause
  `WORLD_UNLOAD` and world load re-enables them; legacy `lines:` migration writes the new layout on
  the next save.
- **Acceptance:** loads every example in FEATURES 4; a hand-written DH file survives load + save
  with identical semantic content; deferred files appear after the world is reported loaded;
  concurrent saves of one hologram never produce a torn file.
- **Tests:** round trips with unknown keys, legacy migration, deferred loading with a fake probe,
  atomic write under repeated saves, duplicate names, broken YAML, huge files, `UTF-8` content with
  `:` and `#`.

### WP2: Text pipeline

- **Implements:** `ColorPass` (`FullColors`: `&0-&f`, `&k-&o`, `&r`, `#rrggbb`, `&#rrggbb`,
  `<#rrggbb>`, `{#rrggbb}`, gradients `<#a>text</#b>`, `<RAINBOW<n>>`/`<RAINBOW:n>`, `&u`), the LRU
  cache sized by `defaults.lru-cache-size`, `PlaceholderResolver` over
  `services::resolve_placeholders` (`host/resolver.rs`), `{player}`/`{page}`/`{pages}`, detection of
  `containsPlaceholders`/`containsAnimations` (already present), replacements.
- **Spec:** FEATURES 5.1, 7, the processing order of 5, 3 (`custom-replacements`, `lru-cache-size`).
- **Details:** the output is `&`-code text that `Text::legacy` reads (explicit `&#rrggbb` per
  character for gradients and rainbow); colour/format codes inside gradient bodies are stripped
  for the computation and the format codes re-applied per character; `DISABLE_PLACEHOLDERS` skips
  built-ins and host placeholders; resolver exceptions keep the original text.
- **Acceptance:** golden tests for each syntax of 5.1; the cache returns the same string and
  respects its size; a line without placeholders is formatted once.
- **Tests:** table tests per syntax, nested/unterminated tags, unicode, very long lines, cache
  eviction, flags, order-of-operations cases (replacement before placeholder).

### WP3: Render backend B, layout, sessions

- **Implements:** `ViewerBackend` over `packets::add_entity/entity_data/teleport_entity/
  remove_entities` and `server::next_entity_id` (`host/packets.rs`); pure composition in
  `render/compose.rs`: `Hologram + page + FormatContext -> Vec<EntitySpawn>` for text lines
  (`text_display`, billboard center, default background alpha 64, line width), hitbox
  (`interaction`), line pitch calibration (`layout.text-line-height-factor` read from config via a
  parameter, not a new config key: ask the coordinator to add the key); realign on edits;
  per-viewer session bookkeeping (`SessionTable`), diffing of text (`last_text`), `encode()` once and
  `network::send` to many viewers for identical payloads.
- **Spec:** FEATURES 11 (down origin, line position, realign), 9.5 (hitbox, replaced by one
  `interaction` entity per page), FEASIBILITY 1 rows 1-5, 7, 10, 3, 6.
- **Acceptance:** composing a three-line page yields three text spawns + one hitbox at the layout
  offsets; changing one line yields exactly one `update`; down-origin and facing cases are correct;
  `RecordingBackend` tests cover spawn, update, teleport (move), remove.
- **Tests:** layout properties (monotonic offsets, down-origin symmetry), diffing, hitbox size from
  heights, empty pages, entity-id uniqueness.
- **Risk to verify in game:** interaction metadata indices, text line pitch, Bedrock translation.

### WP4: Engine

- **Implements:** `EngineControl` (`show_page`, `page_of`, `refresh`, `hide_everywhere`, `reload`),
  the orchestration that runs `plan_pass`, applies `Planned` through the backend and sessions,
  per-player pages, the 1-tick task (`TickState`), update-range/update-interval handling,
  join/quit/respawn/world-change/teleport resync (`ResyncReason`, `forgets_sessions`), per-hologram
  viewer rules (`ViewerRules`: default visible, show/hide lists), `PlayerDirectory` over the SDK
  (`host/players.rs`), event handlers (`host/events.rs`): `PLAYER_JOIN`, `PLAYER_LEAVE`,
  `PLAYER_RESPAWN`, `PLAYER_CHANGE_WORLD`, `PLAYER_TELEPORT`.
- **Spec:** FEATURES 10, 11, 16 (performance), 1.3 `update`, `near` helpers (`distance`).
- **Details:** a periodic reconcile (once a second: expected vs spawned per viewer) heals missed
  resyncs; `Player::positions()` is called once per pass; permission results cached per pass;
  engine code is pure over `ViewerBackend` + `PlayerDirectory` + `HologramView`, so it is tested with
  `RecordingBackend` and a fake directory.
- **Acceptance:** join spawns in-range holograms once; walking out of range removes them; respawn
  and world change respawn them with fresh ids; page switching is per player; disabled holograms
  never spawn; update interval changes only the due holograms.
- **Tests:** scripted scenarios with fake players moving through ranges, hide/show lists, permission
  toggling, page switching, reload with viewers present.

### WP5: Click pipeline, actions, CONNECT, sounds, events

- **Implements:** the `attack`/`interact` listeners (`host/clicks.rs`, `network::packet_id`,
  `network::listen`), `ActionExecutor` over the SDK, `decentholograms:click` firing with cancel,
  `Action` execution: `MESSAGE`, `COMMAND`, `CONSOLE`, `CONNECT` (`bungee::connect_payload` +
  `Player::plugin_message(bungee::CHANNEL, ..)`), `TELEPORT`, `SOUND` (`SoundTable` filled from the
  host's `sound_event` names), `PERMISSION`, `NEXT_PAGE`/`PREV_PAGE`/`PAGE` through
  `EngineControl`, `NONE`; API events `reload/enable/disable/register/unregister` helpers.
- **Spec:** FEATURES 9 (all), 15 (events), FEASIBILITY 5.
- **Details:** accept only `hand == main hand`; sneaking from the interact flag or a tracked sneak
  set for attacks; `{player}` and host placeholders in MESSAGE/COMMAND/CONSOLE; follow the
  threading rules of section 4 (no nested calls, actions run from a scheduled task).
- **Acceptance:** golden `Action` round trips for every type; chain stops on `PERMISSION` failure and
  failing `TELEPORT`; cooldown and distance checks as specified; BungeeCord payload byte-exact.
- **Tests:** `plan_click` matrix (already started), `run_chain` with a recording executor, sound name
  resolution, `COMMAND` chat vs command split, placeholder replacement in actions.

### WP6: Commands

- **Implements:** the tables and handlers of `/dh` general (`version`, `help`, `reload`, `list`),
  hologram (`create`, `delete`, `clone`, `rename`, `enable`, `disable`, `info`, `lines`, `move`,
  `movehere`, `teleport`, `center`, `align`, `near`, `update`, `downorigin`, `setfacing`,
  `setdisplayrange`, `setupdaterange`, `setupdateinterval`, `setpermission`, `addflag`,
  `removeflag`), lines, pages (incl. `addaction`, `removeaction`, `clearactions`, `switch`), tab
  completion sources (`ArgKind` to suggestions), pagination, validation messages, permission
  checks with admin/group expansion, `lang.rs` additions, the SDK tree builder (`host/commands.rs`:
  one tree per root, one literal node per sub command alias, `requires` left off the tree and the
  rule `dh.admin OR node` applied in the handler).
- **Spec:** FEATURES 1.1, 1.3, 1.4, 1.5, 2, 17, 18.
- **Details:** `create` flags `-l:world:x:y:z` and `--center`, `<HAND>` replacement (inventory
  access is an adapter query behind a trait added to `Env` by the coordinator), `temp` clone, ranges
  and clamps of section 18, `%1$s` messages exactly per `lang.rs` keys.
- **Acceptance:** every command of the tables works against `MemoryRegistry` + `NoPersist` with the
  exact messages; each mutation calls `Persist::save` and `EngineControl::refresh`; tab completion
  suggests only what the sender may use.
- **Tests:** per-command success and each error path, permission matrix (admin, group, leaf, none),
  console restrictions, name validation, page/line index bounds, swap-self cases.

### WP7: Content types

- **Implements:** `ItemResolver` over the SDK item API (`host/items.rs`): `#ICON`
  (`minecraft:item` entity via `Meta::Item`, `no_gravity`), `#HEAD`/`#SMALLHEAD` (`item_display`
  context HEAD, scale), `#ENTITY` (mob table, blacklist completed from the original's list, sizes
  from `EntityTypeInfo`), `<HAND>` item to content text, head textures (name, UUID, Base64,
  `{player}`, `HEADDATABASE_<id>` via optional `heads.yml`), NBT string translation (`display.color`,
  `CustomModelData`, enchantments, `Unbreakable`) into components, Bukkit material and entity names
  to vanilla ids, tab-completion lists.
- **Spec:** FEATURES 5 (table and details), 1.3 `create <HAND>`.
- **Acceptance:** every example of FEATURES 5 parses and resolves or reports an actionable warning;
  unsupported tokens log once and fall back to stone/placeholder head.
- **Tests:** table tests for materials/entities, NBT translation, head value classification,
  blacklist, default heights.

### WP8: Animations

- **Implements:** `FrameSource` for the built-ins (`colors`/`colours`, `wave`, `burn`, `typewriter`,
  `scroll`) and the custom files (`animations/*.yml`, `animation_` prefix stripped, `{text}`),
  `&u`/`<#ANIM:colors>` rainbow, frame precompute and sharing per distinct (name, args, body),
  step math (`step_at`, existing), `allow-placeholders-inside-animations`.
- **Spec:** FEATURES 6, 4.3.
- **Details:** colour and format codes of the body are stripped for the computation and the special
  codes re-applied per frame; frames are deterministic in `(tick, text, args)`, so the engine shares
  one encode per distinct frame.
- **Acceptance:** golden frame sequences for every built-in with default and custom args; custom
  file hot reload on `/dh reload`; unknown animation leaves the tag unchanged.
- **Tests:** frame tables per animation over a full period, pause behaviour, unicode bodies, empty
  body, argument parsing (`:a,b`), step math properties.

### WP9: Display holograms

- **Implements:** the YAML form of `displays/*.yml` (`model/display/yaml.rs`), value parsers and
  validators for all 19 attributes and the colour command syntax (`RGB`, `RGBA`, `HEX`, `HEXA`,
  `HSV`, `HSVA`, named, `CHROMA`), `attribute-defaults.yml`, the mapping attribute -> `Meta`
  (`model/display/meta.rs`), the registry/engine side for displays (own small registry in the same
  folder), `commands/displays.rs` (all of FEATURES 1.6 with tab completion per attribute), the
  adapter `host/displays.rs` (spawn/refresh/visibility using `ViewerBackend`, display range 256).
- **Spec:** FEATURES 1.6, 4.2, 12, 11 (Display holograms row).
- **Acceptance:** every attribute round trips through YAML and command text; constraints of FEATURES
  12 are enforced with the `display.attribute.*` messages; `reset-attribute` restores the defaults
  file; each display kind spawns the right entity with the right metadata.
- **Tests:** per-attribute parse/validate/serialize tables, colour formats, chroma animation steps,
  command paths, attribute defaults merge.

### WP10: Features, converters, placeholders, update checker, docs

- **Implements:** `damage_display` and `healing_display` (`Feature` trait, `host/features.rs` on
  `EntityDamage`/`EntityRegainHealth`, temporary lines through the registry with a lifetime,
  critical-hit rule), `commands/features.rs`, the five converters (`convert/cmi.rs`,
  `ftholograms.rs`, `gholo.rs`, `holograms.rs`, `hd.rs`) with `Report` counters and
  `commands/convert.rs`, `%dh_*%` provider (`api.rs` + `host/provider.rs`: `count`, `version`, plus
  `page_<hologram>` and `enabled_<hologram>` for the clicked viewer), update checker (GitHub
  releases over HTTP on `run_async`, message to `dh.admin` on join), optional profiler (`/dh profiler`,
  needs `Group::Profiler` from the coordinator), user documentation (`docs/COMMANDS.md`,
  `docs/CONFIG.md`, `docs/PERMISSIONS.md`, `docs/PLACEHOLDERS.md`, `docs/MIGRATION.md`).
- **Spec:** FEATURES 1.2, 13, 14, 15, 7 (`{damage}`, `{heal}`), 1.1 (`convert`, `profiler`).
- **Acceptance:** each converter turns a recorded real-world sample file into holograms with the
  documented rewrites and the exact counters; features obey `config.yml` and toggle at runtime.
- **Tests:** converter sample files (inline strings), number formatting, critical-hit predicate over
  a state struct, placeholder resolver, update-checker version comparison.

## 8. Test conventions

- Pure modules: unit tests in the file; scenario tests with mocks (`RecordingBackend`,
  `MemoryRegistry`, fake `PlayerDirectory`, closure permission checks).
- No test starts a server or touches anything outside `std::env::temp_dir()`.
- Edge tests in the veinminer style (`<module>_edge_tests.rs`, declared by the owning `mod.rs`) for
  parsing and boundary cases.
- One manual in-server checklist, `docs/testing/LIVE-TEST.md` (see `docs/testing/INDEX.md`), covers what
  mocks cannot: entity metadata, hitboxes, respawn handling, Bedrock, performance with many viewers.

## Web editor (`src/editor/`)

The editor is a page of Soul2Web (`soul2web-api`, tag `v0.2.1`), which does the login, the
permission of the page, the HTTP and the limits. `/dh editor` is a normal command whose reply
`Reply::OpenEditor` the host answers with `soul2web_api::send_editor`. The whole `editor` module is
pure `std` behind the `editor::Backend` trait and is tested with a fake host and plain requests
(`editor/testing.rs`, no sockets). The SDK is touched only in `host/web.rs`, which implements
`Backend`, registers the page files and the routes with `load.web(...)`, turns Soul2Web's request into
an `editor::http::Request` and back, and runs the jobs the web threads queue on the 1-tick task, so
every change is applied on the server thread (`editor::apply`, with the validation, edit lock, save
and engine refresh of the commands). The same task looks at the revision twice a second while
somebody watches and sends it on the live channel `dh` (`Live::retain_event`); the browser then
asks `api/poll`, which never waits (a web handler must not hold one of Soul2Web's 4 lanes for
25 seconds). Revisions are found by comparing the `Arc` snapshots of the registry
(`editor::revisions`), so changes by commands and reloads are seen too. The contract is
[EDITOR-API.md](EDITOR-API.md).
