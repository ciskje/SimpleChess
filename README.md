# SimpleChess

Offline Rust chess program (eframe/egui + shakmaty). Play against a
built-in engine (mouse, trackpad click or drag), study positions with
hints and live engine thinking, or pit two engines written by
different AIs against each other — everything runs locally, with no
external engine and no internet (the only socket is the local/LAN
feedback command port, see below).

Built-in engines (registered in `src/engines/`):

| id | Engine | Notes |
|---|---|---|
| `ember` | Ember (Muse Ember) | Baseline alpha-beta + quiescence + piece-square tables |
| `random` | Random | Seeded random legal moves, for tests/smoke matches |

The **Qwen4** engine is intentionally not implemented yet: its source
(`src/engines/qwen4.rs`) is empty and unregistered, pending a blind,
from-scratch implementation by Qwen4 from [`QWEN4_SPEC.md`](QWEN4_SPEC.md)
(isolation rules there: no reading other engines' implementations).
It will appear in the selectors only after delivery + conformance.

## Build and run

```sh
./run.sh           # launch (release build on SSD scratch, args forwarded)
./run.sh --selfcheck
./run.sh --match ember random --games 2 --depth 3

cargo build        # dev build
cargo run          # opens the window (play vs the selected engine)
cargo test         # unit suite
```

## Windows

Rust-only prerequisites on a Windows machine: [rustup](https://rustup.rs)
and the Microsoft C++ Build Tools (MSVC linker). Then:

```bat
run.bat                 :: opens the window
run.bat --selfcheck     :: headless checks
run.bat --match ember random --games 2 --depth 3
```

The native system menu bar is macOS-only (muda); Windows uses the
in-window egui menu bar. Cross-checked from macOS with
`cargo check --target x86_64-pc-windows-msvc` (0 warnings); linking
and running on a real Windows machine is still pending — the first
`run.bat` there is the check.

## Feedback port (inspect a running game)

While the window is open, the program continuously exposes its state
for external analysis — all local (files plus the LAN socket below),
never the internet:

- **State snapshot** — `<data-dir>/state.json`, rewritten on every
  change (macOS: `~/Library/Application Support/SimpleChess/state.json`):
  FEN, mode, history, candidates/eval/depth, pending searches, match
  standings, settings.
- **Saved games** — File → Save game… / Load game… (Cmd/Ctrl+Shift+S)
  stores JSON games in `<data-dir>/games/` (start FEN + move history +
  settings; loading rebuilds the board and the undo stack).
- **Log file** — `<data-dir>/logs/simplechess-YYYY-MM-DD.log`: startup,
  moves (UCI+FEN), engine choices, analysis results, match results,
  errors. Tail it live to follow a game.
- **Console** — `./run.sh --console` accepts stdin commands printed
  back on stdout: `state`, `fen`, `board`, `moves`, `eval`, `engines`,
  `settings`, `log`, `new`, `undo`, `hint`, `mode vs`, `load <FEN>`,
  `matchengines ember random`, `startmatch`, `stopmatch`, `quit`.
- **TCP command port** — GUI launches listen on `127.0.0.1:8765` by
  default (localhost only; same commands, `SimpleChess> ` prompt).
  Expose it on your LAN explicitly with `--port 0.0.0.0:8765`:

  ```sh
  nc <this-machine-ip> 8765
  SimpleChess> fen
  rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1
  SimpleChess> state
  ```

  Anyone who can reach the port can drive the app — localhost is the
  default; LAN binding is opt-in (`--port 0.0.0.0:8765`), and
  `./run.sh --port off` disables it entirely. A port already taken
  (e.g. a second instance) shows an error dialog at startup.

Overrides: `SIMPLECHESS_LOG=off|stderr|path`, `SIMPLECHESS_STATE_FILE=off|path`.

## Headless CLI

```sh
cargo run --release -- --selfcheck
cargo run --release -- --diag                       # per-engine bench (depth 3)
cargo run --release -- --match ember random --games 2 --depth 3
cargo run --release -- --match random ember --games 1 --depth 1 --out match.pgn
```

`--match` plays both colors in alternating games under identical
budgets, prints standings, and emits PGN (engine ids+versions, seed
and budget in the headers).

## Docs

- `PLAN.md` — product blueprint (behavior, engine, match runner)
- `AGENTS.md` — development rules (menus, EFIGS languages, X.Y.Z.B
  versioning, tests, feedback loop)
- `TODO.md` / `CHANGELOG.md` / `QUESTIONS.md` — change tracking

Current version: `0.2.0.0` (in development). See `src/version.rs`.
