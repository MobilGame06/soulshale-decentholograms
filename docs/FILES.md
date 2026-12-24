# Files

Data folder `plugins/soulshale-decentholograms/` (the layout of DecentHolograms, so files can be
copied over).

| Path | Content |
|---|---|
| `config.yml` | settings, see [CONFIG.md](CONFIG.md) |
| `lang.yml` | messages; `{prefix}` and `%1$s` arguments; missing keys use the built-in text |
| `holograms/**.yml` | one classic hologram per file, name = file name, subfolders allowed |
| `displays/*.yml` | one display hologram per file |
| `animations/*.yml` | custom animations (`speed`, `pause`, `steps` with `{text}`) |
| `attribute-defaults.yml` | defaults of display attributes |

A hologram file:

```yaml
location: world:0.500:100.0:0.500
enabled: true
permission: some.node        # optional
flags: [DISABLE_ACTIONS]     # optional
display-range: 48
update-range: 48
update-interval: 20
facing: 0.0
down-origin: false
pages:
- lines:
  - content: "Line"
    height: 0.3
  actions:
    LEFT: ["MESSAGE:hi"]
```

Files are written atomically. Temporary holograms (`/dh hologram clone ... temp`, the damage and
healing displays) are never saved. A file of a world that is not loaded waits for the world.
The plugin reads the other plugins' files only for `/dh convert`, never writes them.
