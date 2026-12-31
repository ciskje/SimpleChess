# SimpleChess — Implementation Plan (interchangeable engines by different AIs)

> A Rust chess program, **100% offline**: you play against the computer
> in a simple window, with plenty of help — hints, coach, position
> analysis, study. The chess engine is **implemented in Rust inside
> the program** (alpha-beta search): no external engine, no child
> processes, no internet (the only sockets: the local feedback TCP port and,
> in debug builds only, the local debug UI command port, §1).
> It must work on the first try: no baroque
> architectures, no out-of-scope features.
>
> **Central purpose**: the program hosts **interchangeable chess
> engines written by different AIs** (e.g. a "Qwen4" engine and a
> "Glimmer" engine), all behind the same interface (§4.2bis/§5), so the
> user can play against the chosen opponent and, above all, **pit
> them against each other** (Engine vs Engine mode and the `--match`
> CLI, §6.6) under equal, reproducible conditions.
>
> **Read `AGENTS.md` first** (next to this file): it holds the owner's
> development rules (menus, EFIGS languages, versioning, tests,
> TODO/CHANGELOG loop). Where this plan says "interface in Italian" or
> "no persistence", `AGENTS.md` §Languages/§Persistence win: Italian is
> one of the 5 UI languages (never hardcoded strings) and settings
> persist in `settings.json`. Deliberate deviations are listed in
> `AGENTS.md` §Deliberate deviations.

---

## 0. How to use this document

Read `AGENTS.md` first: it holds the owner's development rules
(menus, EFIGS languages, versioning, tests, TODO/CHANGELOG loop)
and wins where this plan conflicts with it (see the header note
above). This plan is the product blueprint: goals (§1), module
contracts (§4), engine/match behavior (§5), interface and study
aids (§6–§7). The implementation milestones (§8) shipped long
ago; §9–§11 record the test/acceptance bar that still applies.

---

## 1. Goals and out of scope

### Goals (v1)

A desktop app with a single window that, once built (`cargo build`),
needs nothing else:

- you play a game against the **chosen engine** among those registered
  (§5.9 registry in `src/engines/mod.rs` — the single source of truth
  for the current engine list), at the header Budget; there is no
  difficulty-level setting (owner decision 2026-12-28: the Level
  parameter was dead — persisted but never read by play — and was
  removed; the internal `Opponent{level}` purpose stays, always 5);
- you can pit **two registered engines** against each other in
  automatic games: `Engine vs Engine` for a single game (fresh from
  startpos, or continuing the current board position with its move
  history) and `Tournament` for a multi-game series (colors alternate
  every game, identical move budget for both, standings and exportable
  PGN; §6.6) — also from the command line
  (`--match qwen4basalt <engine-id>`, §5.9), without opening the window;
- a comfortable board, legal moves highlighted on click;
- while you play, the app helps you: suggested best move, position
  evaluation, hanging pieces, comments on your moves ("good",
  "inaccuracy", "mistake", "blunder"), opening name;
- an *Analysis/Study* mode: free board, move both colors, engine
  active on every position, position from FEN, move list, PGN export.

### What "offline" means here

- At **runtime**: zero network, zero downloads, zero external processes
  (no Stockfish, no external UCI engine, no downloaded databases). The
  only sockets allowed are the local feedback TCP command port and, in
  debug builds only (`#[cfg(debug_assertions)]`), the local debug UI
  command port (`src/feedback.rs` plus `src/debug_ui.rs`, AGENTS.md
  §Feedback port): LAN/localhost only, never an outbound connection -
  binding is on by default at GUI launch (`127.0.0.1:8765`; LAN bind
  is explicit opt-in), disable with `--port off` / env; the debug UI
  port defaults to `127.0.0.1:8766` in debug builds only and is
  disabled with `SIMPLECHESS_DEBUG_PORT=off` (release builds never
  open it).
- At **build** time: `slint`, `shakmaty` and `image` come from crates.io
  the first time (`cargo build`); afterwards the executable is autonomous.
- No networking/engine crates: the only dependencies are those in §2.

### Out of scope for v1 — do NOT implement

- external engines or the UCI protocol toward other programs, and no
  dynamic loading of binaries: the engine registry is compile-time (§5.9);
- multi-engine round-robin tournaments in the UI (v1 = pairwise matches; §12);
- clocks/game timers, online play, accounts, databases;
- sounds, animations, customizable themes;
- neural networks, transposition tables, downloaded opening books;
  opening tables are static in code only (§7.4);
- any dependency beyond those in §2.

---

## 2. Binding technical choices

| Concern | Choice | Why |
|---|---|---|
| Language | Rust 2021, stable edition | Required |
| Chess rules | **`shakmaty`** crate | Legal moves, FEN, castling, en passant, promotion, mate/stalemate already correct and tested. Do not reinvent them. |
| Engines | **Common `ChessEngine` trait in `src/engine.rs` + compile-time registry in `src/engines/`** (§5.9): shared alpha-beta baseline, one module per authoring AI | Total offline, no external binary; every AI writes its file behind the same contract and they get played against each other |
| Match | Pure runner in `src/match.rs` (rules, standings, PGN), used by UI and `--match` CLI | The same fair game in-window and headless; testable without a GUI |
| Evaluation | Material + piece-square tables + mobility (§5.5) | Classic, simple, surprisingly effective at depth 3–4 |
| GUI | **Slint** (the only window since 0.9.0.0; legacy egui/eframe fallback removed 2026-12-22) | Standard widgets with platform styling (native-feel menus/dialogs) |
| Engine thread | 1 dedicated thread + `std::sync::mpsc`, `AtomicBool` cancellation flag | No tokio/async: smaller error surface |
| Randomness for easy levels | Tiny xorshift64* PRNG written in `engine.rs` | No extra crate |
| Interface | EFIGS l10n keys via `src/l10n.rs` (see AGENTS.md §Languages; "Italian" elsewhere in this plan = the `it` row, never hardcoded) | House habit from MandelF |
| Persistence | Tolerant `settings.json` (AGENTS.md §Persistence): language, selected engines, mode; the game in progress is never saved | Like MandelF: resume preferences, not state |

Exact dependencies live in `Cargo.toml` (single source; added crates
and their rationale are recorded in AGENTS.md §Deliberate
deviations). `shakmaty` is isolated in `src/board.rs` (§4.1); no
other file may know shakmaty internals.

Only prerequisite on the machine: Rust (`rustup`). Nothing else.

---

## 3. Project structure

Few files, each with a single responsibility:

```text
SimpleChess/
├── Cargo.toml
├── PLAN.md                  ← this file (owner edits intents here)
├── AGENTS.md                 ← development rules (menus/languages/versioning/tests)
├── assets/pieces/            ← embedded piece PNGs (tools/make_pieces.py)
├── run.sh / run.bat          ← launchers (release build on SSD scratch)
└── src/
    ├── main.rs               ← entry point: Slint window or CLI
    │                           (--selfcheck / --diag / --bench / --match / --console / --port, §5.9)
    ├── app.rs                ← UI-free helpers: saved games, snapshot JSON,
    │                           console dispatch, presets
    ├── slint_ui.rs           ← Slint window state, handlers, view refresh
    ├── board.rs              ← the ONLY file talking to shakmaty (§4.1)
    ├── engine.rs             ← ChessEngine trait, shared types, configurable
    │                           alpha-beta baseline, PRNG (§5)
    ├── engines/
    │   ├── mod.rs            ← REGISTRY: EngineInfo of every engine +
    │   │                           create_engine(id) (§5.9)
    │   ├── multicore/        ← parallel engines (multicore: true):
    │   │   │                     glimmer.rs mistral5nanopyroclast.rs
    │   │   │                     museember11.rs
    │   │   │                     deepseekv41flash1214.rs qwen4basalt.rs
    │   └── singlecore/       ← sequential engines (multicore: false):
    │       │                     argon.rs
    │       │                     mistral5nanopyroclastsc.rs
    │       │                     museember11sc.rs deepseekv41flash1214sc.rs
    │       │                     qwen4basaltsc.rs
    │       └── random.rs     ← Random engine (match/CLI smoke tests only)
    ├── match.rs              ← engine-vs-engine runner: color schedule,
    │                           adjudication, standings, PGN (§6.6)
    ├── feedback.rs           ← TCP feedback command port (AGENTS.md §Feedback port)
    ├── debug_ui.rs           ← debug-only screenshot/Win32 input helpers (AGENTS.md §Feedback port)
    ├── pieces.rs             ← embedded piece PNG bytes → Slint images
    ├── version.rs l10n.rs settings.rs log.rs   ← workflow modules (AGENTS.md)
    └── analysis.rs           ← coach move classification, hanging pieces,
                                opening, material (§7; milestone M4)
```

Rules:

- `slint_ui.rs` holds the Slint UI and state; it uses `board.rs` for
  anything chess-related, never `shakmaty` directly. `app.rs` holds the
  UI-free shared helpers (saved games, snapshot JSON, console dispatch).
- `engine.rs` knows nothing about the UI: it receives FEN + parameters,
  returns typed results over a channel. It must never block the UI.
- **`src/engines/<multicore|singlecore>/<id>.rs` = one file per
  authoring AI per variant**: every engine ships **two mandatory
  versions** — multi-core (`multicore/<id>.rs`, id `<id>`,
  `multicore: true`) and single-core twin
  (`singlecore/<id>sc.rs`, id `<id>sc`, `multicore: false`,
  sequential search, same ranking), §1/§3.11 of ENGINE_SPEC.md
  (owner request 2026-12-22); ids, display/author names, struct names
  and file names are derived from the writing AI model's name (owner
  request 2026-12-22). `singlecore/` also holds the legacy
  sequential engines. Display names carry no `SC` suffix: the ⚡
  marker on multi-core names is the only UI distinction between a
  multi-core engine and its single-core twin (registry ids keep the
  `sc` suffix forever).
  An engine knows
  only `board.rs` + the types in `engine.rs`; never UI, never I/O, never
  network. Registering = one line in `engines/mod.rs` (stable id, never
  rename it: settings, CLI and match PGNs cite it).
- `match.rs` is pure (no UI): the same `run_match` serves the UI
  thread, the `--match` CLI and tests.
- `analysis.rs` is pure (no UI): functions testable with `cargo test`.
- No `unsafe`. No `unwrap()` on user input (pasted FEN): use `Result` /
  error messages shown in the UI.
- No spawning processes or opening sockets anywhere in the code
  (checklist §11 verifies this with grep).

---

## 4. Module contracts

### 4.1 `board.rs` — shakmaty adapter

Defines its own types (no shakmaty types exposed outside):

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Color { White, Black }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PieceKind { King, Queen, Rook, Bishop, Knight, Pawn }

impl PieceKind {
    pub fn material_value(self) -> i32;  // P100 N320 B330 R500 Q900 K20000
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Square(u8);   // 0 = a1 … 63 = h8

#[derive(Clone, Debug)]
pub struct Move {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<PieceKind>,
    pub captured: Option<PieceKind>,  // set when the move is a capture
    pub uci: String,                  // "e2e4", "e7e8q" (promotion)
}

#[derive(Clone)]
pub struct Board {
    chess: shakmaty::Chess,  // private: use only via the methods below
}
```

Methods (adapt syntax to the pinned shakmaty version, keep signatures
and semantics):

- `Board::startpos() -> Board`
- `Board::from_fen(s: &str) -> Result<Board, String>` — understandable
  error message if the FEN is invalid.
- `board.to_fen() -> String`
- `board.turn() -> Color`
- `board.piece_at(sq: Square) -> Option<(Color, PieceKind)>`
- `board.legal_moves() -> Vec<Move>` — all legal moves
- `board.legal_from(sq: Square) -> Vec<Move>` — for UI highlighting
- `board.play(m: &Move) -> Result<(), String>` — `Board` is `Clone`;
  search plays by cloning (shakmaty copies are cheap bitboards)
- `board.play_uci(uci: &str) -> Result<(), String>`
- Undo is handled in `app.rs` with a FEN stack: push the current FEN
  before each move, undo = pop + `from_fen`. (No internal undo in
  `Board`: search does not need it.)
- `board.is_check() / is_checkmate() / is_stalemate() / is_draw()`
- `board.move_list_uci() -> Vec<String>` — `app.rs` reconstructs it
  from the played-move history (reset whenever a FEN is loaded).
- `board.attacked_by(color: Color) -> HashSet<Square>` — squares
  attacked by a color (hanging pieces §7.3, mobility §5.5). If shakmaty
  exposes no direct attacker list, build it by unioning, for each piece
  of the color, the squares it would reach with a pseudo-legal move
  under its movement rules (king included).
- `board.attackers_of(sq: Square) -> Vec<(Color, PieceKind)>` — which
  pieces attack a square (needed by §7.3 and its tests).

`Square`: conversions `from_coords(file, rank)`, `file()`, `rank()`,
`from_uci("e4") -> Option<Square>`, `to_uci() -> String`, and
`mirror_vertical()` (rank → 7−rank, for piece-square tables).

### 4.2 Engine types (`engine.rs`)

Scores exist in two forms, **never mix them**:

- *Search-internal*: from the perspective of the side to move (natural
  negamax, §5.3), in centipawns, with `const MATE: i32 = 100_000`.
- *Public* (`Score` below): always **White's perspective**. Conversion
  happens exactly once, at the engine boundary (§5.6).

```rust
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Score {
    Cp(i32),        // centipawns, White's perspective (+ = White better)
    Mate(i32),      // mate in N moves for White if N > 0, for Black if
                    // N < 0. E.g. Mate(-2): Black mates in 2.
}

pub struct Candidate {
    pub rank: u32,              // 1 = best
    pub score: Score,           // White's perspective
    pub depth: u32,             // completed search depth
    pub move_uci: String,       // the candidate move
    pub pv: Vec<String>,        // principal variation in UCI
}

pub enum SearchPurpose {
    Opponent { level: u8 },     // 1..=5, §5.7: choose the move to play
    Analysis,                   // eval bar, top-3, coach: always the best
    Match,                      // engine-vs-engine: always the best (§6.6)
}

pub type EngineId = &'static str;   // stable: "qwen4basalt" | "glimmer" | "random" | …

pub struct SearchRequest {
    pub engine_id: EngineId,    // which registered engine to run (§5.9)
    pub fen: String,
    pub request_id: u64,
    pub purpose: SearchPurpose,
    pub multipv: u32,           // 1 for a pure opponent, 3 for analysis
    pub max_depth: u32,         // set by app.rs (table §5.2)
    pub time_ms: u64,           // maximum budget; on expiry the last
                                // *completed* depth is used
    pub seed: u64,              // deterministic: low-level PRNG and the
                                // Random engine; in matches = f(match, move)
}

pub enum EngineCmd {
    Search(SearchRequest, Arc<AtomicBool>),
    StartMatch(MatchRequest, Arc<AtomicBool>),   // type in match.rs (§6.6)
    Quit,
}

pub enum EngineEvent {
    Info { request_id: u64, depth: u32, nodes: u64,
           candidates: Vec<Candidate> },
    Done { request_id: u64, depth: u32, nodes: u64,
           candidates: Vec<Candidate>, chosen_uci: String },
    MatchGameStarted { match_id: u64, game_index: u32,
                       white: EngineId, black: EngineId, fen: String },
    MatchMove { match_id: u64, game_index: u32, ply: u32, uci: String,
                engine_id: EngineId, nodes: u64, score: Score,
                book: bool },
    MatchMoveEvaluated { match_id: u64, game_index: u32, ply: u32,
                         score: Score },
    MatchSearchProgress { match_id: u64, engine_id: EngineId, depth: u32,
                          nodes: u64, candidates: Vec<Candidate> },
    MatchGameEnded { match_id: u64, record: GameRecord },
    MatchEnded { match_id: u64, games: Vec<GameRecord> },
    EngineFault { request_id: u64, engine_id: EngineId, move_uci: String,
                  reason: String, purpose: SearchPurpose },
    SearchFailed { request_id: u64, message: String },
                      // invalid FEN / unknown engine id: UI shows it,
                      // stale request ids are ignored
    MatchFailed { match_id: u64, message: String },
                      // engine thread panicked during a match; ignored
                      // when the runner was already stopped/cancelled
}
```

`app.rs` computes `max_depth`/`time_ms` from the table in §5.2 (so the
engine thread stays dumb).

### 4.2bis Common engine interface (`ChessEngine`)

Every registered engine — baseline or its own search — implements this
trait. It is the **only** contract between an engine and the rest of
the program: replacing a file in `src/engines/` must never require
changes elsewhere.

```rust
pub struct EngineInfo {
    pub id: EngineId,               // stable, e.g. "qwen4basalt"
    pub name: &'static str,         // shown in UI, e.g. "Qwen4 Basalt"
    pub author: &'static str,       // who wrote it (the model name)
    pub version: &'static str,      // the ENGINE's own version, independent
                                    // of the app: e.g. "0.1.0"
    pub description_key: &'static str, // l10n key (AGENTS.md §Languages)
}

pub struct SearchContext<'a> {
    pub deadline: Instant,
    pub cancel: &'a AtomicBool,
    pub nodes: u64,
}
impl SearchContext<'_> {
    /// Call at every node (or every N): increments `nodes` and returns
    /// true when the search must abort (deadline passed or cancelled).
    /// Custom searches MUST use it, otherwise UI/matches cannot stop
    /// them — a contract requirement, verified by the §9 tests.
    pub fn tick(&mut self) -> bool;
}

