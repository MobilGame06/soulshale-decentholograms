# Placeholders

## Used inside holograms

| Form | Meaning |
|---|---|
| `{player}` | name of the viewing player (also in `MESSAGE`, `COMMAND`, `CONSOLE` actions) |
| `{page}`, `{pages}` | page number (1-based) and page count of the line's hologram |
| `%identifier_params%` | any placeholder of another provider, resolved per viewer on every update |
| `{damage}`, `{heal}` | only in `damage-display` / `healing-display` appearance |
| `{text}` | only in custom animation steps |

Lines without placeholders are rendered once. `DISABLE_PLACEHOLDERS` skips all of them,
`DISABLE_UPDATING` stops refreshing.

## Provided by this plugin: `%dh_*%`

The namespace is `dh`. Hologram names may contain `_`; the name is everything after the keyword
and is matched exactly first, then ignoring case.

| Placeholder | Result |
|---|---|
| `%dh_count%` | number of holograms |
| `%dh_enabled_count%` | number of enabled holograms |
| `%dh_version%` | plugin version |
| `%dh_exists_<hologram>%` | `true` or `false` |
| `%dh_enabled_<hologram>%` | `true` or `false` |
| `%dh_pages_<hologram>%` | page count |
| `%dh_lines_<hologram>%` | lines on all pages |
| `%dh_world_<hologram>%` | world name |
| `%dh_page_<hologram>%` | page (1-based) the asking player sees; needs a player |

An unknown keyword or hologram, and `page_` without a player, leave the placeholder as written
(`exists_` answers `false`). The original DecentHolograms provides no placeholders; these are an
addition.
