# AGENTS.md — SimpleChess (Rust / eframe, offline)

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

- One repo, one environment: Rust 2021 + `eframe`/`egui` + `shakmaty`,
  single binary, **100% offline at runtime** (no external engine, no
  internet, no downloads; the sole socket is the local feedback TCP
  port, §Feedback port — LAN/localhost traffic only, never egress).
- **Engines are pluggable and AI-authored**: one `src/engines/<id>.rs`
  module per authoring AI behind the `ChessEngine` trait, registered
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
  src/                       // code (Cargo idiomatic layout — deliberate
                             //   deviation from MandelF's source/, §below)
    main.rs                  // entry point + CLI (--selfcheck/--diag/--bench/--match/--console/--port)
    app.rs board.rs engine.rs           // per PLAN.md §3
    analysis.rs              // M4 coach/openings — not created yet
    engines/                 // one module per AI author + mod.rs registry
      mod.rs ember.rs qwen4.rs deepseek.rs argon.rs random.rs
    match.rs                 // engine-vs-engine runner (pure, §6.6)
    feedback.rs              // TCP feedback command port (§Feedback port)
    pieces.rs                // embedded piece PNGs → egui textures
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

MandelF pattern, adapted to the single egui window: a real menu bar —
on macOS the **native NSMenu system menu bar** via muda (see
§Deliberate deviations), elsewhere the egui `TopBottomPanel` menu bar
as fallback (never both) — while the `PLAN.md` §6 toolbar/panels stay
as the working surface below it. Menus are canonical; toolbar
buttons mirror the same actions with the same l10n keys and the same
enabled/disabled state.

Menu structure (all labels via l10n keys; `Cmd` = platform primary
modifier — ⌘ on macOS, Ctrl elsewhere; egui maps this via
`Modifiers::COMMAND`):

```text
File:       New game as White (Cmd+N) | New game as Black | New game (random color)
            — | Load position… (Cmd+O, focuses the FEN field) |
               Save game… (Cmd+Shift+S) | Load game… (same Game files dialog)
               Copy FEN | PGN… (Cmd+S, opens the export dialog) | — | Exit (Cmd+Q)
Game:       Hint (decide key in QUESTIONS.md before shipping — see below)
            — | Undo move (Cmd+Z) | Flip board | —
            ○ Against engine / ○ Engine vs engine / ○ Analysis / ○ Two players
                                                              (round radios in the
                                                              egui menu; persisted.
                                                              Native macOS menu keeps
                                                              the Mode ▸ check submenu)
            Difficulty ▸ ✓1 Beginner … ✓5 Advanced             (radio, persisted)
            Opponent engine ▸ ✓<each registered engine>        (radio, persisted)
            Analysis engine ▸ ✓<each registered engine>        (radio, persisted)
View:       ✓ Automatic analysis | ✓ Coach | ✓ Visual hints    (checkable, persisted)
            — | Language ▸ ✓System default, English, Français, Italiano,
                            Deutsch, Español                   (see §Languages)
            Theme ▸ ✓System / Light / Dark                     (radio, persisted;
                            command-bar button cycles the same setting)
Help:       About SimpleChess… (F1) | — | Show log / diagnostics…
```

Normative details:

- **Checkable/radio state is persisted** in settings (§Persistence) and
  the checkmark always shows the current value (MandelF Julia/Language
  pattern). Toggling applies immediately, no restart.
- **Shortcuts are claims**: every shortcut shown in a menu must work
  from anywhere in the window (egui `ctx.input` keyboard check each
  frame, ignoring text-field focus for letters). A shortcut that only
  works sometimes is a bug, not a deviation.
