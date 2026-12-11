# SimpleChess — Implementation Plan (interchangeable engines by different AIs)

> A Rust chess program, **100% offline**: you play against the computer
> in a simple window, with plenty of help — hints, coach, position
> analysis, study. The chess engine is **implemented in Rust inside
> the program** (alpha-beta search): no external engine, no child
> processes, no internet (sole socket: the local feedback TCP port, §1).
> It must work on the first try: no baroque
> architectures, no out-of-scope features.
>
> **Central purpose**: the program hosts **interchangeable chess
> engines written by different AIs** (e.g. an "Ember" engine and a
> "Qwen4" engine), all behind the same interface (§4.2bis/§5), so the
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

Open the `SimpleChess/` folder with QwenCode / Qwen and paste:

```text
Implement the SimpleChess project following the file PLAN.md in this
folder literally. Work milestone by milestone, in order: after each
milestone run `cargo build` and `cargo test`, fix any errors, and only
then move to the next. Do not add features not listed in the plan. The
program must work completely offline: no external engines, no internet
calls at runtime (sole exception: the local/LAN feedback TCP port,
AGENTS.md §Feedback port). At the end run the acceptance checklist in section 11
and tell me what you completed and what is missing.
```

The plan is written so the implementing AI does not have to invent
anything: stack, files, module contracts, match fairness rules and
behaviors are fixed. Where a library API may differ between versions,
the plan says to check the pinned version's docs and isolate the
adaptation in a single file (see §4).

---

## 1. Goals and out of scope

### Goals (v1)

A desktop app with a single window that, once built (`cargo build`),
needs nothing else:

- you play a game against the **chosen engine** among those registered
  (§5.9: Ember, Qwen4, DeepSeek, Argon, Spark and Orion — the latter five written
  blind from `ENGINE_SPEC.md` — and Random today, plus any future
  engine by another AI), with 5 difficulty levels;
- you can pit **two registered engines** against each other in
  automatic games (colors alternate every game, identical move budget
  for both, standings and exportable PGN; §6.6) — also from the
  command line (`--match ember <engine-id>`, §5.9), without opening the window;
- a comfortable board, legal moves highlighted on click;
- while you play, the app helps you: suggested best move, position
  evaluation, hanging pieces, comments on your moves ("good",
  "inaccuracy", "mistake", "blunder"), opening name;
- an *Analysis/Study* mode: free board, move both colors, engine
  active on every position, position from FEN, move list, PGN export.

### What "offline" means here

- At **runtime**: zero network, zero downloads, zero external processes
  (no Stockfish, no external UCI engine, no downloaded databases). The
  sole socket allowed is the local feedback TCP command port
  (`src/feedback.rs`, AGENTS.md §Feedback port): LAN/localhost only,
  never an outbound connection — binding it is on by default at GUI
  launch (`127.0.0.1:8765`; LAN bind is explicit opt-in), disable with
  `--port off` / env.
- At **build** time: `eframe` and `shakmaty` come from crates.io the
  first time (`cargo build`); afterwards the executable is autonomous.
- No networking/engine crates: the only dependencies are those in §2.

### Out of scope for v1 — do NOT implement

- external engines or the UCI protocol toward other programs, and no
  dynamic loading of binaries: the engine registry is compile-time (§5.9);
- multi-engine round-robin tournaments in the UI (v1 = pairwise matches; §12);
- clocks/game timers, online play, accounts, databases;
- dragging pieces: click→click only;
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
| GUI | **`eframe` / `egui`** (one window; migration to Iced planned, §12) | Immediate mode: very little state code, native mouse clicks, well suited to an implementing AI |
| Engine thread | 1 dedicated thread + `std::sync::mpsc`, `AtomicBool` cancellation flag | No tokio/async: smaller error surface |
| Randomness for easy levels | Tiny xorshift64* PRNG written in `engine.rs` | No extra crate |
| Interface | EFIGS l10n keys via `src/l10n.rs` (see AGENTS.md §Languages; "Italian" elsewhere in this plan = the `it` row, never hardcoded) | House habit from MandelF |
| Persistence | Tolerant `settings.json` (AGENTS.md §Persistence): language, level, selected engines, mode; the game in progress is never saved | Like MandelF: resume preferences, not state |

Exact dependencies in `Cargo.toml` — pin to the latest mutually
compatible versions available at scaffold time and **do not change
them afterwards** without reason:

```toml
[package]
name = "simplechess"
version = "0.7.0"
edition = "2021"

[dependencies]
eframe = "0.29"
shakmaty = "0.27"
# PNG decoding only, for the embedded piece images (assets/pieces/).
image = { version = "0.25", default-features = false, features = ["png"] }

# Native macOS menu bar (NSMenu); other platforms use the egui menu bar.
[target.'cfg(target_os = "macos")'.dependencies]
muda = "0.17"
```

