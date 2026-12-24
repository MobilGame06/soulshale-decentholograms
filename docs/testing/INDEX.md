# Testing

## Automated (no server)

`cargo test` runs the unit tests (about 770). They cover every pure module with mocks:
`RecordingBackend` for packets, `MemoryRegistry`, fake player directories and scratch folders under
the system temp folder. No test starts a server or touches anything else. The SDK adapter files in
`src/host/` are thin and are covered only where they hold pure helpers (the packet encoding is
compared with the SDK's own setters).

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo build --release` must be
clean before every release.

## Manual (needs a server)

- [LIVE-TEST.md](LIVE-TEST.md): the one ordered checklist for a live session with a headless bot and
  a real client. It merges the checklists of the former work packages (store and persistence, render
  backend, commands) and adds clicks, text, animations, pages, reload, displays, features,
  converters and performance. Items marked **[verify]** are the assumptions of
  [../FEASIBILITY.md](../FEASIBILITY.md) that only a live run can settle.