pub struct SearchOutput {
    pub depth: u32,                 // depth of the last completed iteration
    pub nodes: u64,                 // for --diag and match statistics
    pub ranked: Vec<Candidate>,     // ALL root moves, sorted,
                                    // rank 1 = best (White-perspective score)
}

pub trait ChessEngine: Send {
    fn info(&self) -> EngineInfo;
    fn search(&mut self, board: &Board, req: &SearchRequest,
              ctx: &mut SearchContext) -> Option<SearchOutput>;
    // None = cancelled mid-search (ctx.cancel): the caller discards it.
    // Deadline expiry never yields None: search returns the last
    // completed depth, or a deterministic complete static depth-0
    // ranking if no depth completed (§5.3).
}
```

Move choice ≠ engine: the *policy* lives outside engines, in
`engine.rs` — `choose_candidate(ranked, purpose, seed) -> &Candidate`
(applies §5.7 for `Opponent{level}`, rank 1 for `Analysis`/`Match`).
Two different engines in a match therefore both play "their best",
and a Beginner level makes anyone play badly, not just the baseline.

Registry (`src/engines/mod.rs`, the single registration point):

```rust
pub fn all_engines() -> Vec<EngineInfo>;                 // order = UI order
pub fn create_engine(id: EngineId) -> Option<Box<dyn ChessEngine>>;
pub const DEFAULT_ENGINE: EngineId = "qwen4basalt";
```

`App`/thread never know the individual engines: unknown id →
`create_engine` returns `None` → `EngineEvent::SearchFailed` shown in UI.

### 4.3 App state (`app.rs`)

```rust
enum Mode {
    VsEngine { player: Color },   // you play the chosen engine
    EngineMatch,                  // one engine-vs-engine game on the shared
                                  // board: starts fresh, or continues the
                                  // current position preserving the move
                                  // list (§6.6)
    Analysis,                     // free board (study)
    TwoPlayers,                   // two humans on one screen
    Tournament,                   // multi-game engine series (colors
                                  // alternate, standings, score chart, §6.6)
}

struct App {
    board: Board,
    fen_stack: Vec<String>,       // for undo
    history_uci: Vec<String>,     // played moves (opening name/PGN)
    mode: Mode,
    multicore_filter: bool,       // engine selector filter (default true: multi-core only)
    opponent_engine: EngineId,    // VsEngine opponent (default "qwen4basalt")
    analysis_engine: EngineId,    // analysis/coach/hint engine (default "qwen4basalt"):
                                  // separate from the opponent so the coach stays
                                  // consistent even if you swap opponent mid-game
    match_white: EngineId,        // match selectors (§6.6)
    match_black: EngineId,
    match_games: u32,             // default 2 (colors alternate)
    match_budget: MatchBudget,    // FixedDepth(3) default, §6.6
    match_delay_ms: u64,          // 0 = instant, for watching games
    match_records: Vec<GameRecord>,
    match_id: u64,
    match_running: bool,
    selected: Option<Square>,
    legal_targets: Vec<Move>,
    hint_move: Option<String>,    // UCI of the hint arrow
    candidates: Vec<Candidate>,   // latest analysis results (top-3)
    search_depth: u32,            // depth of the last Info received
    last_move: Option<(Square, Square)>,
    flipped: bool,
    analysis_on: bool,            // engine analyzes every position (default: on)
    coach_on: bool,               // move comments (default: on)
    show_hints: bool,             // hanging pieces etc. (default: on)
    coach_message: Option<String>,
    pending_promotion: Option<(Square, Square)>, // piece-choice popup
    engine_tx: Sender<EngineCmd>,
    cancel: Arc<AtomicBool>,      // cancels the running search
    request_id: u64,              // increments with every new search
    fen_input: String,            // FEN text box
    game_over: Option<String>,    // "Checkmate — you win" etc.
}
```

`EngineMatch` is the single-game mode on the shared board: Play starts
one fresh game from startpos at startpos or a terminal position, or
continues the current game from the current board/turn with its move
history preserved. `Tournament` is the multi-game series mode (Games
selector, alternating colors, standings and score-by-game chart, §6.6).

---

## 5. The engines (`engine.rs` = framework + baseline, `src/engines/` = one multi-core + one single-core file per AI)

This section describes the **baseline** (`AlphaBetaEngine` in
`engine.rs`): a negamax alpha-beta with quiescence search,
piece-square tables and iterative deepening with a time budget.
Depth 3–4 with quiescence: more than enough for a training opponent
and sensible suggestions (it is not Stockfish: **never promise the
user "objective" evaluations** — they are those of whichever engine
is analyzing).

The baseline is one implementation of the `ChessEngine` trait
(§4.2bis) with parameters in `EngineConfig` (§5.9); the historical
baseline configuration stays as the shared reference in `engine.rs`
tests. **Qwen4 is implemented and registered**
(v0.1.0): its previous variant-config source was emptied and
unregistered (2026-12-11), then Qwen4 authored it from scratch from
the standalone `ENGINE_SPEC.md` under an isolation rule — that session
must not read any other engine's implementation (see the spec).
Other AIs may likewise replace their
file with their own search/evaluation without touching the rest of
the program. §5.9 defines configurations, the registry and the
headless CLI.

Time budgets are always respected: the UI never blocks for more than
one frame, search runs on a dedicated thread.

### 5.1 Thread and lifecycle

- One thread owns everything: receives `EngineCmd` over `mpsc`, runs
  searches synchronously, sends `EngineEvent` over another `mpsc`.
- Per-request cancel tokens: each `Search`/`StartMatch` command carries
  its own write-once `Arc<AtomicBool>` token created by the UI (created
  cleared, set to `true` to cancel); the engine thread only reads it and
  never resets a token. This replaces the former single shared cancel
  flag; the `ChessEngine` trait and `SearchRequest` are unchanged. A
  cancelled or superseded search emits neither `Done` nor `EngineFault`.
  The UI tracks the latest request ids per kind (sentinel `0` means
  none) so queued stale searches are skipped.
- `Quit`: the UI cancels its live search/match tokens, sends `Quit`,
  and the thread exits (called when the window is about to close).
- Invalid FEN in a `Search`: sends `SearchFailed { request_id,
  message }` only while that request is still current and uncancelled
  (a stale/cancelled bad request is silent) and continues (the thread
  never dies on bad input).
- Match failure: a panic in `StartMatch` sends `MatchFailed { match_id,
  message }` only while the match's cancel token is still cleared.
- Every event carries `request_id`: **the UI silently discards events
  with a stale id** (the user moved while the engine was thinking).
  This prevents "phantom" moves.
- `Search(req)`: the thread creates the engine via
  `engines::create_engine(req.engine_id)` (unknown id → `SearchFailed`),
  builds `Board` from the FEN and
  `SearchContext{deadline: now + req.time_ms, cancel, nodes: 0}`, calls
  `engine.search(...)`. The baseline emits `Info` as it completes
  depths (the baseline lives in the thread: its iterative deepening
  calls a callback toward the channel — implement it as an internal
  `search_with_progress` method used by the thread; a custom engine
  may simply return the final `Output` without `Info`).
- `StartMatch(req)`: the thread runs `match::run_match` (§6.6)
  synchronously, translating progress into `EngineEvent::Match*`
  (discarded if `match_id` is stale). During a match a `Search` does
  not interrupt the sequence: the UI in `EngineMatch` sends no single
  searches; stopping the match sets its own cancel token.
- Final choice: `choose_candidate(output.ranked, req.purpose, req.seed)`
  (§4.2bis) produces `Done.chosen_uci`. Engines never choose "at what
  level to play": they only rank.

### 5.2 Search keys per request type

`app.rs` translates (§5.2/§5.7) the user request into
`max_depth` / `time_ms` / `multipv`:

| Case | max_depth | time_ms | multipv |
|---|---|---|---|
| Opponent level 1 (Beginner) | 1 | 100 | 1 |
| Opponent level 2 (Easy) | 2 | 250 | 1 |
| Opponent level 3 (Medium) | 3 | 600 | 1 |
| Opponent level 4 (Hard) | 3 | 800 | 1 |
| Opponent level 5 (Advanced) | 4 | 1500 | 1 |
| Continuous analysis (bar/top-3/coach) | 4 | 1200 | 3 |
| Hint button | 4 | 1500 | 3 |
| Match (fixed-depth budget) | N (for both) | 10_000 (safety ceiling) | 1 |
| Match (fixed-time budget) | 64 (time wins) | M ms for both | 1 |

Important note: with `analysis_on` active **and** the engine to move,
VsEngine's searches on the position are:

- **Same engine for opponent and analysis** (the common case): **one
  single** search with `purpose = Opponent{level}` but Analysis
  parameters (multipv 3, depth 4, 1200 ms): the `Info`/`Done`
  candidates feed bar, top-3 and coach, **and** the opponent's move
  is chosen from `Done` by applying the level rule (§5.7) to the
  complete root-move list of the last completed depth (not just the
  exposed top-3).
- **Different engines**: two queued searches on the same thread —
  first Analysis (`analysis_engine`, multipv 3, depth 4, 1200 ms;
  this also completes the coach's before/after comparison), then
  Opponent (`opponent_engine`, level parameters, multipv 1). After
  the engine replies, a fresh Analysis search runs on the new
  position for the user's next turn. (Implemented deviation from
  the original one-search rule, required by distinct engines.)

With `analysis_on` off, an Opponent search starts with the level
parameters from the table. In Analysis `purpose = Analysis` and no
move is ever played automatically. Superseding a pending search of
the same kind sets `cancel`; queueing the other kind never does.

Which engine in each `SearchRequest.engine_id`:

- VsEngine: the **opponent** plays with `opponent_engine`; continuous
  analysis/coach/hint with `analysis_engine` (separate default, so
  swapping opponent mid-game does not contaminate coach comparisons,
  which need one consistent yardstick, §7.2). With `analysis_on` off
  and only the Opponent search running, `engine_id = opponent_engine`.
- Match: `engine_id` = the engine of the side to move, identical
  budget for both (§6.6). Never two different budgets in one game.

### 5.3 Search algorithm

Structure (`Search` is an internal thread struct holding
`deadline: Instant`, `nodes: u64`, `cancel: &AtomicBool` — i.e. the
`SearchContext` fields):

```rust
// Returns (internal side-to-move score, PV in UCI), or None to abort
// the current subtree on deadline expiry/cancellation; the root wraps
// deadline aborts with the last completed depth / static depth-0
// fallback, and returns None from search() only on cancellation.
fn negamax(&mut self, board: &Board, depth: u32, ply: u32,
           alpha: i32, beta: i32) -> Option<(i32, Vec<String>)>

fn quiescence(&mut self, board: &Board, ply: u32,
              alpha: i32, beta: i32) -> Option<(i32, Vec<String>)>
```

Rules (follow literally):

1. **Time/cancellation check**: increment a counter every 2048 nodes;
   whenever `nodes % 2048 == 0` verify
   `Instant::now() >= deadline || cancel.load()` → return `None`
   (abort this subtree; the root distinguishes deadline from cancel).
2. **Terminals** (before generating moves): checkmate →
   `(-MATE + ply as i32, [])` (the farther the mate, the less bad:
   the engine prefers delaying immediate mate); stalemate or draw
   → `(0, [])`.
3. **`depth == 0`** → delegate to `quiescence` (§5.4). Note: whoever
   just suffered captures must be able to reply.
4. **Generate legal moves** from `board.legal_moves()`, **order them**
   (§5.5), for each: clone the board, play the move, call
   `negamax(child, depth-1, ply+1, -beta, -alpha)`; the move's score
   is `−score_child`; on `None` → propagate `None` immediately.
5. **PV**: keep the best move's `Vec<String>` as
   `[move.uci] + pv_child`. No triangular-array tables: a `Vec` at
   depth ≤4+quiescence is plenty fast and far easier to write well.
6. Standard fail-soft alpha-beta (return the best score found, even
   outside the window).

**Root (iterative deepening)** — in `run_search(req)`:

```text
board = Board::from_fen(req.fen)          // or SearchFailed { .. }
moves = board.legal_moves()
if moves.is_empty() → Done with chosen_uci = "" (game over, UI handles)
if moves.len() == 1 → immediate Done with that single move (no search)

