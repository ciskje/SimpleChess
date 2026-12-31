# SimpleChess — an offline arena for comparing AI-written engines

SimpleChess is a local desktop chess program whose main purpose is to
**provide an environment for comparing AI models as chess-engine
authors**. Different AIs write independent engines from the same
specification ([`ENGINE_SPEC.md`](ENGINE_SPEC.md)), under an isolation
rule, and this repository gives them identical rules, identical search
budgets, reproducible matches, speed benchmarks and conformance checks
so their work can be compared fairly.

## Contents

- [Why this repository exists](#why-this-repository-exists)
- [How to compare AIs](#how-to-compare-ais)
  - [1. Have an AI write an engine](#1-have-an-ai-write-an-engine)
  - [2. Register and check it](#2-register-and-check-it)
  - [3. Run a head-to-head match](#3-run-a-head-to-head-match)
  - [4. Compare speed separately from strength](#4-compare-speed-separately-from-strength)
  - [5. Fairness rules (already enforced)](#5-fairness-rules-already-enforced)
- [What the app does](#what-the-app-does)
- [User manual](#user-manual)
  - [Interface tour](#interface-tour)
  - [Menus and shortcuts](#menus-and-shortcuts)
  - [Playing modes and main functions](#playing-modes-and-main-functions)
  - [Engines in the program](#engines-in-the-program)
  - [Practical notes](#practical-notes)
- [Engines](#engines)
- [Download](#download)
- [Build and run](#build-and-run)
- [Headless CLI](#headless-cli)
- [Inspecting a running session](#inspecting-a-running-session)
- [Development docs](#development-docs)
- [License](#license)

![SimpleChess in the middle of a Tournament match](screenshots/main-window.png)

*Screenshot: a Tournament match in progress in the 3D view — standings
and live Engine thinking in the right panel, hint (yellow dashed) and
thinking (green) arrows on the board, and the score-by-game and
evaluation charts in the bottom bar.*

Everything runs locally in Rust/Slint (`shakmaty` for chess rules): no
external engine binary, no internet, no downloads. The
only sockets are the optional local feedback command port (8765) and,
in debug builds only, the local debug UI command port (8766), described
below.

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
   panel), and the score/evaluation charts sit in the fixed-height
   (134px) bottom charts bar under the board/panel row;
   **Play**/**Pause** control a running match (there is no Stop button:
   the console `stopmatch` cancels a series, while New game and Load FEN
   stop any runner);
5. export the PGN from the *File* menu (engine ids/versions, seed and
   budget are in the headers).

**From the command line** (headless, scriptable):

```sh
./run.sh --match qwen4basalt glimmer --games 10 --depth 3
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

- **Play vs engine** — header depth/time budget; click/tap to move
  (click-to-move; in 3D, dragging orbits the camera), promotion picker,
  undo, board flip, FEN load, save/load games.
- **Engine vs engine matches** — pair selection (filtered by core
  mode), preset lengths 2–128 games, depth/time budgets, alternating
  colors, seeded opening book, live standings and score chart,
  evaluation trace, move list, PGN export.
- **Study aids** — evaluation bar, live engine thinking (best move,
  score and PV), Hint arrow, automatic analysis, move classification coach
  (Best/Good/Inaccuracy/Mistake/Blunder), hanging pieces, opening name,
  material/captures summary.
- **Analysis & two-player modes**, full menu bar with persisted
  checkable state, shortcuts (Cmd/Ctrl+N/O/S/Shift+S/Z, F1 About), and a
  five-language interface (English, Français, Italiano, Deutsch,
  Español) selectable live in View → Language.
- **100% offline at runtime** — engines run in-process; the allowed
  sockets are the optional local feedback port and, in debug builds only,
  the local debug UI port.
- **Introspection for experiments** — state snapshot, log file, console
  and TCP feedback port (below).

## User manual

This section is a short tour of the program window, its menus and its
modes. The normative references stay [`AGENTS.md`](AGENTS.md) (§Menus,
§Persistence) and [`PLAN.md`](PLAN.md) (§6–§7); what follows is an
operational summary for using the app.

Contents: [Interface tour](#interface-tour) ·
[Menus and shortcuts](#menus-and-shortcuts) ·
[Playing modes and main functions](#playing-modes-and-main-functions) ·
[Engines in the program](#engines-in-the-program) ·
[Practical notes](#practical-notes)

### Interface tour

- **Command bar** (top): *New game* (with a colour menu: White, Black or
  random colour), *Undo*, *Flip*, *Hint*, the *Play*/*Pause* transport
  for engine-vs-engine and tournament runs, the *3D* toggle button
  (green while the 3D board is on) and the theme button, which cycles
  System → Light → Dark.
- **Mode row**: five radio buttons — *Against engine*, *Engine vs
  engine*, *Analysis*, *Two players*, *Tournament*. The choice is
  remembered between runs.
- **Player labels** above and below the board name the side sitting
  there (an engine name, or *Human*); *Flip* swaps the orientation.
- **2D board**: click a piece of the side to move to select it and see
  its legal moves (dots, rings on captures), then click a highlighted
  square to move — click-to-move, no dragging. Coordinates `a`–`h` /
  `1`–`8` are printed on the border squares. The last move, the
  selection, legal destinations (optionally tinted green/yellow/red by
  *Destination colors*), a king in check, hanging pieces (small red
  dot), the green Hint arrow and the dashed yellow engine-thinking
  arrow are all drawn on the board. Promotion opens a `Q R B N`
  picker.
- **3D board** (View → *3D board* or the *3D* button): a rendered board
  that fills the board column, wide windows included. Dragging orbits
  the camera, the mouse wheel zooms, and clicking a square selects and
  moves exactly like the 2D board. The 3D view has no coordinate
  labels and no hanging-piece dots; everything else (promotion picker,
  turn labels, history browsing) works as in 2D.
- **Evaluation bar**: the vertical strip left of the board. The white
  share follows the best candidate's score (White's perspective), with
  graduated ticks and pawn-unit labels, plus the numeric score
  (`+0.35`, `M3` for mate) and the reached depth. It follows the board
  orientation in both views.
- **Right panel**: a pinned header (Turn, Score and Depth on one line,
  engine selectors, *Multi-core* filter and *Budget*) above a scroll
  body whose sections depend on the mode: *Engine thinking* (engine,
  depth, nodes, elapsed time, best move, score and PV), *Coach*,
  *Opening*, *Material*, *Played moves* with history buttons to look
  back at earlier positions, and — in match modes — *Match* and
  *Standings*. Drag the splitter between board and panel to resize
  the panel (double-click resets it).
- **Bottom charts bar**: a fixed-height (134px) strip under the
  board/panel row, full-width. The evaluation chart is always
  there; in Tournament mode the cumulative score-by-game chart
  shares the strip beside it.
- **Status bar** (bottom): live status on the left (turn, engine
  thinking, errors verbatim) and a short shortcut hint on the right.

### Menus and shortcuts

`Cmd` below is the platform primary modifier: Ctrl on Windows/Linux,
⌘ on macOS. Shortcuts work anywhere in the window.

| Menu | Main entries | Notes |
|---|---|---|
| **File** | New game as White (`Cmd+N`), as Black, random colour; Load position… (`Cmd+O`); Save game… (`Cmd+Shift+S`); Load game…; Copy FEN; Copy PGN… (`Cmd+S`); Exit (`Cmd+Q`) | Load position focuses the FEN field. Copy PGN opens the export dialog. |
| **Game** | Hint (`H`); Undo move (`Cmd+Z`); Flip board; the five mode radios; engine submenus (*Opponent*, *White*/*Black*, *Analysis*) | The engine submenus shown depend on the mode and mirror the panel selectors. |
| **View** | Automatic analysis, Coach, Visual hints, Arrows, Destination colors, 3D board, Shadows, Reflections (all checkable); 3D renderer radio (Auto / GPU / CPU); Language; Theme (System / Light / Dark) | Checkable and radio states are persisted and apply immediately, no restart. *Arrows* hides both the green hint arrow and the dashed yellow thinking arrow (2D and 3D) independently of *Visual hints*, which keeps its other aids. |
| **Help** | About SimpleChess… (`F1`); Show log / diagnostics… | About lists every engine with the techniques it implements. |

The *Language* submenu lists the five interface languages by their own
names — System default, English, Français, Italiano, Deutsch,
Español — and switching applies live. *Theme* follows the operating
system in System mode; Light and Dark override it.

### Playing modes and main functions

- **Against engine**: you play the colour chosen with *New game*
  (White, Black or random) against the *Opponent* engine from the
  panel or the Game menu. Strength is set by the header *Budget*:
  fixed depth (1/2/4/8) or fixed time per move (0.25s up to 64s).
  The opponent replies automatically; the Coach classifies your moves
  (Best / Good / Inaccuracy / Mistake / Blunder) when enabled.
- **Engine vs engine**: pick the *White* and *Black* engines and watch
  one game, with the same Budget for both sides and an optional delay
  between moves (*Speed*: Instant, Watch 500 ms, Calm 1500 ms).
  *Play* starts a fresh game from the initial position or continues
  the current one; *Pause* freezes the runner between moves. There is
  no Stop button: *New game*, *Load FEN* and mode changes stop it.
- **Tournament**: the same pairing played as a series — choose the
  number of games (presets 2–128), colours alternate every game, and
  the *Standings* section plus the cumulative score chart track the
  pair. Switching to another mode pauses the series in the background
  instead of losing it; return to Tournament and press *Play* to
  resume.
- **Analysis**: move pieces of both colours freely; the analysis
  engine (Auto, or a specific engine from the Game menu or the panel
  combo shown in this mode) keeps the evaluation bar, Engine thinking
  and arrows up to date after every move. *Hint* works for both sides.
- **Two players**: a local game for two people on the same machine,
  with Opening, Material and the move list; automatic analysis stays
  off unless you enable it.

Common to all modes: *Hint* (`H`) runs an analysis search and draws
the green arrow on its best move; *Undo* (`Cmd+Z`) takes moves back;
*Flip* turns the board around; *Save game…* / *Load game…* store the
current game (starting FEN plus move history) and restore it later;
*Copy FEN* and the PGN export dialog (read-only text with *Copy* and
*Close*) put the position or the game score in the clipboard. Every
settings change is saved immediately, the window reopens at its
previous size and position, and every launch starts a fresh game —
disable automatic analysis, Coach or the board hints from the View
menu when you only want the bare board.

### Engines in the program

Twelve engines are registered. Each authoring AI ships two variants:
a multi-core one (⚡ in the selectors, using all CPU cores with a
deterministic result) and a single-core twin with the same search —
tick *Multi-core* in the panel to switch which pool the selectors
list. Engines run entirely inside the program, offline; you select
them from the Game-menu submenus and the panel selectors. The
[Engines](#engines) table below lists every registered engine with a
one-line description; the About dialog adds the techniques each one
implements.

### Practical notes

- Pressing `H` asks for a hint. It is ignored while the FEN field has
  focus (you may be typing a position) and never fires together with
  Ctrl, Alt or Meta.
- Turn the 3D board on with View → *3D board* or the *3D* command-bar
  button. In 3D, drag to orbit around the board and use the wheel to
  zoom; to move a piece, click its square and then the destination —
  dragging never moves pieces.
- The board itself has no tooltips and hovering it changes nothing;
  every other control shows a short localized hint when pointed at.
- Menu checkmarks always show the current setting: if an entry is
  ticked, the feature is on, and unticking it applies at once.

## Engines

Registered engines live in `src/engines/`, split into `multicore/`
(⚡ suffix in the UI) and `singlecore/` (same base name, no marker).
Rows in UI selector order:

| id | Engine | Notes |
|---|---|---|
| `qwen4basalt` | Qwen4 Basalt | Multi-core PVS + quiescence + transposition table + tapered positional eval |
| `qwen4basaltsc` | Qwen4 Basalt | Single-core twin of `qwen4basalt` |
| `deepseekv41flash1214` | DeepSeek V4.1 Flash 1214 | Multi-core alpha-beta + quiescence + tapered positional eval |
| `deepseekv41flash1214sc` | DeepSeek V4.1 Flash 1214 | Single-core twin of `deepseekv41flash1214` |
| `argon` | Argon | Single-core PVS negamax + quiescence + killer/history ordering, tapered pawn-structure eval |
| `glimmer` | Glimmer | Multi-core alpha-beta + quiescence + tapered positional eval (pawn structure, passers, outposts, rook files, king shelter) |
| `glimmersc` | Glimmer | Single-core twin of `glimmer` |
| `mistral5nanopyroclast` | Mistral 5 Nano Pyroclast | Multi-core alpha-beta + quiescence + pawn structure/mobility/king-safety eval |
| `mistral5nanopyroclastsc` | Mistral 5 Nano Pyroclast | Single-core twin of `mistral5nanopyroclast` |
| `museember11` | Muse Ember 1.1 | Multi-core alpha-beta + quiescence + tapered positional eval |
| `museember11sc` | Muse Ember 1.1 | Single-core twin of `museember11` |
| `random` | Random | Seeded random legal moves, for tests/smoke matches |

Default engine (opponent/analysis): `qwen4basalt` (single-core pool:
`qwen4basaltsc`). Default match pair: `qwen4basaltsc` vs `glimmersc`. New AI-authored engines follow the two-file,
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
./run.sh --match qwen4basalt glimmer --games 4 --depth 3    # engine clash, standings + PGN
./run.sh --match random qwen4basalt --games 1 --depth 1 --out match.pgn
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
  `matchengines qwen4basalt random`, `startmatch`, `stopmatch`, `quit`.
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