> Note for the implementing AI: `eframe` re-exports `egui` as
> `eframe::egui`; do not add `egui` separately. Check the `shakmaty`
> 0.27 APIs on docs.rs at the start (milestone 0) and adapt the helpers
> in `src/board.rs` (§4.1); no other file may know shakmaty internals.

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
    ├── main.rs               ← entry point: eframe window or CLI
    │                           (--selfcheck / --diag / --bench / --match / --console / --port, §5.9)
    ├── app.rs                ← app state, UI loop, UI event handling
    ├── board.rs              ← the ONLY file talking to shakmaty (§4.1)
    ├── engine.rs             ← ChessEngine trait, shared types, configurable
    │                           alpha-beta baseline, PRNG (§5)
    ├── engines/
    │   ├── mod.rs            ← REGISTRY: EngineInfo of every engine +
    │                           │   create_engine(id) (§5.9)
    │   ├── ember.rs          ← the "Ember" engine (plan baseline, §5.9)
    │   ├── qwen4.rs          ← Qwen4-authored engine, written blind from
    │   │                       │   ENGINE_SPEC.md (§5.9)
    │   ├── deepseek.rs       ← DeepSeek-authored engine, written blind from
    │   │                       │   ENGINE_SPEC.md (§5.9)
    │   ├── argon.rs          ← Argon-authored engine, written blind from
    │   │                       │   ENGINE_SPEC.md (§5.9)
    │   └── random.rs         ← Random engine (match/CLI smoke tests only)
    ├── match.rs              ← engine-vs-engine runner: color schedule,
    │                           adjudication, standings, PGN (§6.6)
    ├── feedback.rs           ← TCP feedback command port (AGENTS.md §Feedback port)
    ├── pieces.rs             ← embedded piece PNGs → egui textures
    ├── version.rs l10n.rs settings.rs log.rs   ← workflow modules (AGENTS.md)
    └── analysis.rs           ← coach move classification, hanging pieces,
                                opening, material (§7; milestone M4)
```

Rules:

- `app.rs` holds the egui UI and state; it uses `board.rs` for anything
  chess-related, never `shakmaty` directly.
- `engine.rs` knows nothing about the UI: it receives FEN + parameters,
  returns typed results over a channel. It must never block the UI.
- **`src/engines/<id>.rs` = one file per authoring AI.** An engine knows
  only `board.rs` + the types in `engine.rs`; never UI, never I/O, never
  network. Registering = one line in `engines/mod.rs` (stable id, never
  rename it: settings, CLI and match PGNs cite it).
- `match.rs` is pure (no egui): the same `run_match` serves the UI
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

pub type EngineId = &'static str;   // stable: "ember" | "qwen4" | "random" | …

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
    Search(SearchRequest),
    StartMatch(MatchRequest),   // type defined in match.rs (§6.6)
    Quit,
}

pub enum EngineEvent {
    Info { request_id: u64, depth: u32, candidates: Vec<Candidate> },
    Done { request_id: u64, depth: u32, candidates: Vec<Candidate>,
           chosen_uci: String },
    MatchStarted { match_id: u64, total_games: u32 },
    MatchGameStarted { match_id: u64, game_index: u32,
                       white: EngineId, black: EngineId, fen: String },
    MatchMove { match_id: u64, game_index: u32, ply: u32,
                uci: String, fen_after: String },
    MatchGameEnded { match_id: u64, game_index: u32, record: GameRecord },
    MatchEnded { match_id: u64, games: Vec<GameRecord> },
    Failed(String),   // e.g. received FEN invalid: the UI shows it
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
    pub id: EngineId,               // stable, e.g. "ember"
    pub name: &'static str,         // shown in UI, e.g. "Ember"
    pub author: &'static str,       // who wrote it, e.g. "Muse Ember"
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
    // None = aborted mid-search: the caller keeps the previous
    // completed depth (the baseline does this internally, §5.3).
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
pub const DEFAULT_ENGINE: EngineId = "ember";
```

`App`/thread never know the individual engines: unknown id →
`create_engine` returns `None` → `EngineEvent::Failed` shown in UI.

### 4.3 App state (`app.rs`)