for depth in 1..=req.max_depth:
    results = []
    for m in moves (already ordered from the previous depth, §5.5):
        window = if req.multipv == 1 { normal alpha-beta at the root:
                                      first move full-window, then
                                      (updated_alpha, +inf) }
                 else { full window (-inf, +inf) for every root move }
        r = negamax(child, depth-1, ...)   // None → abort this depth
        if r is None → cancel: return None; deadline: use last completed
                       depth, or complete static depth-0 ranking if none
        results.push((score, m, pv))
    sort results by score descending (side-to-move)
    save as `last_completed`
    send Info { request_id, depth, candidates: top req.multipv converted (§5.6) }
    if best score is mate in 1 (internal >= MATE - 100) → exit now
    if now >= deadline → exit
chosen = choose(§5.7) from last_completed
send Done { ..., candidates: top multipv, chosen_uci: chosen.uci }
```

Why full-window at the root with multipv 3: candidate scores must be
*comparable* for `Info`/coach; with multipv 1 the root alpha window
saves ~30-50% of the time.

### 5.4 Quiescence search

Same signature as `negamax` without `depth`. Rules:

1. `stand_pat = evaluate(board)` (side-to-move, §5.5).
2. If the side to move is **in check**: no stand-pat (standing still
   is not an option): search **all** legal moves with alpha-beta;
   if there are none → mate, `(-MATE + ply, [])`.
3. Otherwise: `best = stand_pat`; if `stand_pat > alpha` update alpha
   (and empty PV); if `alpha >= beta` → cutoff, return.
4. Search **captures only** (`m.captured.is_some()`, capture
   promotions included), MVV-LVA ordered: score =
   `−quiescence(child, ply+1, −beta, −alpha)`; update best/PV as in
   negamax. Identical time check (every 2048 nodes).
5. Safety cap: if `ply > 32` return `stand_pat` (or the best already
   computed): avoids explosions in capture battles.

### 5.5 Evaluation (`evaluate(board, cfg) -> i32`, side-to-move)

Sum, all from White's perspective, then flip the sign if Black is to
move. Weights live in `EngineConfig` (§5.9): the historical baseline uses
exactly the historical values below (mobility 2, bishop pair 30,
extras off); a different configuration changes only weights —
`evaluate` stays one single function:

```text
score_white = Σ white pieces (material + PST) − Σ black pieces (material + PST)
            + cfg.mobility * (white_attacked_squares − black_attacked_squares)
            + cfg.bishop_pair if a color has both bishops, per color
            + cfg.passed_pawn * Σ passed pawns (per-rank bonus §5.9)
            + cfg.pawn_shield * Σ pawns in front of own king (squares adjacent
              to the king's square toward the promotion side)
```

- Material: `PieceKind::material_value()` from `board.rs`.
- PST: **middlegame** tables below, written **from the 8th rank to
  the 1st** (first written row = rank 8). To avoid index mistakes use
  exactly this function:

```rust
fn pst_value(table: &[i32; 64], color: Color, sq: Square) -> i32 {
    let file = sq.file() as usize;            // 0..7 = a..h
    let white_idx = (7 - sq.rank() as usize) * 8 + file;  // table: rank8 first
    match color {
        Color::White => table[white_idx],
        Color::Black => table[sq.rank() as usize * 8 + file], // vertically mirrored
    }
}
```

  Mandatory test (§9): a white pawn on `e7` is worth more than the
  same on `e2`; a knight on `d5` more than on `a1`; a black pawn on
  `e2` mirrored is worth the same as a white pawn on `e7`. If a test
  fails, your index is wrong: fix the index, not the tests.

Tables (White perspective, rank 8 → rank 1, left→right a→h):

```rust
const PST_PAWN: [i32; 64] = [
    0,  0,  0,  0,  0,  0,  0,  0,
    50, 50, 50, 50, 50, 50, 50, 50,
    10, 10, 20, 30, 30, 20, 10, 10,
    5,  5,  10, 25, 25, 10, 5,  5,
    0,  0,  0,  20, 20, 0,  0,  0,
    5, -5, -10, 0,  0, -10, -5, 5,
    5,  10, 10, -20, -20, 10, 10, 5,
    0,  0,  0,  0,  0,  0,  0,  0,
];
const PST_KNIGHT: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50,
    -40, -20, 0,   0,   0,   0,   -20, -40,
    -30, 0,   10,  15,  15,  10,  0,   -30,
    -30, 5,   15,  20,  20,  15,  5,   -30,
    -30, 0,   15,  20,  20,  15,  0,   -30,
    -30, 5,   10,  15,  15,  10,  5,   -30,
    -40, -20, 0,   5,   5,   0,   -20, -40,
    -50, -40, -30, -30, -30, -30, -40, -50,
];
const PST_BISHOP: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20,
    -10, 0,   0,   0,   0,   0,   0,   -10,
    -10, 0,   5,   10,  10,  5,   0,   -10,
    -10, 5,   5,   10,  10,  5,   5,   -10,
    -10, 0,   10,  10,  10,  10,  0,   -10,
    -10, 10,  10,  10,  10,  10,  10,  -10,
    -10, 5,   0,   0,   0,   0,   5,   -10,
    -20, -10, -10, -10, -10, -10, -10, -20,
];
const PST_ROOK: [i32; 64] = [
    0,  0,  0,  0,  0,  0,  0,  0,
    5,  10, 10, 10, 10, 10, 10, 5,
    -5, 0,  0,  0,  0,  0,  0,  -5,
    -5, 0,  0,  0,  0,  0,  0,  -5,
    -5, 0,  0,  0,  0,  0,  0,  -5,
    -5, 0,  0,  0,  0,  0,  0,  -5,
    -5, 0,  0,  0,  0,  0,  0,  -5,
    0,  0,  0,  5,  5,  0,  0,  0,
];
const PST_QUEEN: [i32; 64] = [
    -20, -10, -10, -5,  -5,  -10, -10, -20,
    -10, 0,   0,   0,   0,   0,   0,   -10,
    -10, 0,   5,   5,   5,   5,   0,   -10,
    -5,  0,   5,   5,   5,   5,   0,   -5,
    0,   0,   5,   5,   5,   5,   0,   -5,
    -10, 5,   5,   5,   5,   5,   0,   -10,
    -10, 0,   5,   0,   0,   0,   0,   -10,
    -20, -10, -10, -5,  -5,  -10, -10, -20,
];
const PST_KING_MG: [i32; 64] = [
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -20, -30, -30, -40, -40, -30, -30, -20,
    -10, -20, -20, -20, -20, -20, -20, -10,
    20,  20,  0,   0,   0,   0,   20,  20,
    20,  30,  10,  0,   0,   10,  30,  20,
];
```

**Move ordering** (negamax, quiescence and root alike):
1. queen promotions;
2. captures, victims descending then attacker ascending
   (MVV-LVA: `10*victim − attacker/100` is enough);
3. the previous depth's best move (at the root, re-sort between
   iterations by the results);
4. the rest in any stable order.

### 5.6 Score conversion (engine boundary)

Every internal score exits converted to a White-perspective `Score`:

```rust
fn to_white_score(internal: i32, side_to_move: Color) -> Score {
    let white_cp = if side_to_move == Color::White { internal } else { -internal };
    if white_cp > MATE - 1000 {
        let ply = MATE - white_cp;          // plies to mate
        Score::Mate(((ply + 1) / 2) as i32)          // plies→moves (round up)
    } else if white_cp < -(MATE - 1000) {
        let ply = MATE + white_cp;
        Score::Mate(-(((ply + 1) / 2) as i32))
    } else {
        Score::Cp(white_cp)
    }
}
```

Mandatory tests (§9): position with Black to move losing 50cp for
Black → `Score::Cp(50)` White's perspective; internal mate for the
side to move at 1 ply → `Mate(1)` or `Mate(-1)` depending on color.
Internally comparisons always use negamax integers; `Score` serves
only UI/analysis.

### 5.7 Difficulty levels and opponent move choice

Level = depth (§5.2) **+ deliberately suboptimal choice** at the low
end. The choice happens only for `SearchPurpose::Opponent{level}`
(in Analysis/Match the chosen move is always the best), via the
shared policy in `engine.rs` (§4.2bis) — engines rank, the policy picks:

```rust
// Shared policy outside the engines (§4.2bis): index into `ranked`
// (sorted Candidates, rank 1 = [0]). Match/Analysis → always 0.
fn choose_candidate(ranked: &[Candidate], purpose: &SearchPurpose,
                    seed: u64) -> usize {
    let level = match purpose { SearchPurpose::Opponent { level } => *level,
                                _ => return 0 };
    let mut rng = XorShift64Star::new(seed);
    let n = ranked.len();
    let pool = match level {
        1 => n.min(8),     // random among the 8 best at depth 1: plays badly for real
        2 => n.min(5),     // random among the 5 best at depth 2
        3 => n.min(3),     // usually the best, sometimes 2nd/3rd
        _ => 1,            // levels 4-5: always the best
    };
    if pool <= 1 { 0 } else { (rng.next_u64() % pool as u64) as usize }
}
```

PRNG (no `rand` crate):

```rust
pub struct XorShift64Star(pub u64);
impl XorShift64Star {
    pub fn new(seed: u64) -> Self { Self(if seed == 0 { 0x9E3779B97F4A7C15 } else { seed }) }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
}
```

Production seed (human vs engine):
`SystemTime::now().duration_since(UNIX_EPOCH).as_nanos() as u64
^ req.request_id.wrapping_mul(0xD1B54A32D192ED03)`. In matches: a
deterministic seed derived from the match seed
(`seed ^ game_index ^ ply`), so a clash is reproducible. In tests:
fixed seeds.

Honesty note for the UI: at levels 1-2 the opponent *wants* to play
badly; the label is "Beginner/Easy", fine. Analysis and coach always
use Analysis parameters (depth 4, multipv 3) on the analysis engine,
independent of the opponent's level: suggestions remain the best
that engine can find.

### 5.8 Thread and lifecycle (operational summary)

1. `app.rs` creates the two `mpsc` channels and the
   `Arc<AtomicBool>`, spawns the thread: `while let Ok(cmd) = rx.recv()` loop.
2. `Search(req)`: `cancel.store(false)`; if `req.request_id` differs
   from the last seen, proceed; create the engine from `req.engine_id`,
   run the search (§5.3 root for the baseline); send `Info` at every
   completed depth and `Done` at the end.
2bis. `StartMatch(req)`: run `match::run_match` (§6.6) translating
   progress into `Match*` events; honor `cancel` between moves and
   inside every search (via `SearchContext`).
3. `Quit`: drain, exit the loop, terminate the thread.
4. The UI, every frame, `try_recv`s all available events and applies
   those with the current `request_id` (§4.3).
5. The FEN arrives as a string and is reloaded into a `Board` in the
   thread: no `Board` sharing across threads, no locks.

### 5.9 Engine registry, configurations and headless CLI

Shared baseline configuration (in `engine.rs`):

```rust
pub struct EngineConfig {
    pub mobility: i32,        // weight per extra attacked square (§5.5)
    pub bishop_pair: i32,     // bishop-pair bonus
    pub passed_pawn_scale: i32, // 0 = off; multiplies the table below
    pub pawn_shield: i32,     // points per pawn in front of the king (§5.5)
    pub quiescence: bool,     // false only for slow experiments
}
// passed-pawn bonus per rank from the owner's side
// (index 0 = rank 1 … 7 = rank 8): [0, 0, 5, 10, 20, 35, 50, 0]
```

Registered engines (`src/engines/mod.rs`, order = selector order)
are the single source of truth for ids, names, authors and
versions; per-engine design notes live in each module's header
comment and its `engine.<id>.desc` l10n row. The shared baseline
configuration (`EngineConfig` in `engine.rs`, §5.5) stays as the
reference baseline in `engine.rs` tests; every registered engine is
its author's own implementation behind the `ChessEngine` trait.
Registration
history (which app version stamped which engine) is in
`CHANGELOG.md`.

Adding another AI's engine = this checklist, nothing else:

1. Two files with `info()` (id/name/author/struct/file names derived
   from the writing AI model's name) and
   `search()` honoring `SearchContext::tick()`:
   `src/engines/multicore/<id>.rs` (id `<id>`, `multicore: true`,
   parallel across all available CPU cores with a deterministic merge,
   ENGINE_SPEC.md §3.11) and the mandatory single-core twin
   `src/engines/singlecore/<id>sc.rs` (id `<id>sc`,
   `multicore: false`, same search/evaluation sequentially; owner
   request 2026-12-22 — both versions are required).
2. Two registration lines in `engines/mod.rs::all_engines` +
   `create_engine` (one per variant). Lowercase id without spaces,
   never renamed later.
3. `cargo test` green: the §9 conformance test loops over **all**
   registered engines (mate in 1, free queen, always-legal chosen
   move, complete valid ranking on a tiny deadline) with no changes
   needed.
4. `TODO.md` row closed with `Verified:` and a `CHANGELOG.md` note
   (id, author, engine version). Bump the *engine* metadata version
   on every playing-behavior change.

Headless CLI (`main.rs` parses args **before** opening the window;
diagnostic surface in English, never localized):

```text
simplechess --selfcheck
simplechess --diag [--engine qwen4basalt]
simplechess --bench
simplechess --match <white_id> <black_id> [--games N] [--depth D | --time-ms M]
            [--max-plies N] [--seed S] [--out FILE.pgn]
