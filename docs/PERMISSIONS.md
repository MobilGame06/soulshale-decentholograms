# Permissions

A command runs when the sender has `dh.admin`, or the command's node, or a group node above it
(`dh.command` for all, `dh.command.<group>` for a group). The console may do everything.

| Node | Default | Grants |
|---|---|---|
| `dh.admin` | op | everything |
| `dh.default` | everyone | `/dh` and `/dh version` |
| `dh.command` | op | all command nodes |
| `dh.command.version`, `dh.command.decentholograms` | everyone | version |
| `dh.command.reload`, `.list`, `.help`, `.convert`, `.editor` | op | the single commands |
| `dh.command.features[.list\|info\|enable\|disable\|reload\|help]` | op | `/dh features` |
| `dh.command.profiler[.help\|start\|stop\|reset\|stats]` | op | `/dh profiler` |
| `dh.command.holograms[...]`, `dh.command.lines[...]`, `dh.command.pages[...]`, `dh.command.displays[...]` | op | the hologram commands (see FEATURES.md section 2) |

Both spellings `dh.command.holograms.*` (plugin file of the original) and `dh.command.hologram.*`
(wiki) are registered and accepted. Granting `dh.command.features` grants all its sub nodes.

Not command nodes, free to choose: the `permission` of a hologram or a line (who sees it) and the
`PERMISSION:<node>` click action (stops the action chain without the node).

`/dh convert` writes holograms and reads a file from the server's disk: give
`dh.command.convert` only to trusted admins.

`/dh editor` (node `dh.command.editor`) opens the web editor. The editor then applies each change
against the permissions of the session owner at that moment, using the nodes of the equivalent
commands (`dh.command.holograms.create`, `.delete`, `.rename`, `.clone`, `.enable`, `.disable`,
`.move`, `.setfacing`, ..., `dh.command.lines.*`, `dh.command.pages.*`); see
[COMMANDS.md](COMMANDS.md#dh-editor). Give `dh.command.editor` only to people who may edit
holograms: the link works like a login for as long as the Soul2Web session lives. Soul2Web
checks `soul2web.use` and `dh.command.editor` itself, by the exact node (a user who only has
`dh.admin` or `dh.command` is let in by the command but not by Soul2Web: give the node itself).