```rust
enum Mode {
    VsEngine { player: Color },   // you play the chosen engine
    EngineMatch,                  // two registered engines clash (§6.6)
    Analysis,                     // free board (study)
    TwoPlayers,                   // two humans on one screen
}

struct App {
    board: Board,
    fen_stack: Vec<String>,       // for undo
    history_uci: Vec<String>,     // played moves (opening name/PGN)
    mode: Mode,
    level: u8,                    // 1..=5, default 3 (opponent difficulty)
    opponent_engine: EngineId,    // VsEngine opponent (default "ember")
    analysis_engine: EngineId,    // analysis/coach/hint engine (default "ember"):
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

---

## 5. The engines (`engine.rs` = framework + baseline, `src/engines/` = one file per AI)

This section describes the **baseline** (`AlphaBetaEngine` in
`engine.rs`): a negamax alpha-beta with quiescence search,
piece-square tables and iterative deepening with a time budget.
Depth 3–4 with quiescence: more than enough for a training opponent
and sensible suggestions (it is not Stockfish: **never promise the
user "objective" evaluations** — they are those of whichever engine
is analyzing).

The baseline is one implementation of the `ChessEngine` trait
(§4.2bis) with parameters in `EngineConfig` (§5.9); Ember is the
baseline configuration. **Qwen4 is implemented and registered**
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
- `Arc<AtomicBool> cancel`: shared with the UI. When the UI sends a
  new `Search` it first sets `cancel = true`, increments `request_id`,
  then sends the command. The running search notices the flag
  (periodic check, §5.3) and aborts quickly; the thread then reads
  the next command. At the start of every search: `cancel = false`.
- `Quit`: sets `cancel = true`, sends `Quit`, the thread exits
  (called when the window is about to close).
- Invalid FEN in a `Search`: sends `Failed(...)` and continues
  (the thread never dies on bad input).
- Every event carries `request_id`: **the UI silently discards events
  with a stale id** (the user moved while the engine was thinking).
  This prevents "phantom" moves.
- `Search(req)`: the thread creates the engine via
  `engines::create_engine(req.engine_id)` (unknown id → `Failed`),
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
  searches; *Stop match* sets `cancel = true`.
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
// Returns (internal side-to-move score, PV in UCI) or None when the
// search was cancelled / time expired.
fn negamax(&mut self, board: &Board, depth: u32, ply: u32,
           alpha: i32, beta: i32) -> Option<(i32, Vec<String>)>

fn quiescence(&mut self, board: &Board, ply: u32,
              alpha: i32, beta: i32) -> Option<(i32, Vec<String>)>
```

Rules (follow literally):

1. **Time/cancellation check**: increment a counter every 2048 nodes;
   whenever `nodes % 2048 == 0` verify
   `Instant::now() >= deadline || cancel.load()` → return `None`.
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
board = Board::from_fen(req.fen)          // or Failed(...)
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
        r = negamax(child, depth-1, ...)   // None →abort the WHOLE depth
        if r is None → discard the partial depth, use the last completed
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
move. Weights live in `EngineConfig` (§5.9): the Ember baseline uses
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

Registered engines in v1 (`src/engines/mod.rs`, order = selector order):

| id | Name | Author (metadata) | Configuration |
|---|---|---|---|
| `ember` | Ember | Muse Ember | Exact §5.5 baseline: mobility 2, bishop pair 30, extras 0, quiescence on |
| `qwen4` | Qwen4 | Qwen4 | Own implementation v0.1.0, written blind from `ENGINE_SPEC.md` (isolation rule there): iterative-deepening negamax, capture quiescence with check evasions, own piece-square tables (mirrored for Black), bishop pair, king endgame switch |
| `deepseek` | DeepSeek | DeepSeek | Own implementation v0.1.0, written blind from `ENGINE_SPEC.md`: iterative-deepening negamax, quiescence with check evasions, killer/history ordering, own PST + pawn-structure evaluation (passers, rook files, king shield), mate early-exit |
| `argon` | Argon | Argon | Own implementation v0.1.0, written blind from `ENGINE_SPEC.md`: iterative-deepening PVS negamax, full-window root scores, quiescence with horizon check evasions, killer/history ordering, tapered MG/EG pawn-structure evaluation |
| `spark` | Spark | Muse Spark | Own implementation v0.1.0, written blind from `ENGINE_SPEC.md` under the same isolation rule: parallel multi-core root search (`std::thread::scope`, one worker per root move, deterministic merge), PVS + LMR + futility/mate-distance pruning, capture/check-evasion quiescence, tapered PeSTO-style MG/EG evaluation with pawn structure, king shelter/storm, outposts and threat terms |
| `orion` | Orion | Orion | Own implementation v0.1.0, written blind from `ENGINE_SPEC.md` under the same isolation rule: parallel full-window root search (scoped workers over round-robin root buckets, deterministic merge by side-to-move score then UCI), capture/check-evasion quiescence, material + piece-square evaluation |
| `random` | Random | SimpleChess (dev) | No search: all legal moves at `Cp(0)` shuffled by seed; exists to test matches/CLI fast, excluded from `--diag` |