```

- `--selfcheck`: perft spots (§9/AGENTS) + conformance of **every**
  registered engine, prints `ok:`/`FAIL:` per engine, exit 1 on first FAIL.
- `--diag`: for every registered engine except `random` (or only the
  given one): depth-3 bench on startpos and Kiwipete, prints
  id/nodes/ms/nps/best move. This is how registered engines are compared
  before they even play.
- `--bench`: host CPU capability in the same spirit — fixed-duration
  single-threaded integer, floating-point and memory-streaming workloads
  plus a chess perft rate (Kiwipete depth 4), so `--diag` numbers can be
  read against the machine instead of in the abstract.
- `--match`: plays the clash with `match::run_match` (§6.6) with no
  window; prints one line per game and the final standings; PGN to
  stdout, or to `FILE` with `--out` (standings stay on stdout).
  Numeric flags are range-checked (`--games` ≤ 10000, `--depth` ≤ 64,
  `--time-ms` ≤ 3600000), and the CLI skips designated-evaluator
  searches (`eval_engine: None`) because it does not display their
  scores.
  Defaults: `--games 2 --depth 3 --max-plies 200 --seed 1`.
  Unknown id or invalid args → usage on stderr, exit 2.

Match fairness invariants (tested in §9):

- **Identical budgets**: the same `MatchBudget` (depth *or* ms) and
  the same `max_plies` for both sides, every move of every game.
- **Alternating colors**: game 1 White = first named engine, game 2
  swapped, and so on (§6.6). Note: two games alone are a weak signal
  (White advantage) — reports must say so.
- **Seeded opening book** (matches starting from the standard start
  position only): each game begins from a book line chosen by the
  deterministic match seed (permutation cycles reshuffle), because
  deterministic engines would otherwise replay the identical game every
  other game. Same seed + same build still reproduces the same match;
  engines play their genuine best moves once the book ends. Custom
  start FENs skip the book.
- **Fresh instances per game** (internal state reset between games),
  same starting FEN for all.
- **Deterministic match seed**, recorded in PGN headers: with a
  `FixedDepth` budget, same build + same seed = same game, move by
  move; with `FixedTimeMs` only on the same machine/load (the header
  declares the budget used).
- An engine ignoring `ctx.tick()` or returning no complete ranking on a
  tiny deadline is non-conforming: the conformance test exposes it with
  a 1 ms deadline (must return a complete valid `Some` ranking within
  2 s; deadline expiry never `None`).
- **Illegal output loses by forfeit**: every engine output is validated
  (`validate_ranked` in `engine.rs`: legal, duplicate-free ranking,
  PVs legal and starting with their move) and searches are panic-caught.
  An illegal/absent/panicking output ends the match game immediately
  as a loss for that side (`EndReason::IllegalMove`, fault engine+move
  in the record and PGN `[Fault]` header) and opens the error dialog;
  in a human game it sends `EngineFault`, forfeits the game and shows
  the same dialog. Nothing is ever silently discarded.

---

## 6. Interface (one window)

One Slint window (the legacy egui fallback was removed 2026-12-22);
window bounds persist in settings (AGENTS.md §Persistence). Layout:

```text
┌──────────────────────────────────────────────────────────────┐
│ File   Game   View   Help                                    │  menu bar (AGENTS.md §Menus)
│ [New game ▾ color] [Undo] [Flip] [Hint]                      │  command bar
│  Mode: ● Against engine ○ Engine vs Engine ○ Analysis        │
│        ○ Two players ○ Tournament                            │
│  Difficulty: [Beginner|Easy|Medium|Hard|Advanced]            │
│  Opponent engine: [Qwen4 ▾]   Analysis engine: [Qwen4 ▾]     │
├──────────┬───────────────────────────────────┬───────────────┤
│          │                                   │  Status:       │
│  eval    │                                   │  Turn: White   │
│  bar     │      8×8 BOARD                    │  (Standings/   │
│ (vert.)  │      (coordinates a–h, 1–8)       │   Match: mode) │
│          │                                   │  Thinking:…     │
│          │                                   │  Coach:…       │
│          │                                   │  Opening: ...  │
│          │                                   │  Material: +1  │
│          │                                   │  Moves:        │
│          │                                   │  1. e4 e5      │
│          │                                   │  2. Nf3 Nc6    │
├──────────┴───────────────────────────────────┴───────────────┤
│ FEN: [______________] [Load] [Copy FEN] [Copy PGN]           │
└──────────────────────────────────────────────────────────────┘
```

The window chrome (panels, menus, dialogs — not the board squares,
whose colors are fixed) follows a persisted light/dark theme setting:
a command-bar button cycles System → Light → Dark, mirrored by the
View ▸ Theme radio submenu; `System` follows the OS theme live via
Slint's `ColorScheme`, explicit choices override it; applied immediately.

### 6.1 Board

- 8×8 Slint `Rectangle`s, colors: light squares `#E8D8B0`, dark squares
  `#8A5A33` (fixed in v1, no themes).
- Pieces: **embedded PNG images** (`assets/pieces/{white,black}-*.png`,
  256×256 transparent, generated by `tools/make_pieces.py`; decoded
  with the `image` crate, PNG format only, at startup into Slint
  images in `src/pieces.rs` / `src/slint_ui.rs`). White = near-white
  fill with black outline on Black's glyph shapes, Black = near-black
  fill with light outline. If an image ever fails to decode, fall back
  to large bold letters (`P N B R Q K`). (Unicode glyphs ♔–♟ are not
  drawn as text.)
- Coordinates: file letters `a`–`h` on the first rank, numbers `1`–`8`
  on the first file, small, on the border squares.
- Highlighting (in this drawing order):
  1. last move: translucent yellow box on `from`/`to`;
  2. selected square: thick border;
  3. legal destinations of the selected piece: dot in the square,
     ring if it is a capture;
  3b. destination colors (owner-approved option, `View -> Destination
      colors`, default on and persisted): when a human selects a piece
      of the side to move, every legal destination is tinted green when
      the moved piece could not be captured by a legal opponent reply,
      yellow when such a capture exists, and pseudo-legal squares that
      are excluded only because the move would leave/place own king in
      check (pinned piece off its ray, failure to block/capture a
      checking piece, king into an attacked square, castling out of or
      through check, illegal en passant pin) are tinted red; all other
      squares keep their normal background and the last-move highlight.
      The destination colors take precedence over the plain target tint
      while enabled; turning the option off restores the previous plain
      target tint exactly;
  4. king in check: red background on the king's square;
  5. hanging piece (if `show_hints`): small red triangle/dot in a
     corner of the square;
  6. hint arrow: line with arrowhead from the start square to the
     destination square, translucent green. In matches the same
     green arrow marks the last played move instead.
  7. thinking arrow (owner request, 2026-12-14): a dashed yellow
     arrow on the thinking engine's rank-1 candidate for the
     shown position (live opponent progress in VsEngine, the
     analysis best where analysis is the thinking engine, the
     latest match-progress ranking in EngineMatch), drawn under
     the green arrow so both show together; it follows the
     latest ranking whether the search is still running or just
     finished (fast searches, e.g. castling in the opening or a
     mate early-exit, must not blink it out); after the
     opponent's move is played, its dashed arrow stays on the
     just-played move until the next ranking supersedes it
     (in matches it sits under the green last-move arrow);
     gated by the Visual hints toggle, hidden while browsing
     history or when the candidate is not legal in the shown
     position.
- Interaction: **click→click**. Click a piece of the side to move
  (in VsEngine: only your color) → select it and show its legal
  moves. Click a highlighted square → move. Click elsewhere →
  deselect. No drag in v1.
- Promotion: modal popup with 4 buttons `Q R B N`.
- Orientation: the human side at the bottom; *Flip* button swaps. The
  White/Black engine labels in the match panel follow the board
  orientation (the top side's label first).
- Player labels above and below the board (top = the side sitting on
  top, following *Flip*): the engine name for an engine-driven side,
  "Human" for a human-driven one (both sides in Analysis/Two players;
  in Engine vs Engine and Tournament the current game's assignment, or
  the selected pair before the first game starts).
- Slint window layout (owner request, 2026-12-16): the bottom
  charts strip has a fixed height (20px titles + 4px + 110px plots)
  and the board row is the resizable band — the board scales square
  to the board row's height, clamped (250px minimum) by the window
  width less the right panel's width (372px by default: 12px column
  padding + 360px content — the single-line header row of LOT 25
  §6.3: 54+68+74px per-label chips + 5×4px spacing + 144px values;
  in the scroll body the same 372px leaves 250px usable value
  width beside the unchanged 88px chips once the 14px scrollbar
  gutter is reserved). The panel width is user-draggable between
  344px and 520px since LOT 30 (§6.3, persisted `PanelWidth`).
  The horizontal budget of `board_size_for` is
  `by_width = width - (panel_width + 117)`, where 117 = padding 24
  + column gap/splitter 12 + label/evaluation overhang 81
  (55px left of the board — 18px tick-label column + 3px gap +
  22px evaluation strip + 12px board spacing — plus the 26px
  spinner column of the side-label rows); at the 372px default
  this is the historical 489px budget, so every width-cap result
  at the default panel is unchanged (e.g. a tall 1240px-wide
  window caps the board at 751px; at panel 520 it caps at 603px,
  at panel 344 at 779px; at the 900px minimum window with panel
  520 the width allowance is 263px, above the 250px floor).
  Labels,
  evaluation bar, squares, arrows and click mapping scale with the
  board. The right panel fills the remaining width and scrolls.

### 6.2 Evaluation bar

- Vertical strip left of the board: white portion proportional to
  `p = 1/(1+e^(−cp/500))` on the best candidate's **White-perspective**
  score. For `Mate(n)`: `p = 0.97` if for White, `0.03` if against.
- Beside/below: text in pawns, White's perspective (`+0.35`, or
  `M3` / `-M2` for mate) and the reached depth: `depth 4`.
- Graduated ticks (owner request 2026-12-30, LOT 25): the strip
  carries horizontal 1px ticks across its full 22px width (turquoise,
  the panel accent, readable on both the white and the dark
  segment; the 0 tick is 2px) at the centipawn values the logistic
  map above renders legibly — 0, ±200, ±400, ±600, ±800 — placed by
  the same pure cp→share function that sizes the fill (single
  source: `eval_white_share_from_cp`, clamp ±1200 / scale 500;
  mate scores saturate at the clamp), so a tick for the current
  score lies exactly on the white/black boundary of the fill.
  Small pawn-unit labels ("0", "+2" … "+8", "-2" … "-8" — pure
  numeric symbols at 9px, no l10n key) sit in an 18px column left
  of the strip (+3px gap; "+8" measures ~11px at 9px semibold, so
  no label touches the strip or the window edge). The ticks follow
  the fill's orientation convention exactly: the white segment is
  anchored to White's side of the board (bottom unflipped, top
  flipped) and every tick's distance from that white edge is its
  share × board height, in both orientations. The strip, ticks and
  labels are one element outside the board area, identical in the
  2D and 3D views. The 18+3px label column widens the label-row
  overhang from 60px to 81px (§6.1 budget); at the 900px minimum
  window the board stays height-capped (318px at 640px height),
  above the 250px floor.

### 6.3 Right panel

**Presentation (owner request 2026-12-23; scrollbar gutter and column
minimum width, owner report 2026-12-30)**: the right column carries
6px left and right padding. The 14px scrollbar gutter — the fluent
overlay bar is 14px wide and drawn over the scroll viewport's right
edge — is reserved **only inside the scrollable body**, whose content
ends 14px short of the column's right edge so the bar never covers
text; the pinned header keeps the full column width with the outer
6px padding only (an interim variant that inset the header with the
same 14px gutter stretched the status box and the Score/Depth
row spacing — owner report 2026-12-30, reverted the same day). Every
section with a heading has
a full-width delineated title bar (`SectionTitle`: alternate-background
bar, 1px border, turquoise accent) and data rows use `InfoRow` with a
fixed-width 88px label chip (longest chip label: "Transcurrido" (es),
70px at 12px weight 600 + 14px chip paddings/border; one chip width
for all rows and combo labels) in a left label column plus a
right-aligned value column (250px usable at the 372px column minimum,
LOT 25 below):
inside the scroll body every value column's right edge lines up
across all rows, and the pinned header follows the same chip grid at
the full column width (no gutter) except for the LOT 25 single-line
Turn+Score+Depth row, whose three chips take per-label widths. Label chips use a theme-following
surface clearly distinct from the panel background (dark tone in the
dark theme, light tone in the light theme, chosen from the active color
scheme), with readable foreground text, 1px border and 4px radius.
Label chips, combo boxes, buttons and check/radio options that share a
row use one standard control height so no control looks taller than
its row neighbours. Score/Depth, Material (plain
right-aligned value + captures as small body text) and Engine thinking
(engine, depth, nodes, elapsed, best, PV) are structured label/value
rows exposed by Rust; Turn follows the same chip+value grid (LOT 23
below) and only special states (forfeit, mate, stalemate, draw,
history browsing, engine errors) keep a composed localized sentence
in a soft full-width message panel, while opening, standings
(Tournament only), coach and match progress/colors stay wrapped
paragraphs under their section titles.

**Draggable panel splitter (owner request 2026-12-30, LOT 30)**:
a vertical splitter sits in the horizontal board row between the
board column and the right column, at the full height of that row
and active in both the 2D and the 3D views (it is layout, not board
rendering, so it never steals board drags). It occupies the former
12px column gap (a 10px grabber with 1px layout spacing on each
side, so the §6.1 horizontal budget is unchanged: the grabber is
drawn as discrete centered marks in Palette colors with an
ew-resize cursor). The board column takes the rest of the client
width explicitly (horizontal stretch alone would hand the
leftover of a height-capped board to the panel, freezing the
splitter), so the panel edge tracks the drag 1:1 at every window
height — when height-capped the board stays its height size,
centered in the wider board column (half the leftover leads the
board rows), and only the panel moves.
Dragging it resizes the right panel between
344px and 520px (372px default; the column keeps a 344px
layout safety floor); the window's right edge is fixed, so
dragging right narrows the panel and widens the board by the same
amount and dragging left does the reverse — during the drag the
board refreshes at its new size (in 3D the renderer is recreated
at the new pixel size, as for any size change), and the width is
persisted once on release as `PanelWidth` (logical px, §Persistence
in AGENTS.md). A double-click on the splitter resets the panel to
the 372px default and saves it. No menu entry is added: the
splitter is a direct-manipulation layout control, like the
resizable window edge itself.

**Section order**: the scroll body lists the sections in one logical
order: **Standings** (Tournament only), **Match** (Engine vs engine
and Tournament), **Engine thinking**, **Coach**, **Opening**,
**Material**, then **Played moves** with its navigation buttons,
always last. The reorder is behavior-preserving: no functionality,
shortcut or mode condition changes. Per mode the visible sections
are: VsEngine and Analysis — Engine thinking, Coach, Opening,
Material, Played moves; Engine vs engine — Match, Engine thinking,
Coach, Opening, Material, Played moves; Tournament — Standings,
Match, Engine thinking, Coach, Opening, Material, Played moves;
Two players — Opening, Material, Played moves (Engine thinking also
appears while a Hint search runs — its visibility is not mode-gated —
as does a transient Coach after a Hint move, and the Budget row is
hidden in this mode, so Hint keeps the fixed depth-4 / 1500 ms
parameters of §5.2/§7.1). The order groups the
live game/search state (standings, match, thinking) first, then the
interpretative coach, then the stable position facts (opening,
material), with the history at the bottom.