- **Status bar** (bottom strip, MandelF §5.2 pattern): left = live
  status text (turn, "Engine thinking — depth 3…", verbatim errors);
  right = static gray hint, localized (`tip.hints`, e.g. "Click:
  select/move | Cmd+Z: undo | F1: About").
- **Tooltips**: every interactive control (toolbar buttons, difficulty,
  toggles, FEN buttons, hint button, board squares on hover via status)
  carries a localized tooltip (`tip.*` keys). Exceptions, MandelF-style:
  top-level menu names, the Language submenu and its children.
- **Export dialog**: egui has no native file dialog without a new crate;
  PGN/FEN export is a dialog window with read-only monospace text +
  Copy + Close buttons (recorded deviation, §below). No new dependency
  for this in v1.
- About dialog: `SimpleChess v{Display}` title line, one-line engine
  description (internal engine, offline), full `v{Full}` line, and the
  command list (click-to-move, promotion, shortcuts). Open via Help
  menu and **F1**.

Open question (record in `QUESTIONS.md`, decide before M3): the Hint
shortcut. Candidates: `S` key (board-focused), `Cmd/Ctrl+H`. Do not
ship a menu item advertising a shortcut that does not exist.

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
  (`auto` default); applies **live** (egui re-renders every frame:
  read the current code at lookup time, never cache translated strings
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
- **Current: `0.11.0.0`** (in development, unreleased). Update this line
  in the same commit as any bump; `tools/check_release.py` fails the
  release if it disagrees with `src/version.rs` or the newest tag.
- **Milestone-close rule (no silent accumulation)**: when a milestone's
  user-visible intents are complete, stamp them in the same change —
  bump MINOR for the new function set (PATCH only for behavior-preserving
  releases), move the `CHANGELOG.md` Unreleased entries under the new
  version heading, and update the Current line above. Never let several
  feature waves pile up under one development version: the window title
  (`DISPLAY`) must visibly move when functions land. (0.1.0.0 covered
  scaffold+engines; 0.2.0.0 stamps the playable app: vs-engine play,
  engine-vs-engine matches, native menus, feedback port, piece images,
  error dialogs, history/thinking panel; 0.3.0.0 stamps M4 study aids
  (coach, hanging pieces, openings, material) plus the M5 polish pass
  and the whole-repo audit fixes; 0.4.0.0 stamps the registration of
  the Qwen4 engine (its own blind implementation, engine v0.1.0);
  0.5.0.0 stamps the DeepSeek engine registration (its own blind
  implementation, engine v0.1.0); 0.6.0.0 stamps the Argon engine
  registration (its own blind implementation, engine v0.1.0);
  0.7.0.0 stamps the Spark engine registration (its own blind
  implementation, engine v0.1.0, parallel multi-core root search over
  a tapered PeSTO-style evaluation); 0.8.0.0 stamps the Orion engine
  registration (its own blind implementation, engine v0.1.0, parallel
  full-window root search over material + piece-square evaluation);
  0.9.0.0 stamps the Slint UI as the default window (`--egui`
  fallback; owner decision 2026-12-11; license adopted as GPLv3
  on 2026-12-12); 0.10.0.0 stamps the recovered single-core
  Qwen4 0.1.1 engine (`qwen4sc`) registered alongside the
  multi-core Qwen4 0.2.0; 0.11.0.0 stamps the derived
  single-core Spark 0.1.0 engine (`sparksc`) registered
  alongside the multi-core Spark 0.1.0 (no mono-core past
  in git, so a sequential derivation, not a recovery).)
- **Engine versions are separate**: each registered engine carries its
  own version in `EngineInfo` (e.g. `ember 0.1.0`, `random 0.1.0`) and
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
cargo run --release -- --match ember random --games 2 --depth 3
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
   → defaults, out-of-range level clamped, enum whitelist).
2. **`--selfcheck`** (headless CLI in `main.rs`, MandelF SelfCheck
   pattern: `ok:`/`FAIL:` lines, exit 1 on first failure, no window):
   perft spot values (`perft(1..3)` from startpos = 20/400/8902, and
   Kiwipete depth 2 = 2039) via a `perft` helper in `board.rs`;
   mate-in-1 and free-queen engine spots; eval symmetry spot;
   l10n stats (rows > 0, zero incomplete); **conformance loop over
   every registered engine** (mate-in-1, free queen, legal ranked
   moves, tiny-deadline abort) — a new AI engine must pass it without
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
+ best move and score — this is how Ember vs Qwen4 speed is compared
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
SimpleChess   v{Full}        (open time, OS/arch, Rust/egui versions)
=== Engine ===               level, analysis depth/time budget, last depth
=== Saved settings ===       Language, level, mode, toggles (as in file)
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
  (`"system"|"light"|"dark"`, default `"system"` → egui
  `ThemePreference`), `Level` (3, clamp 1..5),
  `Mode` (`"engine"|"match"|"analysis"|"two"`), `AnalysisOn`/`CoachOn`/
  `ShowHints` (true), `Flipped` (false), `PlayerColor`
  (`"white"|"black"|"random"`), `OpponentEngine`/`AnalysisEngine`
  (`"ember"`), `MatchWhite`/`MatchBlack` (`"ember"`/`"qwen4"`),
  `WindowWidth`/`WindowHeight`/`WindowX`/`WindowY` (0 = unset;
  logical px, written by the Slint UI only).
  Engine ids unknown to the registry (engine removed/renamed) →
  fall back to `"ember"`, never a crash.
- **Load tolerance**: missing/corrupt file → defaults, no error shown;
  ints clamped, unknown enum strings → defaults. **Save**: on window
  close and on any settings change, best-effort (never blocks closing,
  never crashes). The current game/position is **never** auto-persisted —
  every launch starts a fresh game (MandelF "view not persisted" rule).
  Explicit user saves are separate: File → Save/Load game stores JSON
  game files in `<data-dir>/games/` (start FEN + UCI history + context
  settings, undo stack rebuilt on load; MandelF zones/favorites pattern).
  `SIMPLECHESS_GAMES_DIR` overrides that directory (used by tests).
- Window bounds are not restored in v1 (fixed initial 1150×760);
  recorded deviation below (same call macos-swift made).

## Engine modules (multi-AI)

Different AIs author engines against the same contract
(`PLAN.md` §4.2bis/§5.9). Rules:

- One file per author: `src/engines/<id>.rs` implementing
  `ChessEngine` with `info()` — `author` names the model that wrote
  it, `version` is that engine's own (§Versioning). Ids are lowercase,
  stable forever (settings, CLI and match PGNs cite them).
- Registration is one entry in `src/engines/mod.rs`, made by whoever
  integrates. Nobody edits another AI's engine file in the same change
  unless asked; a coordinator session may replace e.g. `ember.rs` only
  on owner request.
- An engine may be either a parameterised baseline
  (`AlphaBetaEngine` + `EngineConfig`, the v1 `ember`/`qwen4`) or a
  fully custom search/eval — the contract only demands: ranked legal
  candidates, side-to-move score discipline (§5.6 conversion at the
  boundary), and `SearchContext::tick()` polling so the UI, matches
  and `--diag` can always stop it. New AI-authored engines must also
  exploit every available CPU core (ENGINE_SPEC.md §3.11: deterministic
  parallel root search with scoped workers polling the same
  deadline/cancel, aggregated nodes, results identical for any
  thread count). No UI, no I/O, no network, no
  processes inside an engine. Ever.
- Landing checklist for a new engine: file + registration →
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
- Engine thread failure (`EngineEvent::Failed`) → action **New game**
  (reset position) plus a secondary **Show log / diagnostics** button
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
  commands run on the UI thread and the handler wakes egui via
  `request_repaint`. Anyone who can reach the port can drive the app
  (`new`/`load`/`undo`/`quit` included) — never expose it beyond a
  trusted LAN. Client lines are capped (8 KiB) with a read timeout;
  a bind failure (port taken, e.g. second instance) is logged and
  shown as a startup error dialog. Move/disable with `--port ADDR|off`
  / `SIMPLECHESS_BIND=ADDR` / `SIMPLECHESS_PORT=N|ADDR|off`.
  This is the one socket allowed in the tree (enforced by
  `tools/check_release.py`: socket tokens only in `feedback.rs`).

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
  `undo`, `hint`, `mode <vs|match|analysis|two>`, `load <FEN>`,
  `matchengines <white> <black>`, `startmatch`, `stopmatch`,
  `quit`, `help`. With a FIFO it drives a running GUI from scripts:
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
  no new dependency allowed (`PLAN.md` §2); egui has no file dialog.
- **SAN and board piece letters stay English** (`PNBRQK`) in every UI
  language. Rationale: notation is a file/display format, like FEN;
  localizing piece letters per language is a v2 decision, not v1.
- **`src/` instead of MandelF's `source/`** folder scheme. Rationale:
  Cargo idiomatic layout wins for a single-stack Rust repo; the rest of
  the scheme (`packaging/`, `dist/`, `screenshots/`, docs at root) is
  kept.
- **Window bounds not persisted by egui** in v1 (initial size only).
  Rationale: egui window geometry persistence needs extra plumbing;
  revisit if the owner asks (macos-swift made the same call). The
  Slint port does persist logical size/position
  (`WindowWidth`/`WindowHeight`/`WindowX`/`WindowY`, increment 3).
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
  `tools/make_pieces.py`) into egui textures in `src/pieces.rs`.
  egui 0.29 core ships no image decoder; PNG-only keeps the footprint
  minimal. This amends the plan's original two-crate list by owner
  request (piece images instead of letter rendering).