`qwen4` was previously a baseline **configuration variant**; that
implementation was deleted by owner decision (2026-12-11) so the
engine is genuinely Qwen4-authored. `ENGINE_SPEC.md` is the complete,
self-contained assignment for that session — behavioral contract and
allowed API only, with a fundamental isolation rule: **no reading
any other engine's implementation** (Ember, Random, or the baseline
search/evaluation inside `engine.rs`), in the working tree or via git
history. Qwen4 delivered, fixed the PST mirroring and the
release-profile `debug_assert!` move-play bugs found in integration
review, and the integrator registered the id after conformance (§6 of
the spec; app 0.4.0.0). The baseline stays the reference for
comparison.

Adding another AI's engine = this checklist, nothing else:

1. New file `src/engines/<id>.rs` with `info()` (author = the writing
   model) and `search()` honoring `SearchContext::tick()`; new engines
   must parallelize across all available CPU cores with a
   deterministic merge (ENGINE_SPEC.md §3.11, owner decision
   2026-12-11 — Spark is the reference; single-threaded submissions
   no longer conform).
2. One registration line in `engines/mod.rs::all_engines` +
   `create_engine`. Lowercase id without spaces, never renamed later.
3. `cargo test` green: the §9 conformance test loops over **all**
   registered engines (mate in 1, free queen, always-legal chosen
   move, fast abort on a tiny deadline) with no changes needed.
4. `TODO.md` row closed with `Verified:` and a `CHANGELOG.md` note
   (id, author, engine version). Bump the *engine* metadata version
   on every playing-behavior change.

Headless CLI (`main.rs` parses args **before** opening the window;
diagnostic surface in English, never localized):

```text
simplechess --selfcheck
simplechess --diag [--engine ember]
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
- An engine ignoring `ctx.tick()` is non-conforming: the conformance
  test exposes it with a 1 ms deadline.
- **Illegal output loses by forfeit**: every engine output is validated
  (`validate_ranked` in `engine.rs`: legal, duplicate-free ranking,
  PVs legal and starting with their move) and searches are panic-caught.
  An illegal/absent/panicking output ends the match game immediately
  as a loss for that side (`EndReason::IllegalMove`, fault engine+move
  in the record and PGN `[Fault]` header) and opens the error dialog;
  in a human game it sends `EngineFault`, forfeits the game and shows
  the same dialog. Nothing is ever silently discarded.

---

## 6. Interface (one window, egui)

Initial window 1150×760. Layout:

```text
┌──────────────────────────────────────────────────────────────┐
│ File   Game   View   Help                                    │  menu bar (AGENTS.md §Menus)
│ [New game ▾ color] [Undo] [Flip] [Hint]                      │  command bar
│  Mode: ● Against engine ○ Engine vs Engine ○ Analysis ○ Two  │
│  Difficulty: [Beginner|Easy|Medium|Hard|Advanced]            │
│  Opponent engine: [Ember ▾]   Analysis engine: [Ember ▾]     │
├──────────┬───────────────────────────────────┬───────────────┤
│          │                                   │  Status:       │
│  eval    │                                   │  Turn: White   │
│  bar     │      8×8 BOARD                    │  Opening: ...  │
│ (vert.)  │      (coordinates a–h, 1–8)       │  Material: +1  │
│          │                                   │                │
│          │                                   │  Coach:…       │
│          │                                   │                │
│          │                                   │  Thinking:…     │
│          │                                   │                │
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
View ▸ Theme radio submenu; `System` follows the OS theme live via egui
`ThemePreference`, explicit choices override it; applied immediately.

### 6.1 Board

- 8×8 rectangles (`egui::Painter`), colors: light squares `#E8D8B0`,
  dark squares `#8A5A33` (fixed in v1, no themes).
- Pieces: **embedded PNG images** (`assets/pieces/{white,black}-*.png`,
  256×256 transparent, generated by `tools/make_pieces.py`; decoded
  with the `image` crate, PNG format only, at startup into egui
  textures in `src/pieces.rs`). White = near-white fill with black
  outline on Black's glyph shapes, Black = near-black fill with light
  outline. If a texture ever fails to decode, fall back to large bold
  letters (`P N B R Q K`). (Unicode glyphs ♔–♟ must NOT be drawn as
  text: egui's default font often lacks them.)
- Coordinates: file letters `a`–`h` on the first rank, numbers `1`–`8`
  on the first file, small, on the border squares.
- Highlighting (in this drawing order):
  1. last move: translucent yellow box on `from`/`to`;
  2. selected square: thick border;
  3. legal destinations of the selected piece: dot in the square,
     ring if it is a capture;
  4. king in check: red background on the king's square;
  5. hanging piece (if `show_hints`): small red triangle/dot in a
     corner of the square;
  6. hint arrow: line with arrowhead from the start square to the
     destination square, translucent green.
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
  in matches the current game's assignment, or the selected pair
  before the first game starts).

### 6.2 Evaluation bar

