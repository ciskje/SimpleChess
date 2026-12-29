# SimpleChess — an offline arena for comparing AI-written engines

SimpleChess is a local desktop chess program whose main purpose is to
**provide an environment for comparing AI models as chess-engine
authors**. Different AIs write independent engines from the same
specification ([`ENGINE_SPEC.md`](ENGINE_SPEC.md)), under an isolation
rule, and this repository gives them identical rules, identical search
budgets, reproducible matches, speed benchmarks and conformance checks
so their work can be compared fairly.

![SimpleChess in the middle of a Tournament match](screenshots/main-window.png)

*Screenshot: a Tournament match in progress — two AI-authored engines
(Argon vs Qwen4-MXFP8), the right-column Standings, opening, material
and live Engine thinking rows, and the cumulative score-by-game and
evaluation charts at the bottom.*

Everything runs locally in Rust/Slint (`shakmaty` for chess rules): no
external engine binary, no internet, no downloads. The
only socket is the optional local feedback command port described below.

## Why this repository exists

The point is not only to play chess: it is a **common benchmark
harness for AI authors**.

- Each AI writes its own engine **blind** from `ENGINE_SPEC.md` — it
  may not read other engines' implementations or the baseline search.
- Every engine implements the same `ChessEngine` trait and ships as
  **two mandatory variants**: a multi-core version and its single-core
  twin.
- The harness enforces the contract automatically: legal ranked moves,
  valid PVs, mate/free-piece conformance positions, strict deadlines,
  no panics, no I/O, no network, deterministic results for the same
  request and seed, identical rankings across thread counts.
- Matches use **equal budgets**, alternating colors, a fresh engine
  instance per game, seeded opening-book lines (so deterministic
  engines do not replay the same game), and PGN headers citing engine
  ids/versions, seed and budget.
- `--diag` measures every engine on the same fixed positions and
  `--bench` measures the host machine, so "which AI writes the faster or
  stronger engine?" has an objective, repeatable answer.

## How to compare AIs

### 1. Have an AI write an engine

Fill in the assignment template in [`ENGINE_SPEC.md`](ENGINE_SPEC.md):
the three tokens (`<engine-id>`, `<Author>`, `<Name>`) are derived from
the name of the AI model that will write the engine (for example
`Muse Ember 1.1` → id `museember11`, author `Muse Ember 1.1`, struct
`MuseEmber11`). Hand the spec and the prompt in its final section to the
AI in a clean session.

The deliverable is always two files:

- `src/engines/multicore/<engine-id>.rs` — `multicore: true`
- `src/engines/singlecore/<engine-id>sc.rs` — `multicore: false`, same
  search/evaluation run sequentially

The author must not read other engines; that keeps the comparison
between AIs genuine.

### 2. Register and check it

The integrator (a human or coordinator session):

1. adds both modules to `src/engines/multicore/mod.rs` and
   `src/engines/singlecore/mod.rs`;
2. registers both ids in `src/engines/mod.rs` (`all_engines()` and
   `create_engine()`);
3. adds the two `engine.<id>.desc` / `engine.<id>sc.desc` l10n rows
   (English, Français, Italiano, Deutsch, Español) and the README engine
   table row;
4. runs the checks:

```sh
export CARGO_TARGET_DIR="$TMPDIR/simplechess-target"   # local SSD scratch
cargo test --release        # unit suite + conformance loop over every engine
./run.sh --selfcheck        # or ./run.bat --selfcheck on Windows
./run.sh --diag             # per-engine speed benchmark (depth 3)
```

The conformance loop automatically covers every registered engine:
mate in 1, free queen capture, legal/ranked output with valid PVs,
tiny-deadline complete ranking, and the multi-core/single-core twin
contract.

### 3. Run a head-to-head match

**From the GUI** (default Slint window):

1. choose **Engine vs Engine** in the mode row;
2. pick the pair in the *White* / *Black* selectors (the
   **Multi-core** checkbox filters the selectors to multi-core or
   single-core engines);
3. choose the number of games (colors alternate every game) and the
   budget — fixed depth or fixed time per move;
