# SimpleChess

An offline desktop chess program written in Rust (Slint default
window, egui fallback; shakmaty for chess rules).
Play against the built-in engines, study positions with a coach and live
analysis, or pit two engines written by different AIs against each other
in matches — everything runs locally: no external engine, no internet
(the only socket is the optional local feedback command port, below).

![SimpleChess main window](screenshots/main-window.png)

## What it does

- **Play vs engine** — 5 difficulty levels; click/tap or drag to move
  (mouse and trackpad), promotion picker, undo, board flip, FEN load,
  save/load games (File menu).
- **Engine vs engine matches** — pick a pair of engines and a length
  (preset 2–128 games), depth or time budget; colors alternate every game
  (shown in the panel), each game starts from a seeded opening-book line
  so deterministic engines don't replay identical games, a green arrow
  marks the move just played, and the panel shows live standings plus a
  cumulative score-by-game chart. Exportable PGN with engine ids/versions,
  seed and budget in the headers.
- **Study aids** — evaluation bar beside the board, top-3 lines with live
  engine thinking, Hint arrow, automatic analysis, and a coach that
  classifies your moves (Best/Good/Inaccuracy/Mistake/Blunder, naming the
  best move and facts like captures and checks), hanging-piece markers
  with a clickable list, opening names and material/captures summary.
- **Analysis & two-player modes**, menu bar with checkable persisted
  state (native macOS menu in the egui fallback), shortcuts
  (Cmd/Ctrl+N/O/S/Shift+S/Z, F1 About), status bar,
  and a five-language interface (English, Français, Italiano, Deutsch,
  Español) selectable live in View → Language.
- **100% offline at runtime** — engines run in-process; the single
  allowed socket is the feedback command port (localhost by default).

## Engines

Built-in engines are registered in `src/engines/` behind one trait
(`ChessEngine`), split into `multicore/` (parallel, shown with a ⚡
suffix in the UI) and `singlecore/` folders — single-core twins show
the same base name without the marker; runs are identical-budget and
reproducible from the match seed (rows in UI selector order):

