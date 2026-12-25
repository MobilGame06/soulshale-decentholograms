# soulshale-decentholograms

Holograms for [Soulshale](https://github.com/hthoene/soulshale), written in Rust. A re-implementation
of the behaviour and the file formats of
[DecentHolograms](https://github.com/DecentSoftware-eu/DecentHolograms): classic multi-page
holograms with clickable actions, line types, colours, gradients, animations, placeholders,
per-player visibility and pages, display-entity holograms with attributes, damage and healing
displays and converters from other hologram plugins.

This is an unofficial port for Soulshale. It is not affiliated with or endorsed by the DecentHolograms
authors. It was written in Rust from the public documentation and from reading the source of the
original to match its behaviour. Parts of it follow the original closely: command and message texts
(`lang.yml`), the command descriptions, the animation arithmetic and the file formats. It is therefore
treated as a derivative work and licensed under the **GPL-3.0**, like the original. See
[NOTICE](NOTICE).

## Web editor

`/dh editor` gives you a link to a browser editor for holograms (like the LuckPerms editor): all
holograms, pages, lines, actions and flags in one page, saved as one batch that is checked by the
same rules and permissions as the commands. The editor is a page of
[Soul2Web](https://github.com/megapanelcloud/soul2web), the shared web interface of Soulshale
plugins (0.2.1 or newer): **put Soul2Web into `plugins/` to use it**. Soul2Web owns the login (`/web`
or the one-time link of `/dh editor`), the address and the port: by default it listens on
`127.0.0.1:7160`, so only the server's own machine can open it; for other machines use a reverse
proxy with HTTPS (see its [SETUP](https://github.com/megapanelcloud/soul2web/blob/main/docs/SETUP.md)).
Without Soul2Web the editor is off: the log says so once, `/dh editor` tells you that it needs
Soul2Web, and everything else works as before. Settings: `editor:` in `config.yml`. See
[docs/EDITOR.md](docs/EDITOR.md), [docs/COMMANDS.md](docs/COMMANDS.md) and
[docs/EDITOR-API.md](docs/EDITOR-API.md).

The editor preview draws items, heads and mobs with the Minecraft client resources. These are
downloaded from Mojang on first use (or read from a client jar you provide), are not distributed
with this plugin and are subject to the Minecraft EULA; `editor.assets: false` switches that off.

## Status: 1.0.0

Everything described in [docs/FEATURES.md](docs/FEATURES.md) is implemented and covered by 1200+ unit
tests (file formats, text pipeline, animations, layout, visibility, clicks and actions, every command
with its messages and permissions, display attributes, features, converters, packet encoding). It was
also run on live Soulshale servers with headless test clients (spawning, metadata, clicks, resync
after respawn, world change and relog, permissions, performance).

What a headless client cannot judge is how it looks: line spacing, background, icon spin, head
centring and mob pose. Tune the spacing with `layout.text-line-height-factor` and
`layout.text-y-offset` in `config.yml` if it differs from what you expect. Bedrock translation,
`CONNECT` behind a real proxy and the converters other than HolographicDisplays are untested.
The checklist is in [docs/testing/LIVE-TEST.md](docs/testing/LIVE-TEST.md); known gaps are in
[docs/FEATURES-PLAN.md](docs/FEATURES-PLAN.md). Requires a Soulshale server with SDK
`0.1.0-beta.39` or newer (Minecraft `26.4.1`, plugin API `1.0`).

## Install

Download the `.soul` file of a release, put it in `plugins/` and start the server once. The plugin
writes `config.yml`, `lang.yml` and the folders `holograms/`, `displays/` and `animations/`. Copy
DecentHolograms files into `holograms/` to import them, or use `/dh convert`. Try `/dh version`,
`/dh create test Hello` and `/dh help`; all commands are listed in [docs/COMMANDS.md](docs/COMMANDS.md).

The update checker is off by default (it would use the system `curl`); see
[docs/CONFIG.md](docs/CONFIG.md).

## Build

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Rust 1.99.0 (see `rust-toolchain.toml`), edition 2024. The plugin is a `cdylib`; the release
workflow builds it for Linux (x86_64, aarch64), Windows (x86_64) and macOS (aarch64, x86_64) and
publishes a `.soul` package on a `v*` tag.

## Documentation

- [docs/COMMANDS.md](docs/COMMANDS.md), [docs/CONFIG.md](docs/CONFIG.md),
  [docs/PERMISSIONS.md](docs/PERMISSIONS.md), [docs/PLACEHOLDERS.md](docs/PLACEHOLDERS.md),
  [docs/FILES.md](docs/FILES.md), [docs/FAQ.md](docs/FAQ.md): user documentation.
- [docs/EDITOR-API.md](docs/EDITOR-API.md): the HTTP contract of the web editor.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): module map, data flow, threading rules, contracts.
- [docs/FEATURES.md](docs/FEATURES.md): the behaviour specification.
- [docs/FEASIBILITY.md](docs/FEASIBILITY.md): what the SDK can do, risks (**[verify]** items).
- [docs/FEATURES-PLAN.md](docs/FEATURES-PLAN.md): every feature with its status.
- [docs/testing/INDEX.md](docs/testing/INDEX.md): test strategy and the live checklist.
- [CHANGELOG.md](CHANGELOG.md)

## License

GPL-3.0-only, see [LICENSE](LICENSE). The original DecentHolograms is
Copyright (C) DecentSoftware and contributors, also GPL-3.0; see [NOTICE](NOTICE) for what this plugin
takes from it. Source code of every release is in this repository.