4. press **Play**. Live thinking and the move list are below the
   board (Tournament mode also shows Standings at the top of the
   panel), and the score/evaluation charts are at the bottom;
   **Play**/**Pause** control a running match (there is no Stop button:
   the console `stopmatch` cancels a series, while New game and Load FEN
   stop any runner);
5. export the PGN from the *File* menu (engine ids/versions, seed and
   budget are in the headers).

**From the command line** (headless, scriptable):

```sh
./run.sh --match qwen4 glimmer --games 10 --depth 3
./run.sh --match qwen4basalt museember11 --games 10 --time-ms 500 --out match.pgn
./run.sh --match deepseekv41flash1214 deepseekv41flash1214sc --games 4 --depth 2
```

`--match` prints every game and the final standings; `--out` writes the
PGN. Use `--depth N` or `--time-ms N` for the per-move budget.

### 4. Compare speed separately from strength

```sh
./run.sh --diag    # every registered engine on startpos + Kiwipete, depth 3
./run.sh --bench   # host CPU benchmark so numbers are comparable across machines
```

Take performance claims only from `--release` builds. `--diag` shows
nodes, milliseconds, nodes/second, best move and score per engine, which
distinguishes a fast searcher from a strong evaluator; `--selfcheck`
confirms contract compliance before trusting match results.

### 5. Fairness rules (already enforced)

- Both engines always get the **same budget** (depth or milliseconds);
  no per-engine compensation.
- Colors alternate every game and each game uses a fresh engine instance.
- Games start from a seeded opening-book line; same seed + same build
  replays the same match. Matches from a custom FEN skip the book.
- Every engine result is validated; an illegal move, duplicate move,
  broken PV, panic or unrequested `None` forfeits the game loudly.
- Engine output is deterministic for the same board, depth and seed,
  regardless of worker-thread count (time-based aborts are the only
  allowed cross-machine variation).

## What the app does

- **Play vs engine** — header depth/time budget; click/tap or drag to move,
  promotion picker, undo, board flip, FEN load, save/load games.
- **Engine vs engine matches** — pair selection (filtered by core
  mode), preset lengths 2–128 games, depth/time budgets, alternating
  colors, seeded opening book, live standings and score chart,
  evaluation trace, move list, PGN export.
- **Study aids** — evaluation bar, top-3 lines, live engine thinking,
  Hint arrow, automatic analysis, move classification coach
  (Best/Good/Inaccuracy/Mistake/Blunder), hanging pieces, opening name,
  material/captures summary.
- **Analysis & two-player modes**, full menu bar with persisted
  checkable state, shortcuts (Cmd/Ctrl+N/O/S/Shift+S/Z, F1 About), and a
  five-language interface (English, Français, Italiano, Deutsch,
  Español) selectable live in View → Language.
- **100% offline at runtime** — engines run in-process; the one allowed
  socket is the optional local feedback port.
- **Introspection for experiments** — state snapshot, log file, console
  and TCP feedback port (below).

## Engines

Registered engines live in `src/engines/`, split into `multicore/`
(⚡ suffix in the UI) and `singlecore/` (same base name, no marker).
Rows in UI selector order:

| id | Engine | Notes |
|---|---|---|
| `qwen4` | Qwen4 | Multi-core alpha-beta + quiescence + piece-square tables, written blind from [`ENGINE_SPEC.md`](ENGINE_SPEC.md) |
| `qwen4sc` | Qwen4 | Single-core twin of `qwen4` (same name, no ⚡; sequential search) |
| `qwen4mxfp8sc` | Qwen4-MXFP8 | Single-core engine: negamax + quiescence + killer/history ordering + late-move reduction, rich tapered positional evaluation |
| `qwen4basalt` | Qwen4 Basalt | Multi-core PVS + quiescence + transposition table + tapered positional eval |
| `qwen4basaltsc` | Qwen4 Basalt | Single-core twin of `qwen4basalt` |
| `deepseekv41flash1214` | DeepSeek V4.1 Flash 1214 | Multi-core alpha-beta + quiescence + tapered positional eval |
| `deepseekv41flash1214sc` | DeepSeek V4.1 Flash 1214 | Single-core twin of `deepseekv41flash1214` |
| `argon` | Argon | Single-core PVS negamax + quiescence + killer/history ordering, tapered pawn-structure eval |
| `glimmer` | Glimmer | Multi-core alpha-beta + quiescence + tapered positional eval (pawn structure, passers, outposts, rook files, king shelter) |
| `glimmersc` | Glimmer | Single-core twin of `glimmer` |
| `mistral5nano` | Mistral 5 Nano | Multi-core alpha-beta + quiescence + tapered positional eval |
| `mistral5nanosc` | Mistral 5 Nano | Single-core twin of `mistral5nano` |
| `mistral5nanopyroclast` | Mistral 5 Nano Pyroclast | Multi-core alpha-beta + quiescence + pawn structure/mobility/king-safety eval |
| `mistral5nanopyroclastsc` | Mistral 5 Nano Pyroclast | Single-core twin of `mistral5nanopyroclast` |
| `museember11` | Muse Ember 1.1 | Multi-core alpha-beta + quiescence + tapered positional eval |
| `museember11sc` | Muse Ember 1.1 | Single-core twin of `museember11` |
| `random` | Random | Seeded random legal moves, for tests/smoke matches |

Default engine (opponent/analysis): `qwen4`. Default match pair:
`qwen4` vs `glimmer`. New AI-authored engines follow the two-file,
blind-spec path described above; the conformance loop picks them up
automatically once registered.

## Download

Windows installers (`SimpleChess-<version>-Setup.exe`) are published in
the [GitHub Releases](https://github.com/ciskje/SimpleChess/releases)
section; the latest two versions are kept. The installer places the
app under Program Files with Start Menu/desktop shortcuts and an
uninstall entry. Inside the installer just download the asset and run
it (unsigned local build: SmartScreen may ask for "More info" → "Run
anyway").

## Build and run

**Prerequisites:** [Rust](https://rustup.rs) (stable). On Windows the
MSVC build tools are preferred; `run.bat` falls back to an installed
`pc-windows-gnu` toolchain when MSVC is absent.

```sh
./run.sh                 # release build and open the window (Unix)
run.bat                  # Windows equivalent
cargo build --release    # build only
cargo test --release     # unit suite + conformance
```

The repo lives well on any volume; launchers redirect the cargo target
directory to SSD scratch. On macOS a built disk image
`dist/SimpleChess-<version>-macos-arm64.dmg` can be opened and the app
dragged to Applications (unsigned/local: right-click → Open the first
time). The Slint window is the only GUI and carries its own menu bar on
every platform.

## Headless CLI

```sh
./run.sh --selfcheck                                  # spot checks + per-engine conformance
./run.sh --diag                                       # per-engine depth-3 bench
./run.sh --bench                                      # host CPU benchmark
./run.sh --match qwen4 glimmer --games 4 --depth 3    # engine clash, standings + PGN
./run.sh --match random qwen4 --games 1 --depth 1 --out match.pgn
```

## Inspecting a running session

While the window is open the program exposes its state locally only:

- **State snapshot** — `<data-dir>/state.json` rewritten on every change
  (macOS: `~/Library/Application Support/SimpleChess/state.json`): FEN,
  mode, history, candidates/eval/depth, pending searches, match
  standings, settings.
- **Saved games** — File → Save game… / Load game… in `<data-dir>/games/`
  (JSON: start FEN + UCI history + settings).
- **Log file** — `<data-dir>/logs/simplechess-YYYY-MM-DD.log`: startup,
  moves, engine choices, analysis results, match results, errors.
- **Console** — `./run.sh --console` reads stdin commands and prints
  replies: `state`, `fen`, `board`, `moves`, `eval`, `engines`,
  `settings`, `log`, `new`, `undo`, `hint`, `mode vs`, `load <FEN>`,
  `matchengines qwen4 random`, `startmatch`, `stopmatch`, `quit`.
- **TCP command port** — GUI launches listen on `127.0.0.1:8765` by
  default (localhost only). LAN exposure is an explicit opt-in
  (`./run.sh --port 0.0.0.0:8765`); `./run.sh --port off` disables it.
  Never expose it beyond a trusted LAN.

Overrides: `SIMPLECHESS_LOG=off|stderr|path`,
`SIMPLECHESS_STATE_FILE=off|path`, `SIMPLECHESS_GAMES_DIR=path`.

## Development docs

- [`PLAN.md`](PLAN.md) — product blueprint (behavior, engines, match runner, tests)
- [`AGENTS.md`](AGENTS.md) — development rules (menus, languages, versioning, tests, workflow)
- [`ENGINE_SPEC.md`](ENGINE_SPEC.md) — blind assignment template for new AI-authored engines
- [`TODO.md`](TODO.md) / [`CHANGELOG.md`](CHANGELOG.md) / [`QUESTIONS.md`](QUESTIONS.md) — change tracking

Versioning is X.Y.Z.B: X.Y = function set, X.Y.Z = interface, B = build
counter incremented on every compilation (About/`--diag` show the exact
build; the window title shows X.Y). Current version lives in `src/version.rs`.

## License

GPL-3.0-only — see [LICENSE](LICENSE). Copyright © 2026 Francesco Ferrara.
SimpleChess adopted the GNU GPL v3 (the Slint community license) by owner
decision on 2026-12-12, replacing the previous MIT terms.