| id | Engine | Notes |
|---|---|---|
| `ember` | Ember (Muse Ember) | Baseline alpha-beta + quiescence + piece-square tables |
| `qwen4` | Qwen4 | Own alpha-beta + quiescence + piece-square tables, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) (that spec file forbids reading other engines' implementations) |
| `qwen4sc` | Qwen4 | Single-core twin of `qwen4` (same name, no ⚡): own negamax + quiescence + piece-square tables, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `qwen4mxfp8sc` | Qwen4-MXFP8 | Single-core engine: negamax + quiescence + killer/history ordering + late-move reduction, rich tapered positional evaluation, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `deepseek` | DeepSeek | Own negamax + quiescence + killer/history ordering and pawn-structure eval, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `deepseek1214` | DeepSeek 1214 | Positional-evaluation engine: tapered PSTs, pawn structure, king safety, mobility, outposts, rook files; deterministic parallel full-window root split |
| `deepseek1214sc` | DeepSeek 1214 | Single-core derivation of `deepseek1214` (same evaluation/search, `multicore: false`; no ⚡ in the UI) |
| `argon` | Argon | Own PVS negamax + quiescence + killer/history ordering and tapered pawn-structure eval, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `spark` | Spark | Parallel multi-core root search (deterministic merge), PVS + LMR, tapered PeSTO-style evaluation, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `sparksc` | Spark | Single-core derivation of `spark` (same name, no ⚡; sequential search, `multicore: false`) |
| `orion` | Orion | Parallel full-window root search, capture/check-evasion quiescence, material + piece-square evaluation, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `glimmer` | Glimmer | Multi-core alpha-beta + quiescence + tapered positional eval (pawn structure, passers, outposts, rook files, king shelter), written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `glimmersc` | Glimmer | Single-core twin of `glimmer` (same name, no ⚡; sequential search, `multicore: false`) |
| `mistral5nano` | Mistral 5 Nano | Multi-core alpha-beta + quiescence + tapered positional eval, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `mistral5nanosc` | Mistral 5 Nano | Single-core twin of `mistral5nano` (same name, no ⚡; sequential search, `multicore: false`) |
| `random` | Random | Seeded random legal moves, for tests/smoke matches |

New AI-authored engines follow the same path: write the module from
`ENGINE_SPEC.md` (blind), the integrator registers it and the conformance
loop covers it automatically. Illegal engine output (illegal/duplicate
move, broken PV, panic) forfeits the game with a prominent dialog.

## Download and run

**macOS** — build or download the disk image
`dist/SimpleChess-<version>-macos-arm64.dmg`, open it, and run
`SimpleChess.app` (drag it to Applications if you like). The build is
unsigned/local: copies downloaded from a browser may need a
right-click → Open the first time.

**From source** — prerequisites: [Rust](https://rustup.rs) (stable).
The repo lives well on any volume; launchers redirect the cargo target
directory to SSD scratch:

```sh
./run.sh           # launch (release build, args forwarded)
./run.bat          # Windows equivalent (MSVC Build Tools when present,
                   # otherwise the gnu/MinGW toolchain automatically)
cargo build        # dev build
cargo run          # opens the window
cargo test         # unit suite (release profile recommended)
```

The default Slint window carries its own menu bar on every platform;
the native macOS system menu (via muda) belongs to the legacy egui
window (`--egui`), which falls back to an in-window bar elsewhere.
`run.bat` uses the default (MSVC) toolchain when
the Visual Studio C++ build tools are installed; on machines without
them it falls back to the first installed `pc-windows-gnu` toolchain
(typically `rustup toolchain install stable-x86_64-pc-windows-gnu`,
plus a MinGW gcc). Headless checks work the same on both platforms
(`run.bat --selfcheck`, `--diag`, `--match ...`).

## Headless CLI

No window needed for checks, benches and matches:

```sh
./run.sh --selfcheck                                  # spot checks + per-engine conformance, exit 1 on failure
./run.sh --diag                                       # per-engine depth-3 bench (nodes/ms/nps, best move)
./run.sh --bench                                      # host CPU benchmark (int/float/memory + perft rate)
./run.sh --match ember qwen4 --games 4 --depth 3      # engine clash, standings + PGN on stdout
./run.sh --match random ember --games 1 --depth 1 --out match.pgn
```

`--diag` fixed positions (startpos, Kiwipete) at depth 3 are how engine
speed is compared; `--bench` measures the machine itself so those numbers
can be read in context. Both follow the house rule: performance claims
only from `--release` builds.

## Inspecting a running game (feedback interface)

While the window is open the program continuously exposes its state,
locally only:

- **State snapshot** — `<data-dir>/state.json` rewritten on every change
  (macOS: `~/Library/Application Support/SimpleChess/state.json`):
  FEN, mode, history, candidates/eval/depth, pending searches, match
  standings, settings.
- **Saved games** — File → Save game… / Load game… in `<data-dir>/games/`
  (JSON: start FEN + UCI history + settings; undo stack rebuilt on load).
- **Log file** — `<data-dir>/logs/simplechess-YYYY-MM-DD.log`: startup,
  moves, engine choices, analysis results, match results, errors.
  `tail -f` it while someone plays.
- **Console** — `./run.sh --console` reads stdin commands and prints
  replies: `state`, `fen`, `board`, `moves`, `eval`, `engines`,
  `settings`, `log`, `new`, `undo`, `hint`, `mode vs`, `load <FEN>`,
  `matchengines ember random`, `startmatch`, `stopmatch`, `quit`.
- **TCP command port** — GUI launches listen on `127.0.0.1:8765` by
  default (localhost only, same commands, `SimpleChess> ` prompt).
  LAN exposure is an explicit opt-in (`./run.sh --port 0.0.0.0:8765`);
  `./run.sh --port off` disables it. Anyone who can reach the port can
  drive the app — never expose it beyond a trusted LAN.

Overrides: `SIMPLECHESS_LOG=off|stderr|path`,
`SIMPLECHESS_STATE_FILE=off|path`, `SIMPLECHESS_GAMES_DIR=path`.

## Development docs

- `PLAN.md` — product blueprint (behavior, engines, match runner, tests)
- `AGENTS.md` — development rules (menus, languages, versioning, tests, feedback loop)
- `ENGINE_SPEC.md` — blind assignment template for new AI-authored engines
- `TODO.md` / `CHANGELOG.md` / `QUESTIONS.md` — change tracking

Versioning is X.Y.Z.B: X.Y = function set, X.Y.Z = interface, B = build
counter that increments on every compilation (so About/`--diag` always
show the exact build; the window title shows X.Y). The current version is defined in `src/version.rs`.

## License

GPL-3.0-only — see [LICENSE](LICENSE). Copyright © 2026
Francesco Ferrara. SimpleChess adopted the GNU GPL v3 (the Slint
community license) by owner decision on 2026-12-12, replacing the
previous MIT terms.