**Compact pinned header (owner request 2026-12-30, LOT 22)**:
the pinned header above the pre-Multi-core divider is vertically
optimized so the scroll viewport below shows more (target: at least
60 px less from the title to that divider at equal window size, with
no loss of readability and no truncated label/value at the 344 px
column minimum in any of the five languages). The chosen layout is
two rows — the composed status sentence on its own row, then Score
and Depth side by side — because the single-row variant (status text
plus both rows on one line) cannot be kept truncation-free: the
status sentence legitimately varies in length (check, mate and
forfeit texts wrap in the full-width box) and must never be split.
Concretely: the title drops from 20 px to 18 px; the header elements
(title, status box, Score/Depth row) form one group with 3 px
internal spacing; the pinned column spacing drops from 8 px to 6 px;
the status box keeps its full width and its soft panel look but its
vertical padding drops from 6 px to 2 px (horizontal padding 8 px),
so ordinary one-line statuses ("Turn: White" and its EFIGS variants)
occupy one line and only long check/forfeit texts grow the box by
wrapping, exactly as before. Score and Depth share one row as two
chip+value groups (`HorizontalLayout`, 8 px between the groups,
6 px between a chip and its value): the 88 px chip width is
unchanged, and at the 332 px usable header width (344 px column
minus 12 px outer padding) the row is
`88 + 6 + value + 8 + 88 + 6 + value`, leaving two 68 px value
slots — ample for the short numeric values (signed centipawns,
`M12`-style mates, one-digit depths) while the longest header chip
labels (es *Profundidad*/*Puntuación*, fr *Profondeur*, it
*Profondità*/*Punteggio*: fitted in the same 88 px chip since LOT 12)
keep fitting with the lot-12 paddings. Header chips are 28 px tall
instead of the standard 32 px control height (a `LabelChip`
property, default 32 px everywhere else); the value texts stay
14 px/600, right-aligned in their slot and wrapping rather than
truncating, so a hypothetical long value grows the row instead of
clipping. When the score is hidden (`show-score` off) the whole
Score/Depth row is absent, as before. The 14 px scrollbar gutter
stays reserved only inside the scrollable body, the 344 px column
minimum and every scroll-section layout are untouched: the saved
pinned height goes entirely to the scroll viewport.

**Turn InfoRow, conditional message row, no board tooltip and the
VsEngine opponent selector (owner request 2026-12-30, LOT 23)**:
(1) *Turn* is an always-present header chip+value row like Score and
Depth (88 px chip at the compact 28 px header height, `app.turn`
label; value = the displayed board's side-to-move colour name plus
the localized `app.check` suffix when that side is in check), so the
turn datum lines up with every other label/value datum instead of
living only inside the composed status sentence. The displayed board
(history browsing included) drives the value, exactly like the
yellow turn highlight around the side labels. The old always-on
status box becomes a conditional full-width message row directly
BELOW the Turn row (above Score+Depth), shown only when the text is
not the plain turn datum: forfeit, checkmate, stalemate, draw,
history browsing ("History: n/N") and engine-error texts; in ordinary
play it is absent (`root.status` empty) and the header is title /
Turn / Score+Depth. The composed `status_text()` sentence is kept
unchanged for the snapshot/state surface. (2) The board surfaces
carry NO tooltip — neither the 2D squares nor the 3D TouchArea —
because the mouse dwells on the board permanently (owner report);
every other control (toolbar buttons, toggles, history buttons)
keeps its localized tooltip, and squares have no hover status text
either (hover changes nothing on the board). (3) In Engine thinking,
Depth and Nodes share one row as two chip+value groups (their values
are bounded and short: depth "12/16"-style, nodes in the compact
"999"/"12.3k"/"2.5M" format), fitting the 318 px scroll width
(344-12-14 gutter) with both 88 px chips — including es
*Profundidad* — and no truncation in EN/DE/ES; Engine (long engine
names), Elapsed, Best (variable SAN+score) and PV (long line) stay
on their own rows. (4) In VsEngine (mode 0) the pinned engine
selection group gains an *Opponent* row (88 px chip + 32 px ComboBox
over `root.engines`, wired to the same `opponent-changed` callback
as the Game menu Opponent engine submenu, which it mirrors) right
after Multi-core and before Budget; modes 1/4 keep the White/Black
rows, modes 2/3 have no engine row, and flipping the board does not
duplicate the single opponent combo. The chip carries the short
existing `app.engine` label rather than the full `app.opponent_engine`
menu title: at the fixed 88 px chip width the full title clips
(measured on the GUI 2026-12-30 — EN shows "Opponent engi", FR/IT
worse), while the Game-menu title keeps the whole wording. The
Analysis engine remains
selectable from the Game menu only (no panel combo, standing
decision — superseded for Analysis mode by LOT 24 below).

**Single-row Turn+Score+Depth measured infeasible; Analysis-mode
engine combo (owner requests 2026-12-30, LOT 24)**: (1) The request
"Turn, Score and Depth on the same row" was measured before coding
(PIL lot-12 method, 12 px semibold labels / 14 px semibold values,
calibrated against the rendered GUI within 1–2 px at the 344 px
column minimum, 332 px usable). Per-field chip minima (longest of the
five languages + 14 px chip padding/border): Turn 60 px (fr *Trait
aux*, 46 px), Score 74 px (es *Puntuación*, 60 px), Depth 80 px (es
*Profundidad*, 66 px). With the row spacing already reduced 6→4 px
(the only admitted compromise) the values have 98 px: the turn colour
alone takes 51 px in de (*Schwarz*, measured on the GUI), 45 px in es
(*Blancas*), before score ("+0.40", 37 px; bounded "+12.34", 43 px)
and depth ("64", 16 px) — the DE normal-state total is 338 px > 332,
and the check state (turn value + localized `app.check` suffix, de
"Schwarz — Schach!" 121 px measured) totals 389–408 px in every
language. Truncating labels/values or splitting the layout by
language is not acceptable, so the LOT 23 layout stays exactly as it
is: Turn row (88 px chip), conditional message row, Score+Depth row.
(2) "In Analysis the engine selection is missing too": in Analysis
(mode 2) the pinned header gains a combo row right after Multi-core
(where Opponent sits in mode 0): an 88 px chip carrying the existing
`app.mode_analysis` mode label (`root.mode-labels[2]`; the full
`app.analysis_engine` title measures 82–96 px and clips at 88 px, like
the LOT 23 opponent title) plus a 32 px ComboBox over the same
`analysis-choices` model as the Game-menu Analysis engine submenu
(Auto first). Combo index 0 maps to `analysis-changed(-1)` (Auto) and
index i>0 to `analysis-changed(i-1)` — the exact menu activation
mapping — so both surfaces drive the one handler and mirror each
other through the existing menu-models signature/countdown. Modes
0/1/3/4 are unchanged (Opponent in mode 0, White/Black in modes 1/4,
no engine row in Two players).

**Single-line Turn+Score+Depth at a 372px column (owner decision
2026-12-30, LOT 25)**: the owner chose "widen the column + compact"
over the LOT 24 infeasibility verdict. The right column minimum
grows 344→372px (372 = 12px column padding + 360px content: the
single header row below takes 196px of chips + 20px spacing + 144px
of values; the scroll body keeps the 88px chips and gains value
width, 250px usable). The pinned header's LOT 23 Turn row and LOT 22
Score/Depth row are replaced by ONE 28px row
(`HorizontalLayout`, 4px spacing):
`[Turn chip][colour value][Score chip][score value][Depth chip]
[depth value]`, values right-aligned and stretch-shared. The three
chips override the global 88px width per instance — Turn 54px,
Score 68px, Depth 74px — sized on the longest label of the five
languages with compact chip padding (2px per side instead of 6px,
a `LabelChip` property used only by these three chips; inner widths
48/62/68px against longest texts fr *Trait aux* 46px, es
*Puntuación* 60px, es *Profundidad* 66px, measured by the lot-12
PIL method and re-verified on the GUI). The value budget is
360 − 196 − 20 = 144px against the worst language totals (colour +
"+12.34" + "64"): DE ≈110px (GUI *Schwarz* 51px), ES ≈106px,
IT ≈105px, FR ≈99px, EN ≈97px. The Turn value is the side-to-move
colour only: a plain check no longer appends the localized
" — Check!" suffix (that made the row 389–408px in LOT 24's
measure) but turns the Turn chip itself into the alarm indicator —
red surface with white text via a `turn-check` root property set
from the displayed board — readable at a glance in either state
because the colour value is unchanged. A check alone generates no
message row; checkmate/stalemate/draw/forfeit/history/engine-error
keep the conditional message row directly below the single line,
unchanged. With `show-score` off the row shows only the Turn group
(Score/Depth elements absent, as before). The `board_size_for`
horizontal constant grows by the 28px column delta (440→468, 489
with the LOT 25 tick-label overhang of §6.2); at the 900px minimum
window the board remains height-capped at 318px (640px height),
above the 250px floor, and the 372px column is never eclipsed.

**Glossy-glass 3D pieces (owner request 2026-12-30, LOT 22)**:
both the software rasterizer and the wgpu backend shade the pieces
as glossy glass — sharp, brilliant speculars with a bright Fresnel
rim at the silhouettes — without any real transparency or
refraction (no transparent pass, no transmission: the look is
purely the specular/Fresnel terms below). Piece materials become:
white pieces `#f6ecd4` (246, 236, 212), metallic 0.18, roughness
0.08; black pieces `#17171d` (23, 23, 29), metallic 0.15,
roughness 0.06 — near-dielectric values (the F0 tint formula
`0.04*(1-metallic) + albedo*metallic` is unchanged, so the base
color is no longer mirrored into the specular like the old
0.55/0.70 metallics did). The Blinn-Phong specular keeps its
shininess derivation `2/r² − 2` clamped to [4, 128] (both piece
roughnesses now hit the 128 cap, giving narrow highlights) and
gains an explicit per-material specular scale: 1.30 for the pieces
(the legacy 0.55 everywhere else) plus a Fresnel rim term
`rim * (1 − N·V)³` with rim weight 0.35 for both piece colors
(0 on tiles, base and arrows), added neutral-white and multiplied
by the shadow factor like the other specular term, so piece edges
glow against dark squares without flattening the base color and
shadowed piece parts keep the LOT 19 ambient residual. Tiles, the
board base and the flat arrow overlay keep their exact previous
materials and shading; planar reflections on the board tops are
unchanged (the reflected pieces use the same updated albedos
through the existing Lambert-only reflection pass). The rim and
specular-scale values travel as one extra per-vertex attribute on
the GPU path, so the WGSL and software formulas and constants stay
identical by construction.

**White halo reduction around the 3D pieces (owner report
2026-12-30, LOT 29)**: the LOT 27 env term plus the 0.65 Fresnel
rim read as a bright halo sewn onto every piece silhouette — at
grazing pixels (NdotV→0) the Schlick Fresnel tends to 1 and the
env contribution (≈0.35–0.5 luminance from the sky
[0.45, 0.55, 0.70] / ground [0.22, 0.16, 0.11] / warm strip) is
added regardless of the dark background behind the piece,
worst on the black pieces. Retune (no redesign): ENV_SKY darkens
to [0.20, 0.25, 0.34], ENV_GROUND to [0.10, 0.08, 0.06], the strip
color scales ×0.55 to [0.55, 0.451, 0.319]; the per-material env
factor becomes 0.55 (white pieces) / 0.45 (black pieces);
the Fresnel rim drops 0.65→0.45 (white) / 0.40 (black) — split
per material because the GUI measures showed a shared 0.45
left the black contour-band excess at −40% (short of the
target below) while a shared 0.40 dropped the white highlight
count to 43.8% of LOT 27, and the rim is already a
per-material/per-vertex field on both backends; and the env
term is tinted by the base albedo through the per-channel
factor `0.35 + 0.65*albedo` (identical formula in the software
rasterizer and the WGSL), so reflections on the black pieces
darken with their base instead of staying white. Specular
scales (2.1/2.4) and roughnesses (0.04/0.035) are unchanged —
the sharp highlights stay — and tiles/base/arrows keep env
0.0. Target: the black pieces' contour-band excess luminance
over their interior at the default pose down ≥45% against the
pre-LOT-29 GUI measure (band 52.23, interior 29.58, excess
22.65 before), with the white specular highlight pixel counts
≥50% of the LOT 27/28 measured values (118 of 233 after).

**Flush knight nostrils and sunk eyes (owner report 2026-12-30,
LOT 29 extension)**: the dark nostril spheres (r1.4 at
(±5, fwd 18.3, z 28)) float detached below the loft muzzle —
the loft has no surface at (±5, z 28) (the S8 ring at x=±5.2
spans z≈30.5–35.5; the muzzle narrows to a=3.5 at S9), so the
spheres hang in air beside/below the tip and read as two black
balls. They are replaced by flat dark discs (r1.3) lying flush
on the real muzzle surface: centred on the S9→S10 lateral quad
of the loft (bilinear centre of the ring points
(±3.5, 17.58, 29.4) / (±3.5, 21.42, 32.6) / (±1.5, 20.85, 30.35) /
(±1.5, 20.15, 29.65) — centre (±2.5, 20.0, 30.5), outward normal
(±0.576, 0.533, −0.620)), axis along
that quad's outward normal (the flush direction on the loft
tip; the earlier bevel-prism framing does not apply to the
shipped loft), front face +0.3 mm along the normal from the
surface, back embedded −0.8 mm inside the head. The eyes
(r1.9 spheres centred 0.4 mm outside the S5 side plane, more
than a hemisphere proud) are sunk 0.5 mm (centres |x| 8.4→7.9)
under the same check. Head/whole-knight triangle counts drop
accordingly (discs 2×40 replace spheres 2×60).

**3D drag performance (owner report 2026-12-30, LOT 29
extension)**: orbiting felt very slow. Measured first (release
bench, min-of-3 warm frames): software full/preview frames are
17.7/12.8 ms at 512px, 33.8/25.2 ms at 768px (the ~751px board
at a 1240px window), 44.4/33.3 ms at 900px; wgpu is 0.7–0.9 ms
at every size. The per-frame host upload (fresh `Vec` +
`SharedPixelBuffer` + copy) measured 0.85 ms at 768px (1.14 ms
at 900px) — over half the wgpu frame time. Two fixes, both
drag-path only with the settled frame untouched: (1) an orbit
pointer-move (and a 3D wheel tick) now refreshes the board
branch alone (`refresh_board`) instead of the full 9-group
`refresh()` it ran on every pointer-move event; press/release/
cancel and the 10 ms poll keep the full path, so the settled
frame after release is unchanged. (2) The 3D frame slot keeps
a persistent pixel buffer keyed by size and renders straight
into it (the UI image's clone is dropped first so the buffer
storage is reused in place, no copy-on-write); the preview
quality during drags (no reflection pass, 1-tap shadows,
LOT 27) is unchanged, and since the 768px preview frame
measures 25.2 ms — under the ~33 ms budget — the env term
stays on in preview and no reduced-resolution drag pass is
added. The command bar also carries a "3D" toggle button
(mirroring View → *3D board* through the same `root.board-3d`
property and `toggle-board-3d` callback; accent-green pressed
look while 3D is on).

