# Slint evaluation spike

Standalone evaluation crate (not part of the shipped binary): does a
Slint UI feel native enough on Windows/macOS to justify porting
SimpleChess from egui? See `../../PLAN.md` §12 history and the TODO
row in `../../TODO.md`.

## What it proves

- Standard-widget look and feel: `Button`, `ComboBox` and a separate
  About dialog window from `std-widgets.slint`.
- Chessboard with the repo's embedded PNG pieces
  (`../../assets/pieces/`), click-to-select then click-to-move with
  legal-move checking via `shakmaty` (hotseat only, no engine).
- A two-language label sample (EN/IT toggle in the top bar).

## Run

```sh
# Windows (MSVC linker tools are not installed on the reference
# machine; the GNU toolchain links fine):
CARGO_TARGET_DIR=/c/temp/slint-spike-target \
  cargo +stable-x86_64-pc-windows-gnu run --manifest-path spikes/slint-board/Cargo.toml

# macOS:
cargo run --manifest-path spikes/slint-board/Cargo.toml
```

Status 2026-12-11: builds and opens on Windows (dev profile, software
renderer); macOS run/screenshot pending on the owner's machine.

## License warning

Slint is dual-licensed (GPLv3 or a commercial license); SimpleChess
is MIT. This spike is for internal evaluation only — a real port
needs the license decision (commercial license, or accepting GPL)
recorded before any Slint binary is distributed.