- **Native macOS menu bar via `muda`** (`src/app.rs`, macOS-only
  dependency): egui's in-window menu bar is not a real macOS menu, so
  on macOS the canonical File/Game/View/Help menus are installed as
  the NSApp main menu (event handler forwards to a channel +
  `request_repaint`, rebuilt when menu-relevant state changes). The
  egui menu bar remains as fallback on other platforms and whenever
  the native menu cannot be installed — never both at once.
- **Iced migration abandoned (owner decision, 2026-12-11)**: a spike
  and a fuller prototype were built and then dropped at the owner's
  request ("non lo voglio"); all Iced code, the dependency, the
  feature gate and the `--iced` flag were removed. eframe/egui is the
  only UI. Shared modules (`feedback.rs`, `pieces.rs`) exposing no
  egui types remains as harmless boundary hygiene. Do not restart an
  Iced migration without a new owner decision recorded here and in
  PLAN.md §12.
- **Slint is the default UI since 0.9.0.0** (owner decision
  2026-12-11): bare launches open the Slint window (port increments
  1–3 reached parity with the egui surface: menus, dialogs, charts,
  shortcuts, bounds, drag); `--egui` keeps the legacy window as an
  explicit fallback. **License: GPL-3.0** — owner decision
  2026-12-12: the program adopts Slint's GPLv3 terms too
  (`LICENSE` = GPL-3.0-only text, Cargo `license = "GPL-3.0-only"`),
  replacing the previous MIT terms; distribution is under GPLv3
  obligations (source availability for distributed binaries).
- **Slint port adds `arboard`** (clipboard copy actions in the
  `--slint` UI): Slint 1.19 std has no clipboard API, while the egui
  path uses `ctx.copy_text` and needs no clipboard crate.
