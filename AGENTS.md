# AGENTS.md — SimpleChess (Rust, offline)

Local workflow contract for this repo, adapted from MandelF (the owner's
house style): menus, languages, versioning, tests, and the feedback loop
below are **standing decisions — never regress them** without recording a
deliberate deviation (see §Deliberate deviations).

Two normative documents:

- `PLAN.md` — the product blueprint (game behavior, internal engines,
  panels, acceptance checklist). **Every `.md` document in this repo is
  in English** — this one included, `PLAN.md` included; no exceptions.
- `AGENTS.md` (this file) — how the repo is developed: layout, menus,
  languages, versioning, tests, feedback. **Where the two conflict, this
  file wins** and the conflict is listed under Deliberate deviations.

## Standing decisions

- One repo, one environment: Rust 2021 + Slint + `shakmaty`, single
  binary (legacy eframe/egui fallback removed 2026-12-22),
  **100% offline at runtime** (no external engine, no
  internet, no downloads; the only sockets are the local feedback TCP
  port and, in debug builds only, the local debug UI command port,
  section Feedback port - LAN/localhost traffic only, never egress).
- **Engines are pluggable and AI-authored**: one
  `src/engines/<multicore|singlecore>/<id>.rs` module per authoring AI
  (folder = its `multicore` flag) behind the `ChessEngine` trait, registered
  compile-time in `src/engines/mod.rs`. The product purpose includes
  letting them play each other (Engine vs Engine mode + `--match` CLI,
  `PLAN.md` §5.9/§6.6) under identical budgets. See §Engine modules.
- Build for the local platform (macOS arm64 or Windows x86_64):
  `run.sh` on Unix, `run.bat` on Windows (MSVC build tools when present,
  otherwise the installed gnu/MinGW toolchain). No cross-platform
  packaging promises beyond what the local build does.
- This repo lives on a NAS volume: redirect all heavy I/O to local SSD
  scratch — set `CARGO_TARGET_DIR="$TMPDIR/simplechess-target"` for every
  `cargo` invocation (never build `target/` on the NAS).
- No `SPEC*.md` files: intents live in `PLAN.md` + this file.
- **Everything in this repo is in English** (standing rule,
  2026-12-11): every `.md` document *and every source file* — Rust
  (`src/`, `tools/`, tests), scripts (`packaging/`, `tools/`), config
  comments, identifiers, doc comments, test names and messages,
  log/CLI/diagnostic strings, commit messages, release notes. The
  sole exception allowed anywhere is UI text, exclusively as data in
  the l10n table (`src/l10n.rs`, §Languages) reached through
  `tr()` keys — never as prose written inline in code.
- Line endings: LF everywhere (`* text=auto eol=lf` in `.gitattributes`);
  only `*.bat` → CRLF.

## Repository layout

```text
SimpleChess/
  AGENTS.md PLAN.md README.md CHANGELOG.md TODO.md QUESTIONS.md LICENSE
  Cargo.toml                 // version mirrors src/version.rs X.Y.Z
  build.rs build-counter.txt // per-compilation BUILD counter (§Versioning)
  .gitignore .gitattributes
  run.sh run.bat             // launchers (release build on SSD scratch)
  assets/pieces/             // embedded piece PNGs + preview.png contact sheet
  assets/knight3d.stl        // embedded reference-STL 3D knight (LOT 32)
  assets/icon.png            // app icon
  src/                       // code (Cargo idiomatic layout — deliberate
                             //   deviation from MandelF's source/, §below)
    main.rs                  // entry point + CLI (--selfcheck/--diag/--bench/--match/--console/--port)
    app.rs                   // UI-free helpers: saved games, snapshot, console dispatch
    slint_ui/                // Slint window state, handlers, refresh
      mod.rs wiring.rs refresh.rs tests.rs
    ui/simplechess.slint     // Slint layout definition
    render3d.rs render3d_gpu.rs // software 3D renderer + wgpu backend (PLAN §6.3)
    board.rs engine.rs       // per PLAN.md §3
    analysis.rs              // M4 coach/openings
    engines/                 // one module per AI author + mod.rs registry;
                             //   split by core mode (owner request 2026-12-18)
      mod.rs                 // registry (single registration point)
      multicore/             // multicore:true — glimmer mistral5nanopyroclast museember11 deepseekv41flash1214 qwen4basalt
      singlecore/            // multicore:false — argon glimmersc (file glimmer.rs, like its twin)
                             //   mistral5nanopyroclastsc museember11sc deepseekv41flash1214sc qwen4basaltsc random (file
                             //   names match their multicore twins)
    match.rs                 // engine-vs-engine runner (pure, §6.6)
    feedback.rs              // TCP feedback command port (§Feedback port)
    debug_ui.rs              // debug-build-only screenshot/Win32 input helpers (§Feedback port)
    pieces.rs                // embedded piece PNGs → Slint images
    version.rs l10n.rs settings.rs log.rs bench.rs  // workflow modules (§below); bench.rs = CPU workloads for --bench
  tools/
    check_release.py         // conformance gate (§Tests): l10n/version/tags
    make_pieces.py           // regenerates assets/pieces/*.png
  packaging/                 // reproducible artifact script(s)
  dist/                      // final artifacts only, gitignored, regenerable;
                             //   keep the last 2 builds locally
  screenshots/               // README images (committed)
```