**Pinned header**: the controls above the scroll body keep their
order; *Multi-core*, the engine combos (*Opponent* in VsEngine, LOT
23; *White*/*Black* in Engine vs engine and Tournament) and *Budget*
form one "engine selection" group delimited by a single
`TurquoiseDivider` before and one after it, with no new textual title.

- **Status** (pinned header): Turn chip+value always; the conditional
  message row below it only for forfeit, game over, history browsing
  and engine errors (LOT 23).
- **Standings** (Tournament only): points per engine and finished
  games' results (§6.4).
- **Match** (Engine vs engine, Tournament): `Game x/N` progress,
  colors, *Games* combo (Tournament only) and *Speed* buttons (§6.4).
- **Engine thinking**: live panel while a search runs (and a summary of
  the last completed one): which engine, current/max depth, node count,
  elapsed seconds, and the best move + score + PV seen so far. Fed by
  `Info` events, which carry depth, nodes and engine id in addition to
  the candidates. Spinner shown while pending. Stale thinking state is
  cleared whenever a mode or position change, or disabling automatic
  analysis, leaves no active search for the current position.
- **Coach**: the coach's latest sentence (§7.2).
- **Opening**: current name (§7.4), if recognized.
- **Material**: material difference in pawns in White's favor
  formatted `+0.0` (`{:+.1}`), rendered as a right-aligned value under
  the Material section title bar; captured pieces are a single `W/B`
  slash string (White's captures / Black's captures) as small body
  text below, hidden when empty.
- (Removed by owner request, 2026-12-11: the **Best moves** top-3
  section and the **Hanging pieces** list section. The current best
  move + PV remain visible in Engine thinking; hanging pieces
  remain marked on the board (§6.1) and in the snapshot.)
- **Played moves**: two-column list (`1. e4 e5`) in SAN, read-only,
  scrollable with auto-scroll to the last move (latest move bold).

**Optional 3D board view** (owner request 2026-12-30): View → *3D
board* (persisted setting `Board3D`, default off) replaces the 2D
board area with a software-rendered 3D board (same piece profiles as
the 2D sprites, rendered from the same state the 2D view uses:
displayed position, selection, destination tints, last move, check
square, hint/thinking arrows drawn on the board plane — the green
hint arrow solid and the yellow thinking arrow dashed exactly as in
2D (solid dashes alternating with gaps along the shaft, anchored to
the board plane and not to the camera, head solid), both as an
overlay without a scene depth test as in LOT 20A). Mouse drag
orbits the camera (azimuth + elevation); a click without drag selects
/ moves exactly like the 2D click-click path (same handler logic,
square picked by screen-to-board intersection). The mouse wheel over
the 3D board zooms (zoom factor clamped to [0.55, 3.0], 1.0 = the
fitted view; cropping at the canvas edges above 1.0 is expected).
Orbiting keeps a constant angular distance from the observer: the
camera pivots around the board center (0, 0, square-top plane) at a
fixed orbit distance, and the focal length is fixed for every pose at
zoom 1.0 — calibrated once on the worst case (diagonal azimuth 45°,
elevation 80°, king crowns on the corner squares included) so the
whole board fits the canvas at every allowed pose without per-pose
focal breathing while rotating. Zoom is session state only and is not
persisted. In 3D the board has
no file/rank coordinate labels and no hanging-piece dots (declared v1
limitation); the promotion picker, turn labels and history browsing
work unchanged.

**Dynamic shadows and planar reflections in 3D** (owner request
2026-12-30): the 3D view gains a fixed world-space directional light
(unit vector toward the light (-0.35, -0.45, 0.82) — the light sits
south-west above the board, so piece shadows fall toward the
north-east and stay visible behind the pieces from the default
camera; shadows are anchored to the world light, never to the
camera, so orbiting does not rotate them). Shadows use one
orthographic shadow map (1024x1024 depth, fitted to the board field
plus piece heights) generated from the light's point of view with
the board and pieces as casters; the map is cached in the software
`Renderer` keyed by the displayed position's FEN and regenerated
only when the position changes — orbiting/zooming at a fixed
position reuses it. Per fragment the receiver depth is compared
against a 3x3 PCF neighborhood with a slope-scaled depth bias; the
resulting factor multiplies the diffuse and specular terms while
the ambient term remains, so a fully shadowed fragment keeps about
a third of its lit brightness (readable, never black). Shadows
apply to tile tops, the base and the pieces themselves
(self-shadowing). Square overlay tints (last move, selection,
check, destination colors) are blended over the shaded (and
reflected) color, so they stay legible on shadowed squares.
Reflections are planar, on the horizontal top faces of the tiles
and of the base slab only (never drawn over pieces): each frame
renders the pieces alone from a camera mirrored across the z = 24
square-top plane into a half-resolution buffer, and top-face
fragments sample it projectively (clamped at the borders) blended
with a Schlick Fresnel weight (F0 = 0.04, capped at 0.35,
attenuated by the material roughness). Declared costs: the shadow
pass is paid once per position change (cache hit while orbiting),
while the reflection pass and the main pass are paid per rendered
frame — measured at 512 px in release for this lot: ~15 ms warm
frame (shadow hit, reflection regenerated), ~31 ms cold frame
including the ~15 ms shadow-map generation, of which the
reflection pass is ~3-4 ms (see the lot's `Verified:` line in
TODO.md); there are no new settings or toggles in this lot, and
the 2D view is untouched.

**GPU engine for the 3D view (owner request 2026-12-30, LOT 20B)**:
the 3D renderer runs on **wgpu** — Vulkan on Windows/Linux, Metal
on macOS, DX12 as the Windows fallback backend — rendering offscreen
to a texture and reading it back as the same transparent RGBA buffer
the software rasterizer produced (public `render3d::Renderer` /
`SceneParams` / camera / picking API unchanged; camera, zoom and
picking stay pure CPU math). The GPU path keeps visual parity with
the software image: Lambert + Blinn-Phong shading, the same cached
1024² orthographic shadow map (3x3 PCF, slope-scaled bias, ambient
residual in shadow), planar reflections on horizontal tops only
(half-resolution mirrored-camera pieces texture, Schlick Fresnel),
square overlay tints blended over the shaded result, and the flat
arrow overlay (solid green hint, dashed yellow thinking, solid
heads) drawn without a scene depth test. The software rasterizer
remains the fallback: used in
tests, when no GPU adapter/device is available (logged once), and
whenever `SIMPLECHESS_3D_SOFTWARE=1` is set; it also stays the
default until the GPU image is verified at parity. Costs measured
at 512 px release are recorded in the lot's `Verified:` line in
TODO.md (software baseline: ~15.3 ms warm / ~31.0 ms cold, lot 19);
there are no new settings or toggles, and the 2D view is untouched.
macOS/Metal parity is not claimed by this lot (developed and
verified on Windows; the wgpu API used is the portable surface, no
backend-specific paths).

**Persisted 3D display settings** (owner request 2026-12-30,
LOT 21): the View menu gains, next to the *3D board* toggle, two
checkable toggles — *Shadows* (setting `Board3DShadows`, default
on) and *Reflections* (setting `Board3DReflections`, default on)
— and a *3D renderer* radio submenu (*Auto* / *GPU* / *CPU*,
setting `Board3DRenderer` = `"auto"`|`"gpu"`|`"software"`,
default `"auto"`; unknown stored values fall back to `"auto"`,
and the key is always written on save). The toggles and the
submenu apply immediately (the 3D frame re-renders with the new
signature) and persist across restarts. Backend semantics:
*Auto* uses the GPU when an adapter is available and latches to
the software rasterizer after the first GPU failure; *GPU*
attempts wgpu and falls back to software only when GPU init or
a frame fails (the same per-Renderer latch); *CPU* (software)
never uses the GPU. `SIMPLECHESS_3D_SOFTWARE=1` wins over every
setting. Shadows off means no shadow sampling on either backend
and no shadow-map generation (software and GPU counters stay
put, even across a position change); reflections off means no
reflection pass on either backend and a zero reflection blend
on the board tops. The settings are inert while the 2D board is
shown.

**Classic squared Staunton 3D knight** (owner feedback 2026-12-30,
LOT 27, superseding the LOT 26 anatomical loft below): the knight
head is a classic chess-piece silhouette, not a naturalistic animal —
a loft along the neck spine (owner follow-up 2026-12-30: two
distinct ears and a thinner muzzle; redrawn and verified in
SolidCraft with zero real interferences): eleven stations S0..S10
along the centreline curve from the base up over the poll and down
the face to the muzzle (centres (fwd,z) from (-9, 4) to (20.5, 30),
semi-axes a lateral / b along the in-plane perpendicular
B=(-tz,tf) from the neighbouring-station tangent), each ring a
chamfered rectangle (corner cut c=2.0, 8 points) swept with flat
faceted shading so the head reads carved/square, never organic.
Two distinct cone ears (r3.6, h9.5) stand on the poll (bases at
(+-5.5, fwd -1, z 44), axis tilted back and outward); four mane
spheres (r3.6) sit inset along the crest at S0..S3 (centres offset
back by b-1.5 from each station, not protruding beads). Subordinate
details: dark inset eyes (r1.9 at (+-8.4, fwd 8, z 43) — on the
narrower loft head, hence closer in than the v2 prism's +-10.2) and
nostrils (r1.4 at (+-5, fwd 18.3, z 28)) using the LOT 26
per-vertex dark albedo on both backends. The turned base is the
dia.-32 profile. Limits from the mesh vertices: head forward
~+23 mm (the diagonal b-axis ring corners at S8/S9; station tips
reach fwd 20.5), backward ~-21 mm (lowest inset mane sphere),
top z ~53 (cone ear tips, the highest points); whole piece
|x| <= 16 mm (dia.-32 base), so no overlap with neighbouring
pieces on a 50 mm square at startpos (muzzle advance ~21 mm vs a
pawn 50 mm away); whole knight 884 triangles
(400-1200 budget, far below the loft's 2856). Black is the exact
y-mirror of White (positions negated per index, winding swapped).
The concave profile caps are triangulated by ear-clipping with a
test that the summed triangle area equals the polygon area within
a documented tolerance — a centroid fan is not acceptable for this
concave silhouette.

**Glossy glass piece materials + analytic env reflections** (owner
request 2026-12-30, LOT 27 extension): the piece materials become
even more glass-like on both backends (software rasterizer and
wgpu/WGSL, identical constants and shading formulas): roughness
white 0.04 / black 0.035 (shininess still clamped at 128, so
highlights are tighter), specular scale 2.1 (white) / 2.4 (black),
metallic 0.30 (white) / 0.35 (black), Fresnel rim coefficient 0.65.
On top of the existing specular + rim terms, pieces gain an
analytic environment reflection (no texture): `env(R)` with
R = the view vector reflected about the surface normal — a
sky/ground gradient (warm dark ground to blue-grey sky over R.z)
plus a soft warm strip light (`pow(max(dot(R, stripDir), 0), 6)`) —
weighted by the Schlick Fresnel (F0 derived from metallic exactly
as for the specular term) times a per-material `env` factor
(pieces 1.0, tiles and board base 0.0, so the existing planar tile
reflections are not doubled; arrows stay flat). Final constants
are tuned against GUI screenshots: highlights must be sharp and
present without blowing out to flat white, and the black pieces
must stay shape-readable (readability wins over more reflections).
There is still no real transparency, refraction or transmission.

**Drag preview rendering** (owner report 2026-12-30, LOT 27 perf
extension: "è diventato estremamente lento il rendering" during
3D rotations): while an orbit drag is in flight (pointer pressed
and travelling), 3D frames render at most one per 16 ms and in
preview quality (`SceneParams.preview`: no planar-reflection
pass, single-tap shadow sampling — geometry, picking and camera
math unchanged); destination tints are cached by (display FEN,
selected, move-colors) instead of recomputed per tick. The frame
signature carries the preview flag, so the settled frame after
release always renders at full quality (shadows, reflections,
PCF); outside a drag nothing changes. Measured at 768px software:
full-quality warm frame 32.4 ms vs preview warm 24.0 ms (no
reflection pass run), so no reduced-resolution drag pass was
needed. The shadow-map FEN cache, picking, camera/zoom math, the
glass materials and the 2D path are untouched.

### 6.4 Command bar and settings

Buttons: *New game* (color menu: White/Black/Random),
*Undo move* (in VsEngine also undoes the engine's reply, i.e. 2 plies
— or 1 if the engine has not replied yet),
*Flip*, *Hint* (forces an Analysis search and draws the arrow on the
best move, §7.1).

Difficulty: 5 radio buttons or a 1–5 slider:
`Beginner · Easy · Medium · Hard · Advanced` (§5.2/§5.7). Default: Medium (3).

Toggles (checkboxes): *Automatic analysis*, *Coach*,
*Visual hints* and *Destination colors* are `View` menu items, all
default on (persisted in settings, destination colors as `MoveColors`).
A *Multi-core* checkbox in the panel (default off, persisted in
settings) filters every engine selector/menu
(`engines::engines_for_mode`): checked lists multi-core engines only,
unchecked lists single-core engines only; selections outside the
active mode are normalized to the first engine of that mode.

**Engine selectors** (data from `engines::engines_for_mode(multicore)`,
`name` shown, `author`+`version` in the tooltip; choice persisted in
settings): *Opponent engine* for VsEngine (default `qwen4basaltsc`) and
*Analysis engine* for analysis/coach/hint (§5.2), default `auto`:
in *Engine vs Engine* and *Tournament* modes `auto` follows the second
match engine (`match_black`), otherwise the first engine of the active
core pool (`qwen4basaltsc` by default with multi-core off). The analysis engine
is selected only from the Game menu (menu item *Auto* + engines); the
panel has no analysis dropdown. The Game menu shows only the engine
selectors of the active mode: *Opponent engine ▸* (radio) in VsEngine;
*White engine ▸* and *Black engine ▸* radio submenus in *Engine vs
Engine* and *Tournament*, mirroring the panel *White* / *Black* combos;
and *Analysis engine ▸* (*Auto* + engines) in every mode. In *Engine vs
Engine* and *Tournament* the panel's two selectors become *White* /
*Black* with the match controls of §6.6 in their place. The
right panel's moves/history list sits at the bottom of the panel; the
old engine catalogue section is removed (descriptions stay in the About
dialog, where each engine bullet is followed by its implemented
technique tags — PVS, transposition table, quiescence, ordering,
reductions, tapered evaluation, …). Right-column sections are separated by full-width
`SectionTitle` bars; the only remaining turquoise rules are the
full-width `TurquoiseDivider`s in the pinned header.

**Match controls** (visible in *Engine vs Engine* and *Tournament*
modes): *White* [selector], *Black* [selector],
*Budget* [Fixed depth 1/2/4/8 | Fixed time
0.5s/1s/2s/4s/8s/16s per move, shown in seconds], *Speed*
[Instant|Watch 500 ms|Calm 1500 ms], *Play* / *Pause* transport with
Pause visible in every mode. *Games* [2|4|8|16|32|64|128], the
`Game x/N` progress line and the cumulative score-by-game chart exist
only in *Tournament*; *Engine vs Engine* runs a single game (its right panel
has no Standings section: standings composition is shown in
*Tournament* only). There is no Stop button in any mode: the transport
is Play/Pause only; *New game*, *Load FEN*, the console `stopmatch`
command and mode changes stop or pause runners internally per the
rules below. Switching away from *Engine vs
Engine* while its single game is running stops the single-game runner
at the current position (board and move list are preserved, `fen_stack`
stays aligned so Undo and further moves work immediately in the human
modes); pressing Play again continues from the current board. Leaving
*Tournament* while its series is running only pauses the runner in the
background (the series is never lost behind human modes and resumes or
stops when returning to *Tournament*; while it is paused there the
board stays frozen). Play is enabled when no background-frozen
Tournament runner owns the board and no match is running unpaused
(`!match_background_frozen() && (!match_running || match_paused)`): in
*Engine vs Engine* it starts one fresh game from startpos
at startpos/terminal or continues the current position keeping its move
list, in *Tournament* it starts a fresh series (or resumes a paused
one), and pressing Play from *VsEngine*, *Analysis* or *Two players*
switches to *Engine vs Engine* and runs the single-game/continue logic;
resuming a paused Tournament runner returns to *Tournament*. In
*Tournament* the right panel shows the Standings section (points per
engine and finished games' results); *Engine vs Engine* shows no
Standings section; the board is read-only (clicks ignored, message in
the status bar) and *Undo* is disabled.

**Engine changes apply immediately while playing**: selecting a
different *White engine* or *Black engine* while a match owns the
current mode restarts it with the new pairing — a fresh single game
from startpos in *Engine vs Engine*, a fresh series (standings reset,
configured *Games*, new engine ids in PGNs) in *Tournament*; a
background-paused *Tournament* series in another mode is not
restarted. In *VsEngine* changing *Opponent engine* while the opponent
is to move cancels the pending opponent search and restarts it with
the new engine. Toggling *Multi-core* maps each selected engine to its
single/multi-core twin when one exists (qwen4basalt <-> qwen4basaltsc), otherwise
to the first engine of the active pool. Changing *Analysis engine*
(explicit or `auto`) or the *Multi-core* pool while a match runs
updates the live runner's evaluator so the next evaluated move uses
the new engine; `auto` follows the runner's actual Black engine even
while a background-paused Tournament is frozen in another mode. The
§5.9 fairness invariants (equal budgets, alternating colors, fresh
instances) are unchanged.

At the bottom: FEN field + *Load*; *Copy FEN*; *Copy PGN* (system
clipboard via `arboard`). FEN errors → message under the field, the
game never breaks.

### 6.5 Flow of a game against the engine

1. `New game` → `board = startpos` (or loaded FEN), undo stack and
   history cleared, send one `Search`: in VsEngine with
   `purpose = Opponent{level}` (Analysis parameters if
   `analysis_on`, otherwise the level's, §5.2) — if you play Black,
   the engine plays move 1 when `Done` arrives. In
   Analysis: `purpose = Analysis` runs on every non-terminal position
   regardless of `analysis_on` (`View -> Automatic analysis` governs
   playing modes such as VsEngine). In TwoPlayers no automatic
   analysis runs.
2. The user moves an **own** piece → push FEN onto the stack, apply,
   update last move, save `eval_before` (best known `Score` **before**
   the move, for the coach §7.2), clear the hint arrow, then request
   a search on the new position per rule 1. It is the only search per
   position (§5.2).
3. On every `Info`/`Done` with the current `request_id`: update bar,
   top-3, `search_depth`, and (if the search was on the position just
   played by the user) the coach sentence. On `Done`: if we are in
   VsEngine **and** it is now the engine's turn (opponent color),
   play `chosen_uci` with `play_uci` (push FEN onto the stack
   **first**, update history, clear coach for the engine's move),
   then request a fresh Analysis search on the new position only if
   `analysis_on` — otherwise wait for the user's move. In
   Analysis/TwoPlayers `Done` never plays moves automatically.
4. Checkmate/stalemate/draw → end-of-game banner, cancel the search
   (set its own token), no further requests.
5. `Undo move`: cancel the search's token, increment `request_id`
   (in-flight events become stale and are discarded), pop the FEN
   stack, shorten history, clear coach, fresh Analysis search on the
   restored position.

In *Analysis* mode you move both colors, analysis restarts after
every move. In *Two players*: like Analysis but without mandatory
automatic analysis.

### 6.6 Engine vs Engine flow (`src/match.rs`)

The heart of both modes is `match::run_match`: pure, synchronous, no UI.
The engine thread calls it (translating progress into `Match*` events,
§4.2) and so does the `--match` CLI. `Tournament` runs `match_games`
games from startpos with alternating colors; `Engine vs Engine` runs
`games = 1` from the current board when the position is continuable
(keeping the game's existing UI move history: `GameStarted` does not
clear it on a continuation) or from startpos when the board is at
startpos or terminal. Transport controls are Play/Pause only (no Stop button in any mode);
the underlying stop still aborts the Tournament series and is used by
`New game`, `Load FEN`, the console `stopmatch` command and internal
runner resets. A mode change away
from `Engine vs Engine` stops its single-game runner at the current
position (board, move list and `fen_stack` kept; Undo and human moves
work right away); only a running `Tournament` series is paused in the
background by a mode change and resumes or stops when returning to
`Tournament`. Play resumes a paused live Tournament runner, continues
the current game in `Engine vs Engine`, starts a fresh series in
`Tournament`, and is enabled when no background-frozen Tournament
runner owns the board and no match is running unpaused
(`!match_background_frozen() && (!match_running || match_paused)`).
The Game menu exposes the same *White engine ▸* / *Black engine ▸*
selectors (same callbacks and indices as the panel combos) in
*Engine vs Engine* and *Tournament*.
Changing either engine while its match/series runs restarts a fresh
single game or series from startpos with the new pair (the old runner
is cancelled and stale events are discarded); changing the *Analysis
engine* updates the live runner's evaluator Arc for the next
evaluated move, and `auto` follows the runner's actual Black engine
even while a background-paused Tournament is frozen.
In *Tournament*, the match panel shows the per-game White/Black
assignment, the standings, and a cumulative score-by-game chart (one
line per engine, updated live as games end and final at match end).
The per-ply evaluation chart (pinned in matches, also shown in
human modes, and in the Slint UI always visible — an empty axes
frame before the first recorded evaluation, owner request
2026-12-14) traces two White-perspective centipawn series on one
shared scale: the designated engine's evaluation (green) and the
material balance (§7.6 values, red, with a legend carrying the current
material value), point-aligned ply by ply (recorded at the same points
as the evaluation; book plies excluded in matches); its horizontal
axis carries numbered tick labels (1-based trace points at nice steps)
with faint vertical gridlines. Pause freezes the runner
between moves (a search already running finishes its current move first).
Changing the header Budget (kind or value) while a runner is live
pauses it at the same boundary (owner decision 2026-12-28) and the
new budget is written into the runner's shared live budget
(`Arc<Mutex<MatchBudget>>`, re-read before every ply), so resuming
plays the next move at the new budget immediately — no series
restart; the budget stays identical for both engines from that ply
on (§5.9), earlier games keep the budget they were played at. In
VsEngine a budget change on the opponent's turn instead restarts
the pending opponent search with the new budget. Re-selecting the
current budget value changes nothing (no pause).
Displayed evaluations come from one designated engine (the
analysis engine in human modes; in matches, only when the designated
engine is neither of the two playing engines does the runner run extra
evaluation searches with it — played moves are unaffected, the played
move is reported (and the board updated) before the evaluation search
runs, and the designated score follows as a separate update, owner
request 2026-12-14; when the designated engine is one of the two
playing engines — including `auto`, which follows the runner's Black
engine — the runner reuses the mover's score for both players instead
of spending a second full-budget search per ply, owner decision
2026-12-24: the extra search made the evaluator's apparent thinking
time double its per-move budget in wall-clock logs without affecting
play);
per-depth search progress is reported
during matches so the thinking line shows the depth reached even under
time budgets, including the current best move and its PV for the
searching phase (mover or evaluator), and the thinking elapsed resets whenever the searching
engine changes (mover search vs evaluation search within a ply, so each
phase shows its own time against the per-move budget), and the White/Black pair selectors follow the board
orientation like the color labels. The evaluation engine is selectable
in the pinned panel selector (and the Analysis engine menus). Move
selection inside matches is a policy layered over the ranked
candidates (no engine-trait change): the played move is rank 1,
except that among candidates whose score exactly equals the best
score the choice is made by the per-ply match seed (the seed is
recorded in the PGN, so a match stays reproducible per seed), and
the runner then prefers an equal-best move to a position not yet
seen in the game — keeping a repetition-completing move only when
the mover is losing and the move would be the third occurrence
(the draw is the point). Without this, deterministic engines replay
the identical move whenever a position recurs (the search request
carries no game history) and most depth-budget games end in
repetition draws.
Types:

```rust
pub enum MatchBudget { FixedDepth(u32), FixedTimeMs(u64) }

pub struct MatchRequest {
    pub match_id: u64,
    pub engine_a: EngineId, pub engine_b: EngineId,  // "a" is White in game 1
    pub games: u32,                                  // UI: 2|4|8|16
    pub start_fen: String,                           // same for every game
    pub budget: Arc<Mutex<MatchBudget>>,             // identical for both (§5.9); live-updated by the GUI at the budget-change pause
    pub max_plies: u32,                              // default 200
    pub seed: u64,                                   // for PRNG moves; recorded in PGN
    pub delay_ms: u64,                               // 0 = as fast as possible
    pub pause: Arc<AtomicBool>,                      // GUI transport pause (shared)
    pub eval_engine: Arc<Mutex<EngineId>>,           // designated evaluator (shared, switchable)
}

#[derive(Clone, PartialEq)]
pub enum EndReason { Checkmate, Stalemate, DrawByRules, Repetition, MaxPlies }

pub struct GameRecord {
    pub game_index: u32,
    pub white: EngineId, pub black: EngineId,
    pub result: &'static str,          // "1-0" | "0-1" | "1/2-1/2"
    pub reason: EndReason,
    pub moves_uci: Vec<String>,
    pub start_fen: String,
    pub nodes_white: u64, pub nodes_black: u64,
}

pub struct Standing {
    pub engine_id: EngineId,
    pub played: u32, pub wins: u32, pub draws: u32, pub losses: u32,
    pub points_x2: u32,                // points*2 (win=2, draw=1): no floats
}

pub enum MatchProgress {
    GameStarted { game_index: u32, white: EngineId, black: EngineId, fen: String },
    MovePlayed  { game_index: u32, ply: u32, uci: String, fen_after: String },
    GameEnded   { record: GameRecord },
}

pub fn run_match(req: &MatchRequest, cancel: &AtomicBool,
                on_progress: impl FnMut(MatchProgress)) -> Vec<GameRecord>;
pub fn standings(games: &[GameRecord]) -> Vec<Standing>;   // points ↓, wins ↓, id
pub fn match_pgn(games: &[GameRecord], budget_label: &str, seed: u64) -> String;
```

`run_match` algorithm (follow literally):

1. For each `game_index` in `0..req.games`: colors from
   `pair_colors` (even: a=White; odd: swapped — so with an even number
   of games every engine has White half the time). If `cancel` is set: stop
   everything and return **completed** games only (the game in
   progress is discarded, it does not enter the standings).
2. Create **fresh instances** of both engines (`create_engine`), board
   from `start_fen`, FEN history = `[start_fen]`, emit `GameStarted`.
3. Loop on the side to move: build the `SearchRequest`
   (`purpose = Match`, `multipv = 1`, translated budget:
   `FixedDepth(d)` → `max_depth = d, time_ms = 10_000` safety ceiling;
   `FixedTimeMs(m)` → `max_depth = 64, time_ms = m`;
   `seed = req.seed ^ game_index*0x9E3779B97F4A7C15 ^ ply`), call
   `search` with a fresh `SearchContext`. `None` (cancellation) →
   discard the game and stop the match. Otherwise play the rank-1
   move with `play_uci`, accumulate the side's nodes, save the move,
   emit `MovePlayed`, then sleep `delay_ms` in ≤10 ms chunks checking
   `cancel` (interruptible sleep: never one long sleep).
   The output is validated first (`validate_ranked`, panic-caught):
   illegal/duplicate/absent output or a panic ends the game at once
   as a **forfeit loss** for that side (`IllegalMove`, fault engine +
   offending move recorded) — never a silent discard.
4. After every move, adjudication (`adjudicate`): mate → the mover
   wins (`Checkmate`); stalemate/rules draw → `Stalemate`/
   `DrawByRules`; the current FEN appearing **3 times** in history →
   `Repetition` draw; `ply >= max_plies` → `MaxPlies` draw. On game
   end: record, `GameEnded`, next game.
5. At match end: return all records. The thread forwards them to the
   UI with `MatchEnded`; the CLI prints them and writes the PGN.

Match PGN (`match_pgn`): one game after another, minimal headers per
game: `[Event "SimpleChess engine match"]`, `[White "<id> <ver>"]`
and `[Black ...]` (version from the registry, §5.9), `[Result "..."]`,
`[Seed "..."]`, `[Budget "..."]` (e.g. `depth 3`), then the moves.
A non-startpos `start_fen` record also emits `[SetUp "1"]` and
`[FEN "<start_fen>"]`, and the movetext is numbered from the board's
move number and side to move at each ply (White `N. `, Black on the
first ply `N... `).

UI: *Play* builds the `MatchRequest` (fresh `match_id`, starting FEN =
current board for a continuation or startpos for a fresh game/series)
and sends it; `Match*` events with the current id update the board
(apply `uci` and push the pre-move FEN onto `fen_stack` alongside
`history`, so the `fen_stack.len() == history.len()` invariant always
holds: Undo stays disabled while a match-like mode is active, and after
switching to Analysis/Two players/VsEngine the single-game runner stops
at the current position so Undo restores the exact position matching
`history.len() - 1`), progress and standings
(`standings` over received records). Board reset, FEN load and saved
game load clear stale match records/progress/traces/handover state, and
a single-game continuation clears them at launch while keeping board
and move list; it sets `match_handover` so `current_pgn` labels the
continuation `[Event "SimpleChess handover"]` (a fresh game stays
`[Event "SimpleChess"]`) and the manual PGN emits `[SetUp "1"]` /
`[FEN "<game_start_fen>"]` whenever `game_start_fen` is not startpos.
Internal stop (console `stopmatch`, `New game`, `Load FEN`,
no UI button): UI-side `match_id`
increment (in-flight events discarded) and set the match's cancel
token; a cancelled runner's remaining book plies and faults are
suppressed (no move events, no forfeit, no panic dialog). At match
end, *Copy PGN* exports the full `match_pgn(...)`. Exact
reproducibility holds with `FixedDepth`: with `FixedTimeMs` node counts
depend on the machine, and the header declares it.

---

## 7. Help, hints and study (the heart)

### 7.1 Hint

The *Hint* button (visible on the user's turn or in Analysis) sets
`cancel`, increments `request_id` and sends an Analysis search
(depth 4, multipv 3, 1500 ms). Candidates arrive via `Info`; when
`Done` arrives (or as soon as the highest-depth `Info` is available)
draw the green arrow on candidate 1 and show its PV in the "line"
row (§6.3). If `analysis_on` is already active you may reuse the
latest candidates without a new search: pick the simpler path and
document it with a comment. The keyboard shortcut `H` triggers the
same action (owner decision 2026-12-30): bare `h` and `shift+h` (`H`)
both work, and the Game menu shows the `H` suffix. It is ignored while
the FEN text field has focus (the field lives in a separate window, so
the main window never sees those keypresses — structural), and
Ctrl/Alt/Meta+H never trigger it.

### 7.2 Coach — classification of the user's move

Active only in VsEngine, after the user's move, using:

- `score_before`: best known White-perspective `Score` **before** the
  move (from the last search on the previous position);
- `score_after_best`: best White-perspective `Score` from the search
  on the position **after** the move. Note: both `Score`s are already
  White's perspective (conversion §5.6), so **do not** flip any sign
  by hand here: the mover-relative flip is solely `cp_loss`'s job below.

Define a pure, tested function in `analysis.rs` (§9):

```rust
pub fn cp_loss(before: Score, after_best: Score, mover: Color) -> i32
```

semantics: convert `Score` to one integer `score_value(s, perspective)`
(mate → `±(100_000 − 100*|n|)` with White-perspective sign), then

```text
loss = mover_value(before) − mover_value(after_best)
mover_value(s) = white_perspective_value(s) if mover == White
                 −white_perspective_value(s) if mover == Black
```

(negative loss → clamp to 0: sometimes `after_best` improves because
the deeper search "sees" more).

Classes (loss in centipawns):

| Loss | Label | Example message |
|---|---|---|
| ≤ 10 | ✅ Best | "Best move." |
| ≤ 30 | Good | "Good move." |
| ≤ 80 | Inaccuracy | "Inaccuracy: it lost about 0.5 pawns. Best was X." |
| ≤ 200 | Mistake | "Mistake (−1.8): best was X." |
| > 200 | Blunder | "Blunder! With X you were winning…" |

Compose the sentence from objective facts of the played move (from
`board.rs`/`analysis.rs`): it captured a piece (which), gave check,
castled, promoted, delivered mate — before the classification.
Examples: *"Blunder: you left the queen on d1. Best was Nf3."*,
*"Good move: you capture a pawn."* Short sentences; the text is
**deterministic** (no LLM) — at runtime these are l10n template keys
with facts as arguments (AGENTS.md §Languages), the English strings
above being the source row.

Exception: if the played move is the current candidate no. 1
(clicked in "Best moves"), class = Best regardless. If
`score_before` is unknown (first search not yet arrived), the coach
stays silent for that move.

### 7.3 Hanging pieces

Using `board.rs::attacked_by`, for each non-king piece of the side to
move: it is hanging if attacked by the enemy **and** (not defended,
**or** the weakest attacker is worth less than the piece). Warnings:
red dot on the square (§6.1) + list entry ("Knight on f3 attacked by
a pawn and undefended"). Values: `material_value()`; "weakest
attacker" = the minimum value among enemy pieces attacking that
square — computing it needs *which* pieces attack, not just squares:
`board.attackers_of(sq) -> Vec<(Color, PieceKind)>` in `board.rs`
(add it: §7.3 and the tests use it). Defense = the square is attacked
by an own piece (adjacent king included: correct).

### 7.4 Opening name

Static table of UCI prefixes → English name, longest-prefix match on
the game's UCI sequence. At least these (add more only if short):

```text
e2e4 e7e5                                  → King's Pawn Opening
e2e4 e7e5 g1f3 b8c6 f1b5                    → Ruy López
e2e4 e7e5 g1f3 b8c6 f1c4                    → Italian Game (Giuoco Piano)
e2e4 e7e5 g1f3 b8c6 f1c4 f8c5               → Giuoco Piano
e2e4 e7e5 f2f4                             → King's Gambit
e2e4 c7c5                                  → Sicilian Defence
e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6     → Sicilian, Najdorf Variation
e2e4 e7e6                                  → French Defence
e2e4 c7c6                                  → Caro-Kann Defence
e2e4 d7d5                                  → Scandinavian Defence
e2e4 g7g6                                  → Modern Defence
d2d4 d7d5 c2c4                             → Queen's Gambit
d2d4 g8f6 c2c4 e7e6                        → Indian Defence (idea)
d2d4 g8f6 c2c4 g7g6                        → Grünfeld Defence (idea)
g1f3 d7d5                                  → King's Knight Opening
c2c4                                        → English Opening
g2g3                                        → Larsen Opening (indirect)
e2e4 e7e5 b1c3                              → Vienna Game
e2e4 g8f6                                   → Alekhine Defence
d2d4 f7f5                                  → Dutch Defence
```

If no prefix matches: *"Opening not classified"*.

### 7.5 Free study

Analysis mode (§6.5) + FEN everywhere + unlimited *Undo* (the whole
undo stack). In Analysis the *Hint* works for both colors. No turn
constraints: the board always moves with the side to move (by
construction of `Board`).

### 7.6 Material and captured pieces

Material difference in pawns from White's perspective (values/100,
rounded to tenths) and the two capture lists: White's captured
pieces (missing from White — i.e. lost by White) and vice versa.
Compute simply: initial count of the color's pieces minus current
count of that kind, clamped ≥ 0, ignoring promotions. It is a visual
aid, not an accounting ledger.

---

## 8. Implementation milestones

M0–M5 shipped in app 0.1.0.0–0.3.0.0; the per-milestone task lists
were removed once complete (history in `CHANGELOG.md` and git).
This heading is kept so existing §8 cross-references stay valid.

---

## 9. Required automated tests

All in `#[cfg(test)]` in the indicated files. Fast (< a few seconds
total) and deterministic: no CPU/timing-dependent tests, except the
generous budget in M2.

| File | Test |
|---|---|
| `board.rs` | startpos = 20 legal moves; `e2e4 e7e5 g1f3` → expected FEN; broken FEN → `Err`; promotion `e7e8q` appears among legal moves and `captured` is set on a capture; `attackers_of` on a known square |
| `engine.rs` | `evaluate(startpos, baseline_cfg) == 0`; pawn `e7` > pawn `e2` (ceteris paribus); knight `d5` > knight `a1`; PST black/white symmetry; **configs truly diverge**: on a position with a passed pawn and king shield, a custom-config `evaluate` ≠ baseline; **mate in 1** found: FEN `6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1` → best `e8` with `Score::Mate(1)`; **free queen**: position with an undefended capturable black queen → best move captures it; **promotion**: pawn one step away → best move promotes to queen; stalemate → no-move search / score 0; `to_white_score` sign conversion for both colors (§5.6); `choose_candidate`: Match purpose → index 0 always; Opponent level 5 → 0, level 1 with a given seed → index within the pool and different across seeds (two fixed seeds, expected outcome computed once by hand and pinned in the test) |
| `engines/mod.rs` | unique ids, `create_engine("nonexistent") == None`; **conformance loop over every registered engine**: mate in 1 (`e8`), free queen captured, rank-1/chosen always legal in 3 positions, tiny deadline with `time_ms = 1` returns a complete valid `Some` ranking within ~2 s (deadline expiry never `None`, never hangs; cancellation returns `None`) — the loop extends itself to engines added later |
| `engine.rs` (budget) | search with `time_ms = 50` from startpos still returns `Done` with the depth-1 completed candidates (never empty, never panics) |
| `match.rs` | `pair_colors`: game 0 a=White, game 1 swapped; `standings` on hand-built records (wins/draws/points×2/ordering); adjudication: mate → mover wins, stalemate → draw, FEN repeated 3× → `Repetition`, beyond `max_plies` → `MaxPlies`; `match_pgn` contains engine+version/seed/budget headers and the result; **deterministic smoke**: `run_match(random vs qwen4basalt, games=1, FixedDepth(1), max_plies=12, fixed seed)` terminates with one complete record of legal moves (no GUI, no real timing) |
| `analysis.rs` | `cp_loss`: unchanged position → 0; White from +300 to −200 → 500; same values with Black moving → 500 (sign!); mate-for becoming mate-against → large loss (> 90_000); thresholds: loss 10→ Best, 11→ Good, 30→ Good, 31→ Inaccuracy, 80→ Inaccuracy, 81→ Mistake, 200→ Mistake, 201→ Blunder; opening: Ruy López prefix → name, unknown prefix → `None`; hanging piece: FEN with undefended attacked knight → detected; same knight defended by a pawn → not detected |

If a test is impossible because the pinned version's API differs,
replace it with the closest equivalent test and note why in a
comment — never silently delete it.

---

## 10. Rules for the implementing AI

Development rules are canonical in `AGENTS.md` (change workflow,
languages/source language, versioning, tests, feedback loop) —
this section no longer duplicates them. Plan-specific rules that
remain:

1. Follow the plan's file, type and function names (§3–§4); do not
   invent behavior outside §1/§6–§7 without first recording the
   intent (AGENTS.md workflow step 2).
2. Fully offline, no new dependencies or external processes
   (§1/§2): the only sockets are the feedback port and the
   debug-build-only UI command port.
3. Engines by different AIs follow §5.9 (one module per author,
   integrator registers, trait breaks bump the app version).
4. Matches obey the §5.9 fairness invariants, no exceptions.

---

## 11. Final acceptance checklist

- [ ] `cargo build --release` and `cargo test` green.
- [ ] **Offline**: with networking disabled (airplane mode) the program
      starts and plays; `grep -Rn "Command::new\|UdpStream\|reqwest\|ureq" src/` finds nothing
      and socket tokens (`TcpStream`/`TcpListener`/`std::net`) exist only
      in `src/feedback.rs` (the feedback port and the debug-only UI
      command port; `python3 tools/check_release.py` enforces exactly
      this; `src/debug_ui.rs` holds no socket code).
- [ ] Engine: finds mate in 1 and the free queen in tests;
      `search_depth` shown in the UI rises while thinking.
- [ ] **Interchangeable engines**: opponent and analysis engines are
      selectable (any registered engine); the choice survives a restart
      (settings); an unknown engine id in settings falls back to
      `qwen4basalt` (`DEFAULT_ENGINE`) without crashing.
- [ ] **Engine-vs-engine match**: a 2-game match with swapped colors
      plays itself on the board, standings and exported PGN agree
      (headers with id+version, seed, budget, results); stopping
      mid-game (console `stopmatch`; no Stop button) discards the
      current game and leaves no phantom moves.
- [ ] **CLI**: `--diag` prints a bench per registered non-random engine;
      `--match random qwen4basalt --games 1 --depth 1` finishes in a
      terminal and prints result/standings; `--selfcheck` lists
      every engine.
- [ ] **Illegal engine output forfeits loudly**: a test engine returning
      an illegal move (or panicking) loses the match game at once with
      the fault in the record/PGN header, and against a human opens the
      "Illegal move by engine" dialog naming engine, move and reason —
      never a silent discard.
- [ ] Full game against the engine at all 5 levels (Beginner plays
      badly for real, Advanced at depth 4); starting color chosen,
      *Flip* and *Undo* correct (also while the engine "thinks": no
      phantom moves).
- [ ] Click or drag (mouse and trackpad) a piece → legal moves shown
      on press; promotion popup; check in red; mate/stalemate/draw
      announced. Right panel shows the SAN game history (auto-scroll)
      and the live engine thinking (engine, depth, nodes, elapsed,
      best-so-far line) while a search runs.
- [ ] Errors open an explanatory dialog (title, concrete reason,
      solution hint, fix action): invalid FEN, same-engine match,
      engine failure — never a status-bar line alone.
- [ ] Feedback port: `state.json` in the data dir mirrors the live
      position; the TCP command port on the LAN answers
      `fen`/`state`/`board`/`eval` (bind logged; `--port off` disables).
- [ ] Debug-only UI command port (debug builds): `shot` saves a PNG
      (Windows full native window rect, other platforms Slint content
      snapshot), `click`/`move`/`key` drive the main window on Windows
      (`SIMPLECHESS_DEBUG_PORT=off` disables; release builds do not
      open it; never exposed beyond localhost unless explicitly opted
      in); on Windows these debug UI commands run directly on the debug
      connection thread so they work while a native menu is open.
- [ ] Evaluation bar and top-3 update after every move; `Mate` shown
      as `M3` etc.
- [ ] *Hint* draws the arrow on the best move (depth 4, multipv 3).
- [ ] Coach: normal move → Good/Best; gifted queen → Blunder naming
      the best move.
- [ ] Hanging piece highlighted and listed (clickable).
- [ ] Correct opening name for Ruy López / Sicilian.
- [ ] FEN: loads a valid position, rejects a broken one without
      crashing; *Copy FEN* and *Copy PGN* paste to the clipboard.
- [ ] File → Save game… / Load game…: saving the current game and
      loading it back (possibly after restart) restores board, history
      and undo stack; a corrupted save file opens the error dialog and
      leaves the current board untouched.
- [ ] Timings: in steady state, no perceptible wait beyond ~1.5 s per
      Advanced opponent move; the UI stays fluid during search.
- [ ] Resizable window: the board stays square and readable (use
      `available_size`, min of central panel width/height).

---

## 12. Future extensions (v2, only if the v1 is solid)

Transposition table (zobrist in `board.rs`) to reach depth 5+;
endgame king table; Unicode glyphs with an embedded font;
simple clocks; tactical training (mate in 1/2 generated by
the engine); a larger opening database; an opening book *generated
by the engine itself*. **Multi-engine round-robin tournaments**
(all registered engines, paired games with alternating colors, one
standings table — `match.rs` already has the schedule and standings
to build it) and a **starting-position suite** (a set of FENs/
openings identical for everyone, for more meaningful matches than
2 games from the initial position). External UCI engines = a separate
owner decision (it breaks the §1 "no external binaries" offline rule
and needs a dedicated conformance gate). **GUI migration to Iced was abandoned (owner decision,
2026-12-11)** and must not be restarted without a new owner
decision (AGENTS.md §Deliberate deviations). Engines, board,
match runner, settings and l10n stay GUI-free regardless. **Slint port landed and became the default
(owner decision, 2026-12-11; app 0.9.0.0).** Increments 1–3 brought
the Slint window to parity (board/modes/match, menus, error
dialogs, charts, shortcuts, bounds, drag); bare launches now open
Slint. The legacy egui/eframe fallback (`--egui`, `muda` native menu)
was removed on owner request 2026-12-22; Slint is the only window.
**License: GPLv3** —
owner decision 2026-12-12 adopts Slint's GPLv3 terms for the whole
program (`LICENSE` = GPL-3.0-only), replacing the previous MIT
terms; see AGENTS.md deliberate deviations.