- Vertical strip left of the board: white portion proportional to
  `p = 1/(1+e^(−cp/500))` on the best candidate's **White-perspective**
  score. For `Mate(n)`: `p = 0.97` if for White, `0.03` if against.
- Beside/below: text in pawns, White's perspective (`+0.35`, or
  `M3` / `-M2` for mate) and the reached depth: `depth 4`.

### 6.3 Right panel

- **Status**: turn, check, game over.
- **Opening**: current name (§7.4), if recognized.
- **Material**: material difference in pawns in White's favor
  (e.g. `+1`), plus captured pieces as small letters (White's
  captures and Black's captures on two rows).
- **Coach**: the coach's latest sentence (§7.2).
- (Removed by owner request, 2026-12-11: the **Best moves** top-3
  section and the **Hanging pieces** list section. The current best
  move + PV remain visible in Engine thinking below; hanging pieces
  remain marked on the board (§6.1) and in the snapshot.)
- **Played moves**: two-column list (`1. e4 e5`) in SAN, read-only,
  scrollable with auto-scroll to the last move (latest move bold).
- **Engine thinking**: live panel while a search runs (and a summary of
  the last completed one): which engine, current/max depth, node count,
  elapsed seconds, and the best move + score + PV seen so far. Fed by
  `Info` events, which carry depth, nodes and engine id in addition to
  the candidates. Spinner shown while pending.

### 6.4 Command bar and settings

Buttons: *New game* (color menu: White/Black/Random),
*Undo move* (in VsEngine also undoes the engine's reply, i.e. 2 plies
— or 1 if the engine has not replied yet),
*Flip*, *Hint* (forces an Analysis search and draws the arrow on the
best move, §7.1).

Difficulty: 5 radio buttons or a 1–5 slider:
`Beginner · Easy · Medium · Hard · Advanced` (§5.2/§5.7). Default: Medium (3).

Toggles (checkboxes): *Automatic analysis*, *Coach*,
*Visual hints*. All on by default.

**Engine selectors** (data from `engines::all_engines()`, `name`
shown, `author`+`version` in the tooltip; choice persisted in
settings): *Opponent engine* for VsEngine and *Analysis engine* for
analysis/coach/hint (§5.2), both defaulting to `ember`. In
*Engine vs Engine* mode the two selectors become *White* / *Black*
with the match controls of §6.6 in their place.

**Match controls** (visible only in *Engine vs Engine* mode):
*White* [selector], *Black* [selector], *Games* [2|4|6|10],
*Budget* [Fixed depth 1–4 | Fixed time 250/500/1000 ms], *Speed*
[Instant|Watch 500 ms|Calm 1500 ms], *Start match* / *Stop* buttons.
During a match the right panel shows `Game x/N`, the partial
standings per engine and finished games' results; the board is
read-only (clicks ignored, message in the status bar) and *Undo* is
disabled (there is *Stop* instead).

At the bottom: FEN field + *Load*; *Copy FEN*; *Copy PGN* (egui
clipboard). FEN errors → message under the field, the game never breaks.

### 6.5 Flow of a game against the engine

1. `New game` → `board = startpos` (or loaded FEN), undo stack and
   history cleared, send one `Search`: in VsEngine with
   `purpose = Opponent{level}` (Analysis parameters if
   `analysis_on`, otherwise the level's, §5.2) — if you play Black,
   the engine plays move 1 when `Done` arrives. In
   Analysis/TwoPlayers: `purpose = Analysis` only if `analysis_on`.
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
   (`cancel = true`), no further requests.
5. `Undo move`: `cancel = true`, increment `request_id` (in-flight
   events become stale and are discarded), pop the FEN stack,
   shorten history, clear coach, fresh Analysis search on the
   restored position.

In *Analysis* mode you move both colors, analysis restarts after
every move. In *Two players*: like Analysis but without mandatory
automatic analysis.

### 6.6 Engine vs Engine flow (`src/match.rs`)

The heart of the mode is `match::run_match`: pure, synchronous, no UI.
The engine thread calls it (translating progress into `Match*` events,
§4.2) and so does the `--match` CLI. The match panel shows the per-game
White/Black assignment, the standings, and a cumulative score-by-game
chart (one line per engine, updated live as games end and final at match
end). Transport controls are Play/Pause/Stop; Pause freezes the runner
between moves (a search already running finishes its current move first).
Displayed evaluations always come from one designated engine (the
analysis engine in human modes; in matches the analysis engine if it is
in the pair, even when it is not one of the two playing (the runner runs extra
evaluation searches with it; played moves are unaffected); per-depth search progress is reported
during matches so the thinking line shows the depth reached even under
time budgets, including the current best move and its PV for the
searching phase (mover or evaluator), and the thinking elapsed resets whenever the searching
engine changes (mover search vs evaluation search within a ply, so each
phase shows its own time against the per-move budget), and the White/Black pair selectors follow the board
orientation like the color labels. The evaluation engine is selectable
in the pinned panel selector (and the Analysis engine menus).
Types:

```rust
pub enum MatchBudget { FixedDepth(u32), FixedTimeMs(u64) }

pub struct MatchRequest {
    pub match_id: u64,
    pub engine_a: EngineId, pub engine_b: EngineId,  // "a" is White in game 1
    pub games: u32,                                  // UI: 2|4|8|16
    pub start_fen: String,                           // same for every game
    pub budget: MatchBudget,                         // identical for both (§5.9)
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

UI: *Start match* builds the `MatchRequest` (fresh `match_id`,
starting FEN = the FEN field below, startpos by default) and sends
it; `Match*` events with the current id update the board (apply
`uci` with no undo stack), progress and standings (`standings` over
received records). *Stop* = `cancel = true` + UI-side `match_id`
increment (in-flight events discarded). At match end, *Copy PGN*
exports the full `match_pgn(...)`. Exact reproducibility holds with
`FixedDepth`: with `FixedTimeMs` node counts depend on the machine,
and the header declares it.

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
document it with a comment.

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

Every milestone must compile and pass `cargo test` before moving to
the next. One milestone = one round of work for the implementing AI.

### M0 — Scaffold and API check

- `cargo init` in the folder (empty), add the §2 dependencies.
- Open docs.rs for `shakmaty` 0.27 (and `eframe` 0.29) and note in a
  comment at the top of `board.rs` the real functions you use.
- `main.rs` opens an empty window with a CentralPanel titled
  "SimpleChess". Verify: `cargo run` works.

### M1 — Playable board (no engine)

- Complete `board.rs` (§4.1) with 🧪 tests: startpos has 20 legal
  moves; play `e2e4 e7e5 g1f3` via UCI and check the resulting FEN;
  invalid FEN → `Err`; `legal_from` of `e2` at startpos = 2 moves.
- 8×8 rendering, coordinates, letter pieces (§6.1), click→click,
  highlights 1–4, promotion popup, FEN load field.
- Buttons: New, Undo (FEN stack), Flip.
- Two-players mode working.
- Manual check: play to checkmate (fool's mate: f3 e5 g4 Qh4#).

### M2 — Engine framework + baseline (logic only, no new UI)

- Complete `engine.rs`: `evaluate(board, cfg)` + PST (§5.5), ordering,
  `negamax` (§5.3), `quiescence` (§5.4), iterative-deepening root
  with deadline and multipv, `Score` conversion (§5.6), PRNG and the
  `choose_candidate` policy (§5.7); `ChessEngine` trait +
  `SearchContext` (§4.2bis).
- `src/engines/`: `mod.rs` registry + `ember.rs` (baseline config) +
  `qwen4.rs` (Qwen4's own blind implementation, §5.9) + `random.rs`, all behind the trait.
- Conformance tests (§9) looped over **all registered engines**:
  adding an engine must require no new specific tests, only the
  registration.
- 🧪 All §9 tests green, **before** touching the UI.
- Sanity check: the "mate in 1" and "capture the free queen" tests
  pass; a depth-3 search from startpos finishes in < 2 s in the test
  (if it is very slow, the bug is almost certainly in ordering or in
  a superfluous `Board` clone).

### M3 — Engine thread + game vs the computer + analysis in UI

- Thread (§5.1/§5.8): channels, `cancel`, `request_id`, `Info`/`Done`
  events; the thread creates engines from `engines::create_engine`.
- Integration §6.5: VsEngine with the 5 levels against the *selected*
  opponent engine, search flow of §5.2 (one search when opponent and
  analysis engines coincide, queued analysis+opponent otherwise),
  `Done` plays the
  engine's move; *Undo* also cancels in-flight searches.
- UI §6.2–6.4: evaluation bar with depth, clickable top-3, *Hint*
  with arrow (§7.1), difficulty selector, toggles, **opponent/analysis
  engine selectors** from the registry (§5.9).
- Manual check: at Beginner the engine plays visibly silly moves;
  at Advanced it plays well; moving while it "thinks" generates no
  phantom moves. Swap opponent engine mid-game: play changes.

### M4 — Coach and study aids

- `analysis.rs`: `cp_loss` and §7.2 sentences, hanging pieces §7.3,
  openings §7.4, material §7.6.
- 🧪 §9 tests (analysis part).
- UI: coach messages, clickable hanging list, red dot, opening name,
  material/captures.
- Manual check: deliberately give away the queen → coach says
  Blunder and names the best move; open the Ruy López → name correct.

### M5 — Engine-vs-engine match, headless CLI and polish

- Complete `match.rs` (§6.6): `run_match`, adjudication, standings,
  `match_pgn`; thread: `StartMatch` → `Match*` events; UI
  *Engine vs Engine* mode with White/Black selectors, budget, speed,
  *Start/Stop*, progress and standings (§6.4/§6.6).
- CLI in `main.rs` (§5.9): `--match <a> <b> [...]`, per-engine
  `--diag`, and `--selfcheck` over **all** registered engines.
- *Copy PGN*: normal games with minimal headers
  (`[Event "SimpleChess"]`, SAN moves if available otherwise UCI
  noted in the PGN); matches with the §6.6 headers (engine+version,
  seed, budget).
- Friendly error messages everywhere (FEN, cancelled search, unknown
  engine id).
- Manual check: match between two registered engines (Ember vs Qwen4
  today), 2 games at depth 3 (colors
  swapped), standings consistent with the exported PGN; then
  `cargo run --release -- --match random ember --games 1 --depth 1`
  from a terminal with printed results.
- Run `cargo test`, `--selfcheck`, `cargo build --release`, checklist
  §11 **with system networking disabled** (airplane mode).

---

## 9. Required automated tests

All in `#[cfg(test)]` in the indicated files. Fast (< a few seconds
total) and deterministic: no CPU/timing-dependent tests, except the
generous budget in M2.

| File | Test |
|---|---|
| `board.rs` | startpos = 20 legal moves; `e2e4 e7e5 g1f3` → expected FEN; broken FEN → `Err`; promotion `e7e8q` appears among legal moves and `captured` is set on a capture; `attackers_of` on a known square |
| `engine.rs` | `evaluate(startpos, ember_cfg) == 0`; pawn `e7` > pawn `e2` (ceteris paribus); knight `d5` > knight `a1`; PST black/white symmetry; **configs truly diverge**: on a position with a passed pawn and king shield, a custom-config `evaluate` ≠ ember; **mate in 1** found: FEN `6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1` → best `e8` with `Score::Mate(1)`; **free queen**: position with an undefended capturable black queen → best move captures it; **promotion**: pawn one step away → best move promotes to queen; stalemate → no-move search / score 0; `to_white_score` sign conversion for both colors (§5.6); `choose_candidate`: Match purpose → index 0 always; Opponent level 5 → 0, level 1 with a given seed → index within the pool and different across seeds (two fixed seeds, expected outcome computed once by hand and pinned in the test) |
| `engines/mod.rs` | unique ids, `create_engine("nonexistent") == None`; **conformance loop over every registered engine**: mate in 1 (`e8`), free queen captured, rank-1/chosen always legal in 3 positions, fast abort with `time_ms = 1` (returns `None` or output within ~1 s, never hangs) — the loop extends itself to engines added later |
| `engine.rs` (budget) | search with `time_ms = 50` from startpos still returns `Done` with the depth-1 completed candidates (never empty, never panics) |
| `match.rs` | `pair_colors`: game 0 a=White, game 1 swapped; `standings` on hand-built records (wins/draws/points×2/ordering); adjudication: mate → mover wins, stalemate → draw, FEN repeated 3× → `Repetition`, beyond `max_plies` → `MaxPlies`; `match_pgn` contains engine+version/seed/budget headers and the result; **deterministic smoke**: `run_match(random vs ember, games=1, FixedDepth(1), max_plies=12, fixed seed)` terminates with one complete record of legal moves (no GUI, no real timing) |
| `analysis.rs` | `cp_loss`: unchanged position → 0; White from +300 to −200 → 500; same values with Black moving → 500 (sign!); mate-for becoming mate-against → large loss (> 90_000); thresholds: loss 10→ Best, 11→ Good, 30→ Good, 31→ Inaccuracy, 80→ Inaccuracy, 81→ Mistake, 200→ Mistake, 201→ Blunder; opening: Ruy López prefix → name, unknown prefix → `None`; hanging piece: FEN with undefended attacked knight → detected; same knight defended by a pawn → not detected |

If a test is impossible because the pinned version's API differs,
replace it with the closest equivalent test and note why in a
comment — never silently delete it.

---

## 10. Rules for the implementing AI

1. Follow the plan's file, type and function names. If something is
   not in the plan, do not invent it: the simplest version honoring
   the contract, noted in the final report.
2. **Fully offline**: no new dependencies, no external processes, no
   network, no async/tokio, no `unsafe`.
3. UI text only via l10n keys (AGENTS.md §Languages: never hardcoded
   strings, Italian is the `it` row); diagnostics/CLI in English.
   No hardcoded Italian in `src/engines/*` and `match.rs`.
   **All source files are in English** — identifiers, comments, doc
   comments, test names/messages, log and CLI strings (AGENTS.md
   §Source language); the sole multilingual data allowed in the tree
   is the l10n table itself.
4. `unwrap()` only where the invariant is obvious and commented
   (e.g. square conversion from coordinates generated by a 0..8 loop).
5. The engine thread never blocks the UI: only `mpsc` channels +
   `AtomicBool`; the UI `try_recv`s every frame.
6. Events with a stale `request_id`: silently discarded, always.
7. If a search is too slow in the middlegame (> 3 s at depth 4 within
   budget), suspect first: missing ordering, full-window root with
   multipv 1, quiescence without a ply cap. Fix there; do not quietly
   lower the depth.
8. At the end of every milestone: `cargo build && cargo test`, then a
   short report (done, tested, deviations and why).
9. Do not touch this `PLAN.md` (intent changes are the owner's).
10. **Engines by different AIs**: an engine lives in
    `src/engines/<id>.rs`, implements `ChessEngine`, declares `info()`
    with author = the writing model and its **own** version; it does
    not touch other engines' files (only its registry line in
    `engines/mod.rs`, made by whoever integrates). Breaking the trait
    = app version bump and updating every engine, never a silent change.
11. Matches obey the §5.9 fairness invariants: equal budgets,
    alternating colors, fresh instances per game, seed in the PGN.
    No exceptions because "this engine is slower".

---

## 11. Final acceptance checklist

- [ ] `cargo build --release` and `cargo test` green.
- [ ] **Offline**: with networking disabled (airplane mode) the program
      starts and plays; `grep -Rn "Command::new\|UdpStream\|reqwest\|ureq" src/` finds nothing
      and socket tokens (`TcpStream`/`TcpListener`/`std::net`) exist only
      in `src/feedback.rs` (the LAN feedback port; `python3
      tools/check_release.py` enforces exactly this).
- [ ] Engine: finds mate in 1 and the free queen in tests;
      `search_depth` shown in the UI rises while thinking.
- [ ] **Interchangeable engines**: opponent and analysis engines are
      selectable (Ember/Qwen4/Random today); the choice survives a restart
      (settings); an unknown engine id in settings falls back to
      `ember` without crashing.
- [ ] **Engine-vs-engine match**: a 2-game match with swapped colors
      plays itself on the board, standings and exported PGN agree
      (headers with id+version, seed, budget, results); *Stop*
      mid-game discards the current game and leaves no phantom moves.
- [ ] **CLI**: `--diag` prints a bench per registered non-random engine
      (Ember and Qwen4 today);
      `--match random ember --games 1 --depth 1` finishes in a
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
endgame king table; Unicode glyphs with an embedded font; piece
dragging; simple clocks; tactical training (mate in 1/2 generated by
the engine); a larger opening database; an opening book *generated
by the engine itself*. **Multi-engine round-robin tournaments**
(all registered engines, paired games with alternating colors, one
standings table — `match.rs` already has the schedule and standings
to build it) and a **starting-position suite** (a set of FENs/
openings identical for everyone, for more meaningful matches than
2 games from the initial position). External UCI engines = a separate
owner decision (it breaks the §1 "no external binaries" offline rule
and needs a dedicated conformance gate). **GUI migration to Iced
(owner request, 2026-12-11; prepared, not yet started).** The shipped
UI stays eframe/egui until a spike proves the replacement: phases —
(1) decouple shared modules from egui types (feedback repaint as a
plain callback, pieces as PNG bytes / decoded RGBA; only `app.rs` and
`main.rs` may know egui), (2) a board-only Iced shell (window, board
render, click/drag, one engine reply) built and run on macOS arm64 and
Windows, (3) port panels/menus/dialogs and the feedback snapshot/
console surface, (4) drop eframe (the muda native menus can stay: they
are toolkit-independent). Engines, board, match runner, settings and
l10n are already GUI-free and must stay that way during the move;
`Cargo.toml` gains `iced` only at phase 2, pinned like the rest. Until
the spike passes: egui remains the only shipped UI, and nothing else
from this list moves. **Spike shape (added 2026-12-11):** the phase-2
spike lives behind the `iced-spike` Cargo feature and a `--iced` CLI
flag (`src/iced_spike.rs`): one window, the board with the embedded
piece PNGs, click/drag moves against one engine reply, and a New-game
button — nothing else ported. The default build is unchanged (egui
only, no iced linked); the spike uses Iced's CPU (tiny-skia) renderer
only to prove shell/input/engine wiring; wgpu vs tiny-skia for the
real port is decided at phase 3. The spike adopts the shipped
app's professional palette from day one (deep-green accent `#2E7D5B`
for selection/targets/primary actions, unchanged board square colors)
and icon-glyph button labels with the embedded piece PNGs on the
board. Gate: the spike builds and the window
opens and plays a move on macOS arm64 **and** Windows.