Regenerable and gitignored: `target/` (redirected anyway), `dist/`
contents, `._*`, `.DS_Store`.

## Change workflow (feedback loop)

The loop is always the same; do not skip steps, do not batch silently:

1. **Classify first.** Every change request gets a row in `TODO.md`
   (§TODO) *before* implementation, with scope and platform note.
2. **Intent first.** If the change adds user-visible behavior, update the
   intent in `PLAN.md` (or record a deliberate deviation below) *before*
   coding. Code never introduces silent behavior.
3. **Implement only what's asked**, for the local platform, following
   `PLAN.md` milestones/contracts. Smallest change that fully solves it.
4. **Verify and record evidence**: `cargo test` green, SelfCheck green
   (§Tests), manual GUI check for UI changes. The evidence goes in the
   TODO row when marked done and in the `CHANGELOG.md` entry
   (`Verified: …`) at release.
5. **Close the row**: mark done with version + evidence. Done rows are
   deleted from `TODO.md` at each release (history lives in
   `CHANGELOG.md`, tags and release notes — never in TODO).
6. Open design questions go to `QUESTIONS.md` (question, options, owner
   decision when made). Deliberate deviations from `PLAN.md`/MandelF
   habits are recorded below *before* shipping them — never silent.

Owner feedback after playing ("the coach is wrong here", "this menu
label lies", "too slow at Avanzato") enters at step 1 as a `TODO.md` row
with the reproduction (FEN/move list); performance claims enter only
with a measurement from a **release** build (`--diag` bench, §Tests) —
Debug-build timings are not evidence (MandelF lesson, recorded in its
TODO history).

## TODO.md (classify first)

Scopes for this repo: `engine` (search/evaluation framework), `engines`
(one AI-authored module + registration), `match` (engine-vs-engine
runner/CLI), `ui` (board/panels), `menus`, `l10n`, `build`, `release`,
`audit`. Row format:

```markdown
- [ ] `engine`: <intent, one line> — <evidence/repro: FEN, moves, timing>
- [x] `ui`: <what shipped> — done in <version>: Verified: cargo test …,
      GUI check <date>
```

Rules: one intent per row; a row is done only when implemented **and**
verified; `audit:` rows come from coherence audits (step 6 below) and
are bugs by definition when a label/shortcut claims something the code
does not do (MandelF rule: "label claims it, code doesn't — bug, not a
deliberate deviation").

## Menus, shortcuts, status bar

MandelF pattern, adapted to the single Slint window: the window's
`MenuBar` (File / Game / View / Help) is the canonical menu, while the
`PLAN.md` §6 toolbar/panels stay as the working surface below it.
Menus are canonical; toolbar buttons mirror the same actions with the
same l10n keys and the same enabled/disabled state. The command bar's
"3D" toggle button (after Play/Pause) mirrors View → *3D board*
through the same `root.board-3d` property and `toggle-board-3d`
callback, with an accent-green pressed look while 3D is on.

Menu structure (all labels via l10n keys; `Cmd` = platform primary
modifier — ⌘ on macOS, Ctrl elsewhere):

```text
File:       New game as White (Cmd+N) | New game as Black | New game (random color)
            — | Load position… (Cmd+O, focuses the FEN field) |
               Save game… (Cmd+Shift+S) | Load game… (same Game files dialog)
               Copy FEN | PGN… (Cmd+S, opens the export dialog) | — | Exit (Cmd+Q)
Game:       Hint (H)
            — | Undo move (Cmd+Z) | Flip board | —
            ○ Against engine / ○ Engine vs engine / ○ Analysis /
            ○ Two players / ○ Tournament                       (round radios in the mode
                                                               row and Game menu; persisted)
            Opponent engine ▸ ✓<each registered engine>        (VsEngine only; radio, persisted;
                                                               mirrored by the pinned-header
                                                               Opponent combo, LOT 23)
            White engine ▸ / Black engine ▸ ✓<each engine>     (Engine vs engine and
                                                               Tournament; mirrors the panel
                                                               White/Black selectors; radio)
            Analysis engine ▸ ✓Auto / ✓<each registered engine> (every mode; radio;
                                                               mirrored by the pinned-header
                                                               combo in Analysis mode, LOT 24)
View:       ✓ Automatic analysis | ✓ Coach | ✓ Visual hints | ✓ Arrows |
            ✓ Destination colors | ✓ 3D board | ✓ Shadows | ✓ Reflections
                                                               (checkable, persisted)
            — | 3D renderer ▸ ✓Auto / GPU / CPU                 (radio, persisted;
                            `SIMPLECHESS_3D_SOFTWARE=1` overrides it)
            Language ▸ ✓System default, English, Français, Italiano,
                            Deutsch, Español                   (see §Languages)
            Theme ▸ ✓System / Light / Dark                     (radio, persisted;
                            command-bar button cycles the same setting)
Help:       About SimpleChess… (F1) | — | Show log / diagnostics…
```

Normative details:

- **Checkable/radio state is persisted** in settings (§Persistence) and
  the checkmark always shows the current value (MandelF Julia/Language
  pattern). Toggling applies immediately, no restart. Selecting a
  different playing engine while a match runs also applies immediately
  by restarting it with the new pairing (no silent wait for the next
  Play); a background-paused Tournament in another mode is left alone.
  In VsEngine a changed Opponent engine restarts a pending opponent
  search on the opponent's turn.
- **Shortcuts are claims**: every shortcut shown in a menu must work
  from anywhere in the window (Slint keyboard handling, ignoring
  text-field focus for letters). A shortcut that only
  works sometimes is a bug, not a deviation.
- **Status bar** (bottom strip, MandelF §5.2 pattern): left = live
  status text (turn, "Engine thinking — depth 3…", verbatim errors);
  right = static gray hint, localized (`tip.hints`, e.g. "Click:
  select/move | Cmd+Z: undo | F1: About").
- **Tooltips**: every interactive control (toolbar buttons,
  toggles, FEN buttons, hint button, history buttons) carries a
  localized tooltip (`tip.*` keys). The board is the standing
  exception (owner decision 2026-12-30): neither the 2D squares nor
  the 3D board surface carries a tooltip — the mouse dwells on the
  board permanently — and hovering a square sets no status text
  either. Exceptions, MandelF-style: top-level menu names, the
  Language submenu and its children.
- **Export dialog**: PGN/FEN export is a dialog window with read-only
  monospace text + Copy + Close buttons (see §Deliberate deviations).
- About dialog: `SimpleChess v{Display}` title line, one-line engine
  description (internal engine, offline), full `v{Full}` line, and the
  command list (click-to-move, promotion, shortcuts). Open via Help
  menu and **F1**. Each engine bullet (grouped Multi-core /
  Single-core) is followed by the technique tags the engine actually
  implements (l10n `feat.*` keys from `engines::feature_keys` —
  PVS, transposition table, quiescence, ordering, reductions,
  tapered evaluation/PST, …; twins share the base list, multi-core
  adds the deterministic parallel root search).

Hint shortcut decided (owner decision 2026-12-30): `H` from the
keyboard — bare `h` and shift+`h` (`H`) both trigger Hint, the Game
menu shows the `H` suffix. The shortcut is ignored while the FEN text
field has focus (the field lives in the separate load-position window,
so the main window never sees the keypress — structural), and
Ctrl/Alt/Meta+H never trigger it.

## Languages (EFIGS)

MandelF §5.13 rule, adapted: every user-visible string exists in five
languages — English, Français, Italiano, Deutsch, Español.

- **Mechanism** (`src/l10n.rs`): one table `key -> [en, fr, it, de, es]`;
  lookup `tr(key, args…)` with `{0}`, `{1}`… placeholders (same set in
  every language, checked by test). UI code never hardcodes display
  strings — including coach sentences (template keys + facts as args),
  opening names (`opening.*` keys) and status/countdown texts.
- **Selection**: View → Language submenu. Entries are **autonyms**
  (always untranslated): System default, English, Français, Italiano,
  Deutsch, Español. Checkmark persisted in the `Language` setting
  (`auto` default); applies **live** (Slint re-renders on property
  changes: read the current code at lookup time, never cache translated strings
  in widgets/state).
- **`auto` resolution**: follow the system UI language when it is one
  of the five (`LANG`/`LC_ALL`/`LANGUAGE` prefix, e.g. `it_IT.UTF-8` →
  `it`), else English. Explicit `en|fr|it|de|es` overrides. Unknown
  codes → English. Missing keys → English row; unknown keys → key text.
- **Never localized**: file schemas, settings keys, FEN, PGN, CLI flags,
  log/diagnostics headers (diagnostic surface stays English, MandelF
  precedent), SAN piece letters and board piece letters (`PNBRQK`
  universal, recorded deviation below).

## Versioning (X.Y.Z.B)

MandelF lockstep semantics, single environment:

- `X.Y` = function set (same X.Y ⇒ same user-visible functions);
  `X.Y.Z` = interface (same X.Y.Z ⇒ identical menus/labels/shortcuts/
  file schemas); `B` = compilation counter of the same X.Y.Z source
  (never changes behavior): **B increments on every compilation**
  (owner rule 2026-12-11) via `build.rs` + `build-counter.txt`, so the
  built binary's `FULL` always differs from the previous build's.
  Z = bugfix/tweak, Y = new feature/behavior, X = upheaval.
  Docs/refactors never change X.Y.Z alone (they still increment B,
  like every compilation).
- **Bump rule**: the version moves only to stamp a new intent set
  (a feature/behavior the previous release does not have). Fixes and
  refactors ride along with the next bump, unless the owner explicitly
  asks for a patch release.
- **Single source**: `src/version.rs` holds the `MAJOR/MINOR/PATCH` and
  `DISPLAY` literals; `BUILD` and `FULL` are *generated* by `build.rs`
  into `$OUT_DIR/built.rs` (included from `version.rs`) from X.Y.Z plus
  the incremented `build-counter.txt` — never edit a generated value by
  hand. `Cargo.toml` `version` mirrors `X.Y.Z` only (Cargo semver has
  no 4th component); a unit test asserts
  `format!("{MAJOR}.{MINOR}.{PATCH}") == env!("CARGO_PKG_VERSION")` and
  that `FULL` is `X.Y.Z.<BUILD>` with BUILD ≥ 1. The release gate
  compares only X.Y.Z (B is per-compilation noise by design); the
  `Current:` line below shows the base `X.Y.Z.0`.
- **Display rule**: window title and short labels show
  `SimpleChess v{DISPLAY}` (`X.Y` when Z=0, else `X.Y.Z`; build never
  shown). About dialog, log/diagnostics and `--diag` show `FULL`.
- **Current: `0.17.0.0`** (released 2026-12-31; tag
  `simplechess-v0.17.0.416`, build `0.17.0.416`; previous release
  0.16.0.0, tag `simplechess-v0.16.0.414`). Update this line in
  the same commit as any bump; `tools/check_release.py` fails the
  release if it disagrees with `src/version.rs` or the newest tag.
- **Milestone-close rule (no silent accumulation)**: when a milestone's
  user-visible intents are complete, stamp them in the same change —
  bump MINOR for the new function set (PATCH only for behavior-preserving
  releases), move the `CHANGELOG.md` Unreleased entries under the new
  version heading, and update the Current line above. Never let several
  feature waves pile up under one development version: the window title
  (`DISPLAY`) must visibly move when functions land. (Per-version
  milestone stamps are recorded in `CHANGELOG.md`.)
- **Engine versions are separate**: each registered engine carries its
  own version in `EngineInfo` (e.g. `qwen4basalt 0.3.0`, `random 0.1.1`) and
  bumps it whenever its playing behavior changes. Changing an engine
  does not by itself bump the app version; adding/removing an engine
  from the registry changes the user-visible function set and **does**
  (Y bump, per the rule above). Match PGN/standings always cite
  engine id + version, so results stay reproducible per build.

## Tags & releases

- Tag format: `simplechess-vX.Y.Z.B` (e.g. `simplechess-v0.1.0.0`).
- Artifact: built only for the local platform into `dist/`, named
  `SimpleChess-<X.Y.Z.B>-<platform>.dmg` on macOS (a compressed disk
  image containing `SimpleChess.app`, bundle built by the `packaging/`
  script from `src/version.rs`) and `.tar.gz` elsewhere (e.g.
  `SimpleChess-0.1.0.0-macos-arm64.dmg`).
- Every version bump is published (tag + GitHub release with artifact
  and **English** release notes) **when a release is requested**; keep
  the last 2 releases. Ordinary builds never bump, tag, or publish.

## "Generate the application"

"Generate/build the app" always means: `cargo build --release` for the
local platform only, artifact into `dist/`. **Do not touch the
version, do not tag, do not push/publish** unless explicitly requested.

## Build / run / test

```sh
export CARGO_TARGET_DIR="$TMPDIR/simplechess-target"   # SSD scratch, repo on NAS
cargo build                        # dev build
cargo test                         # unit suite (PLAN.md §9 + below)
cargo run                          # opens the window
cargo run --release -- --selfcheck # headless spot checks, exit 1 on failure
cargo run --release -- --diag      # version/platform + per-engine bench numbers
cargo run --release -- --bench     # host CPU capability (int/float/memory + perft)
cargo run --release -- --match qwen4basalt random --games 2 --depth 3
                                     # headless engine clash, prints results
python3 tools/check_release.py     # release gate: l10n/version/tag coherence
```

A release-quality build has **0 warnings**. Performance numbers are
only ever taken from `--release`. On Windows use `run.bat` with the same
arguments (MSVC toolchain when the VS C++ build tools exist, otherwise
the installed gnu/MinGW toolchain; headless commands work identically).

## Tests and conformance gates

Three layers, mirroring MandelF (SelfCheck binary + `tools/check-i18n.py`
gate + CHANGELOG "Verified:" lines):

1. **`cargo test`** — the `PLAN.md` §9 suite (board/engine/analysis),
   plus: l10n parity (every row has 5 non-empty cells, identical
   placeholder sets, unknown key/code → English, `auto` resolves);
   version mirror test (§Versioning); settings tolerance (corrupt file
   → defaults, enum whitelist).
2. **`--selfcheck`** (headless CLI in `main.rs`, MandelF SelfCheck
   pattern: `ok:`/`FAIL:` lines, exit 1 on first failure, no window):
   perft spot values (`perft(1..3)` from startpos = 20/400/8902, and
   Kiwipete depth 2 = 2039) via a `perft` helper in `board.rs`;
   mate-in-1 and free-queen engine spots; eval symmetry spot;
   l10n stats (rows > 0, zero incomplete); **conformance loop over
   every registered engine** (mate-in-1, free queen, legal ranked
   moves, tiny-deadline complete ranking) — a new AI engine must pass it without
   new test code, only registration. Run it in every milestone report.
3. **`tools/check_release.py`** (stdlib only, exit 1 = do not release):
   l10n table integrity re-checked from source, `src/version.rs` vs
   `Cargo.toml` vs the `Current:` line above vs newest
   `simplechess-v*` tag, and a source-language scan (no non-English
   prose in sources outside the `src/l10n.rs` table). Run before any
   tag/release.

`--diag` bench (MandelF standard-workload pattern): fixed positions
(startpos, Kiwipete FEN), fixed depth 3, **per registered engine**
(Random excluded), prints engine id / nodes / ms / nodes-per-sec
+ best move and score — this is how engine speed is compared
before they play. Record numbers in `CHANGELOG.md` whenever engine
performance changes; a regression claim without a `--diag` run does not
exist. `--bench` measures the host CPU itself (fixed-duration
single-threaded integer/float/memory workloads + perft rate) so `--diag`
numbers can be read against the machine.

## Log / diagnostics

`src/log.rs`: thread-safe in-memory ring of the last **200** lines,
`HH:mm:ss␣␣message` (engine thread logs here too). Help → Show log /
diagnostics… opens a read-only monospace window (Copy + Close buttons):

```text
SimpleChess   v{Full}        (open time, OS/arch, Rust/Slint versions)
=== Engine ===               analysis depth/time budget, last depth
=== Saved settings ===       Language, mode, toggles (as in file)
=== Event log ===            the 200-line ring, or (empty)
```

## Persistence (settings.json)

MandelF §7 pattern, no new dependency (tiny dedicated parser in
`settings.rs`; all values are codes/bools/ints, so no escaping ever
appears in the file):

- Location: per-user data dir, hand-rolled path (no `dirs` crate):
  macOS `~/Library/Application Support/SimpleChess/`, Linux
  `$XDG_CONFIG_HOME/simplechess/` or `~/.config/simplechess/`, Windows
  `%APPDATA%/SimpleChess/`. File: `settings.json`.
- Fields (defaults): `Language` (`"auto"`), `Theme`
  (`"system"|"light"|"dark"`, default `"dark"` → Slint
  `ColorScheme`), `Mode` (`"engine"|"match"|"tournament"|"analysis"|"two"`), `AnalysisOn`/`CoachOn`/
  `ShowHints` (true), `ShowArrows` (true), `MoveColors` (true), `Board3D` (false),
  `Board3DRenderer` (`"auto"`|`"gpu"`|`"software"`, default
  `"auto"`), `Board3DShadows` (true), `Board3DReflections` (true),
  `Flipped` (false),
  `Multicore` (false: engine
  selectors list single-core engines; true: multi-core engines),
  `PlayerColor` (`"white"|"black"|"random"`),
  `OpponentEngine` (`"qwen4basaltsc"`), `AnalysisEngine` (`"auto"`: second
  match engine in Engine vs Engine mode, otherwise the first engine of
  the active core pool; selectable from the Game menu and, in Analysis
  mode, from the mirrored pinned-header combo, LOT 24),
  `MatchWhite`/`MatchBlack` (`"qwen4basaltsc"`/`"glimmersc"`),
  `MatchGames` (2, presets 2–128), `MatchDelayMs` (0/500/1500),
  `BudgetTime` (false), `BudgetDepth` (2: 1/2/4/8), `BudgetTimeMs`
  (1000: 250..64000 presets), `PanelWidth` (372: 344..520 logical px,
  right-panel width, LOT 30), `WindowWidth`/`WindowHeight`/`WindowX`/
  `WindowY` (0 = unset; logical px, written by the Slint UI only).
  Every settings change is saved immediately.
  Engine ids unknown to the registry (engine removed/renamed) →
  fall back to the default engine (`"qwen4basaltsc"`), never a crash.
- **Load tolerance**: missing/corrupt file → defaults, no error shown;
  ints clamped, unknown enum strings → defaults. **Save**: on window
  close and on any settings change, best-effort (never blocks closing,
  never crashes). The current game/position is **never** auto-persisted —
  every launch starts a fresh game (MandelF "view not persisted" rule).
  Explicit user saves are separate: File → Save/Load game stores JSON
  game files in `<data-dir>/games/` (start FEN + UCI history + context
  settings, undo stack rebuilt on load; MandelF zones/favorites pattern).
  `SIMPLECHESS_GAMES_DIR` overrides that directory (used by tests).

## Engine modules (multi-AI)

Different AIs author engines against the same contract
(`PLAN.md` §4.2bis/§5.9). Rules:

- Two files per author, always: every engine ships as a multi-core
  version (`src/engines/multicore/<id>.rs`, id `<id>`,
  `multicore: true`) and a single-core twin
  (`src/engines/singlecore/<id>sc.rs`, id `<id>sc`,
  `multicore: false`), both implementing `ChessEngine` with `info()` —
  `name`/`author`/struct name, engine ids and file names are all
  derived from the name of the AI model that wrote the engine (owner
  request 2026-12-22; never arbitrary codenames), `version` is that
  engine's own (§Versioning). Ids are lowercase, stable forever
  (settings, CLI and match PGNs cite them). The twin runs the same search/evaluation
  sequentially (polling `ctx.tick()`) and returns the same rankings
  for the same request; one variant without the other is incomplete.
- Registration is one entry in `src/engines/mod.rs`, made by whoever
  integrates. Display names carry no `SC` suffix (owner request
  2026-12-18): a multi-core engine shows a ⚡ suffix via
  `engines::display_name`, its single-core twin shows the same base
  name plain — folder, `multicore` flag and registry id (`…sc`) are
  where the core mode lives, not the UI name. Nobody edits another AI's engine file in the same change
  unless asked; a coordinator session may replace e.g. `glimmer.rs` only
  on owner request.
- An engine may be either a parameterised baseline
  (`AlphaBetaEngine` + `EngineConfig`) or a
  fully custom search/eval — the contract only demands: ranked legal
  candidates, side-to-move score discipline (§5.6 conversion at the
  boundary), and `SearchContext::tick()` polling so the UI, matches
  and `--diag` can always stop it. New AI-authored engines must also
  exploit every available CPU core (ENGINE_SPEC.md §3.11: deterministic
  parallel root search with scoped workers polling the same
  deadline/cancel, aggregated nodes, results identical for any
  thread count) and ship their single-core twin (`sc`, `multicore:
  false`, sequential search polling `ctx.tick()`) in the same
  delivery (ENGINE_SPEC.md §1/§3.11, owner request 2026-12-22: two
  versions — one single-core and one multi-core — are mandatory for
  every engine). No UI, no I/O, no network, no processes inside an
  engine. Ever.
- Landing checklist for a new engine: both files + both registrations →
  `cargo test` (conformance loop covers it automatically) →
  `--selfcheck` shows the new engine PASS → TODO row closed with
  `Verified:` → `CHANGELOG.md` line with id/author/version.
- Breaking the trait (`ChessEngine`/`SearchRequest` shape) is an app
  interface change: app Y bump, every registered engine updated in
  the same change, deviation recorded below. Silent trait drift is a
  regression class of its own.
- Match fairness invariants live in `PLAN.md` §5.9 (equal budgets,
  alternating colors, fresh instances per game, seed in PGN):
  no special cases, ever — "this engine is slower" is measured by
  `--diag`, not compensated in matches.

## Error dialogs

Every user-facing error is shown as a **dialog**, never only as a
status-bar line: window title (what failed), the concrete reason
(verbatim error text), a solution hint, and a primary action button
that applies the fix. One dialog at a time (`App::show_error`);
the same error also lands in the log and the status bar.

Current error sites and their actions:

- Invalid FEN load → "Invalid position (FEN)" + hint to check/retry
  → action **Edit FEN** (focuses the FEN field)
- Same engine on both match sides → action **Set Black to \<first
  different engine\>** (repairs the pair; settings load also
  auto-repairs a persisted same-vs-same pair)
- Engine thread failure (`EngineEvent::SearchFailed` or
  `EngineEvent::MatchFailed`) → action **New game** (reset position)
  plus a secondary **Show log / diagnostics** button; stale failures
  (`request_id` matches no pending slot, or `match_id` is not the
  current runner) are logged and ignored without a dialog
- Illegal engine output (`EngineEvent::EngineFault`, or a match game
  ending `IllegalMove`) → title "Illegal move by engine", message
  naming engine + offending move + reason, hint that the game is lost
  by forfeit; human games keep the forfeit text in the status panel
  until the next game, matches continue with the next game

New error sites must go through `show_error()` with l10n title/hint
keys — an error that only sets `engine_status` is a review blocker.

## Feedback port (log file, state snapshot, console)

The running program exposes everything needed to analyze its behavior
**locally and offline** (a LAN socket never reaches the internet):

- **TCP command port** (`src/feedback.rs`): GUI launches bind
  `127.0.0.1:8765` by default (localhost only); LAN exposure is an
  explicit opt-in via `--port 0.0.0.0:8765`. Connect (`nc <host> 8765`),
  send one command per line, read the reply followed by the
  `SimpleChess> ` prompt. Same command set as the console below;
  commands run on the UI thread and the handler wakes the Slint UI
  (event loop / repaint). Anyone who can reach the port can drive the app
  (`new`/`load`/`undo`/`quit` included) — never expose it beyond a
  trusted LAN. Client lines are capped (8 KiB) with a read timeout;
  a bind failure (port taken, e.g. second instance) is logged and
  shown as a startup error dialog. Move/disable with `--port ADDR|off`
  / `SIMPLECHESS_BIND=ADDR` / `SIMPLECHESS_PORT=N|ADDR|off`.
  This is the only feedback socket allowed in the tree; socket tokens
  remain only in `src/feedback.rs` (enforced by `tools/check_release.py`).

- **Debug-only UI command port** (`#[cfg(debug_assertions)]` builds
  only; same listener/protocol in `src/feedback.rs`, capture/input
  helpers in `src/debug_ui.rs`): debug builds bind `127.0.0.1:8766` by
  default (localhost only). Override with `SIMPLECHESS_DEBUG_PORT=off`
  (disable), a bare port number `N` (`127.0.0.1:N`), or a full `ADDR`
  (explicit LAN opt-in). Distinct debug banner
  (`SimpleChess debug port. Type 'help'.`), same prompt and the
  feedback port's console commands, plus: `shot [path]` writes a PNG
  screenshot of the main window (default path
  `simplechess-shot-<unix_ms>.png` in the temp dir; on Windows a full
  native window GDI capture including the menu bar and any open popup
  inside the window rect, on other platforms Slint's content-only window
  snapshot; reply `saved <path> (<w>x<h>)`), `click <x> <y>
  [left|right]`, `move <x> <y>`, and `key <combo>` (modifiers
  `ctrl`/`control`, `shift`, `alt` plus named keys or a single ASCII
  alphanumeric key; e.g. `ctrl+z`, `esc`, `f5`). Coordinates are
  window-relative physical pixels matching the `shot` image;
  `click`/`move`/`key` use real OS input and are Windows-only
  (unsupported error elsewhere). `help` lists both debug and feedback
  commands; any other line falls back to the normal console dispatcher
  (`state`, `fen`, `mode`, `startmatch`, `quit`, ...). On Windows the
  debug UI commands (`shot`, `click`, `move`, `key`, `help`) execute
  directly on the debug port's client connection thread, so they keep
  working while a native Win32 menu is open (its modal message loop
  blocks the UI thread); console fallbacks still run on the UI thread
  and therefore wait while a modal menu is open (the client gets an
  empty reply after the 10 s timeout). Debug commands are logged briefly
  (`debug: ...`). A bind failure is logged and ignored (no startup
  dialog). Never expose either port beyond a trusted LAN.

- **Log file**: every `log::add` line is mirrored to
  `<data-dir>/logs/simplechess-YYYY-MM-DD.log` (append, UTC timestamps).
  Override with `SIMPLECHESS_LOG=off|stderr|/path/to/file.log`.
  Key events are instrumented: startup, mode changes, user moves
  (UCI+FEN), engine choices (engine/depth/score), analysis results,
  match start/game results, FEN load failures, console commands,
  errors. `tail -f` it while someone plays.
- **State snapshot**: the GUI atomically rewrites
  `<data-dir>/state.json` whenever observable state changes (move,
  search progress, mode, match event): version, mode, full FEN,
  turn/check/game-over, history, selection/legal targets, top
  candidates (score/depth/PV), pending flags, settings summary,
  match records+standings, engine status, log file path. This is how
  an external reader answers "what is the current position?" without
  looking at the screen. Override/disable with
  `SIMPLECHESS_STATE_FILE=/path/state.json|off`.
- **Console** (`--console` flag, or `SIMPLECHESS_CONSOLE=1`): a stdin
  command thread feeds the UI thread; commands execute on the main
  thread and print to stdout: `ping`, `state`, `fen`, `board`,
  `moves`, `eval`, `engines`, `settings`, `log [N]`, `new [color]`,
  `undo`, `hint`, `mode <vs|match|tournament|analysis|two>`,
  `load <FEN>`, `matchengines <white> <black>`, `play`,
  `startmatch`, `starttournament`, `stopmatch`, `quit`, `help`.
  `play` is the Play transport (resume a paused runner / continue the
  current position in Engine vs Engine / start a series in Tournament);
  `startmatch` starts a fresh single Engine vs Engine game from
  startpos; `starttournament` starts a fresh Tournament series in
  Tournament mode. With a FIFO it drives a running GUI from scripts:
  `./run.sh --console < fifo > out.log &`.

## Source language & commits

**All source files are in English — no exceptions in code.** This
covers every file in the tree, present and future:

- Rust sources (`src/**/*.rs`, tests, examples): identifiers, module
  and file names, comments, doc comments, `#[test]` names and assert
  messages, panic/error strings that stay internal, and the English
  fallback row of every l10n entry.
- Scripts and tooling (`tools/check_release.py`, `packaging/*`):
  code, comments and output messages in English.
- Docs: every `.md` file in this repo is English, `PLAN.md`
  included — update it in English when intents change.
- The **only** non-English content permitted anywhere is data inside
  the l10n table in `src/l10n.rs` (the fr/it/de/es cells) plus the
  language autonyms shown in the Language menu. UI code must never
  embed translated prose inline: `tr("key", args)` or it does not ship.
- Symbols are not prose: checkmarks (`✓`), chess glyphs (v2+) and
  notation strings (FEN/PGN/SAN, always English letters) are exempt
  by nature, not by exception.
- Commit subjects: English, imperative, scoped —
  `engine: quiescence stand-pat cutoff`, `simplechess 0.1.0.0: first
  playable build` for release commits (MandelF style).
- Git author for all commits in this repo: the global config
  (Francesco Ferrara) unless told otherwise. Before any first push or
  release, audit staged files for secrets/local paths (global AGENTS
  rule).

## Deliberate deviations (kept, documented)

Recorded here so they are never mistaken for oversights. Add new ones
in this section (with rationale) *before* shipping; owner-pending
decisions live in `QUESTIONS.md`.

- **Menu bar + status bar added** over `PLAN.md` §6 (which had only a
  toolbar row). Rationale: MandelF house pattern — canonical menus,
  checkable persisted state, status strip; toolbar mirrors the same
  actions. This supersedes PLAN §2 "no persistence" only for the
  settings fields in §Persistence.
- **UI is EFIGS, not Italian-only.** Supersedes the original
  "Interface: Italiano" wording of `PLAN.md` §2/§6: Italian is the
  `it` row (and the owner's `auto` will normally resolve to it).
  Rationale: MandelF §5.13 standing decision. Default `auto` →
  system → English fallback.
- **Export via clipboard dialog**, not native save dialogs. Rationale:
  no new dependency allowed (`PLAN.md` §2); Slint std has no native
  file dialog.
- **SAN and board piece letters stay English** (`PNBRQK`) in every UI
  language. Rationale: notation is a file/display format, like FEN;
  localizing piece letters per language is a v2 decision, not v1.
- **`src/` instead of MandelF's `source/`** folder scheme. Rationale:
  Cargo idiomatic layout wins for a single-stack Rust repo; the rest of
  the scheme (`packaging/`, `dist/`, `screenshots/`, docs at root) is
  kept.
- **Window bounds** are persisted by the Slint UI as logical
  size/position (`WindowWidth`/`WindowHeight`/`WindowX`/`WindowY`).
- **Version has a 4th component B** that Cargo cannot store; mirrored
  in `Cargo.toml` as X.Y.Z + `src/version.rs` as single source, kept
  coherent by test + `tools/check_release.py`.
- **Engines register at compile time; nothing is loaded dynamically**
  and no external/UCI binaries are spawned (offline rule, `PLAN.md`
  §1). Adding an engine today means recompiling with its module
  registered; a plugin/dynamic loader is a v2 owner decision
  (`PLAN.md` §12), never a silent addition.
- **Engine-vs-engine v1 is pairwise only** (one chosen pair, colors
  alternating). Round-robin tournaments over the whole registry are
  future work (§12 of the plan), built on the same `match.rs`
  standings — not a second runner.
- **One extra dependency: `image` (PNG only)** for decoding the
  embedded piece PNGs (`assets/pieces/`, generated by
  `tools/make_pieces.py`) into Slint images (`src/pieces.rs` /
  `src/slint_ui.rs`); Slint std ships no image decoder, PNG-only keeps
  the footprint minimal. This amends the plan's original two-crate
  list by owner request (piece images instead of letter rendering).
- **Iced migration abandoned (owner decision, 2026-12-11)**: a spike
  and a fuller prototype were built and then dropped at the owner's
  request ("non lo voglio"); all Iced code, the dependency, the
  feature gate and the `--iced` flag were removed. Do not restart an
  Iced migration without a new owner decision recorded here and in
  PLAN.md §12.
- **Slint is the only UI since 0.9.0.0** (owner decision 2026-12-11):
  bare launches open the Slint window (port increments 1–3 reached
  parity: menus, dialogs, charts, shortcuts, bounds, drag). **Legacy
  eframe/egui fallback removed (owner decision, 2026-12-22)**: the
  `--egui` window, `eframe` dependency, `muda` native macOS menu and
  egui-only code were deleted; `src/app.rs` keeps only UI-free shared
  helpers. **License: GPL-3.0** — owner decision 2026-12-12: the
  program adopts Slint's GPLv3 terms too (`LICENSE` = GPL-3.0-only
  text, Cargo `license = "GPL-3.0-only"`), replacing the previous MIT
  terms; distribution is under GPLv3 obligations (source availability
  for distributed binaries).
- **Slint port adds `arboard`** (clipboard copy actions): Slint 1.19
  std has no clipboard API.
- **Slint 1.19 native-menu checkmark quirk (2026-12-23)**: Slint's
  menu activation toggles a checkable item's `checked` property before
  running `activated`, which removes a plain one-way `checked:`
  binding; and the Muda/Win32 adapter skips updating a native menu item
  when its cached entry looks unchanged, so re-clicking the current
  item also leaves it unchecked. Mandated pattern for native checkable
  menu groups: all radio-style groups (mode radios, engine lists,
  Analysis engine list including Auto via the dedicated menu-only
  `analysis-choices` model, Language, Theme, 3D renderer) are one-way
  repeater items rebuilt with fresh model Rc identities when the selection may have
  changed; menu-selection callbacks start a non-bypassable two-refresh-
  tick countdown (always wait both ticks, even if the selection signature
  changed) so Muda first observes the activation toggle and then applies
  the fresh model's checked state, while non-menu signature changes
  rebuild immediately when the countdown is zero. Only the eight direct
  View toggles (Automatic analysis, Coach, Visual hints, Arrows, Destination
  colors, 3D board, Shadows, Reflections) use a two-way `checked <=> root.<flag>` binding with the root
  bool flag declared `in-out` (Slint rejects two-way links to `in`
  properties). Never use title-prefix checkmark hacks or
  `checkable: false` for these items. Re-test native menu checkmarks
  after any Slint upgrade.
- **wgpu is the 3D engine (owner request 2026-12-30, LOT 20B)**:
  `wgpu` (native default features: Vulkan Windows/Linux, Metal
  macOS, DX12 fallback Windows; no web feature), `pollster` (blocking
  init/readback on the UI thread) and `bytemuck` (vertex buffers)
  are added dependencies. Rationale: GPU triangles replace the
  software rasterizer for the 3D board while keeping visual parity
  (shadows, planar reflections, arrow overlay); the software
  rasterizer remains the fallback in tests, when no adapter is
  available, and under `SIMPLECHESS_3D_SOFTWARE=1`. Offscreen
  rendering only — no wgpu surface is presented to the window
  (the texture is read back into the same RGBA buffer Slint already
  consumes), so the offline/no-window-for-headless-CLI rules hold.
  This amends the plan's original crate list by owner request, like
  the `image` and `arboard` deviations above.
