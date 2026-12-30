# Engine Implementation Specification — template

> **Assignment**: write a new chess engine for SimpleChess from
> scratch, as an original implementation by its author. The
> deliverable is **two files**: the multi-core engine
> `src/engines/multicore/<engine-id>.rs` and its single-core twin
> `src/engines/singlecore/<engine-id>sc.rs` (both mandatory — see
> §1 and §3.11).
>
> **Template — the integrator fills in three values before handing
> this out** (replace every placeholder token in this file). All three
> are **derived from the name of the AI model that is writing the
> engine** (its author identity), never from arbitrary codenames:
>
> | Token | Meaning | Derivation |
> |---|---|---|
> | `<engine-id>` | lowercase id, stable forever | the writing AI's model name, lowercased with spaces/punctuation removed (short version/qualifier only if needed for uniqueness) |
> | `<Author>` | author display name (metadata + UI) | the writing AI's model name as displayed |
> | `<Name>` | PascalCase prefix for the engine struct | PascalCase form of the same name |
>
> Example: the model `Mistral 5 Nano` writes with `<engine-id>` =
> `mistral5nano`, `<Author>` = `Mistral 5 Nano`, `<Name>` =
> `Mistral5Nano` (single-core twin: id `mistral5nanosc`, same name).
> `info().id`, `info().name`, `info().author`, the struct name, both
> file names and both `description_key`s must all follow this naming.
>
> The integrator also adds the two description rows
> `engine.<engine-id>.desc` and `engine.<engine-id>sc.desc` to
> `src/l10n.rs` before delivery (see §6 step 1).

## 0. Isolation rules — FUNDAMENTAL

This engine must be an **independent implementation**. To guarantee
that, the following are **forbidden reads** in the engine-author
working session. Do not open, grep, copy from, or reconstruct them —
including via git history (`git log`/`git show` of past versions
counts):

- every other engine module in `src/engines/` (other AIs' implementations)
- the search/evaluation **implementation** inside `src/engine.rs`:
  `AlphaBetaEngine`, `negamax`, `quiescence`, `evaluate`, move
  ordering, piece-square tables, `EngineConfig`, root search
- `PLAN.md` §5.3–§5.5 and §5.9 (baseline algorithm, evaluation
  weights, PST tables, other engines' configurations)
- `src/match.rs` runner internals (you only need §2 of this spec)

**Allowed reads** — this file, plus the interface surface reproduced
verbatim in §2 below. (`src/board.rs` is the shared rules adapter, not
an engine; reading its public API is allowed and expected. The type
definitions in §2 are the contract — import exactly those names.)

**Web research — required**: the isolation rule covers this
repository only, not the outside world. The author must research
modern chess-engine evaluation techniques on the internet by itself
during the session. This spec deliberately does **not** name any
technique: finding them and deciding how to implement them is part of
the assignment (see §5).

If anything here is ambiguous, choose the simplest legal behavior
satisfying the contract and note the assumption in a code comment and
in your final report. Do not edit any file other than
`src/engines/multicore/<engine-id>.rs` and
`src/engines/singlecore/<engine-id>sc.rs` (registration is done by
the integrator after delivery — the authoring session performs no
integration work at all, see §6).

## 1. What you are building

A self-contained Rust module implementing the `ChessEngine` trait: given
a position and a search budget, return every legal root move ranked
best-first, with a White-perspective score, a principal variation (PV)
and the completed search depth. How you search and evaluate is **your
design** (any correct approach that meets §3–§5 is acceptable); the
project only consumes the ranked output. Evaluation quality is a
first-class part of the deliverable, not an afterthought: a careful
positional evaluation is fundamental (§5).

Hard constraints (from the project rules):

- No `unsafe`. No new dependencies. No processes, no network, no file
  I/O, no environment access inside the engine.
- Chess rules come **only** through `crate::board` (see §2.3). Never
  use `shakmaty` directly from the engine module.
- All source text in English (identifiers, comments, test names).
- The engine is created fresh per game and must keep no mutable state
  across `search()` calls (immutable configuration fields are fine).
- **Two variants, always**: every engine is delivered in **two
  versions** — a multi-core engine (`<engine-id>`, `multicore: true`)
  and a single-core twin (`<engine-id>sc`, `multicore: false`), in the
  two files named above. The multi-core variant MUST exploit the
  machine's available CPU cores (std threads, §3.11); the single-core
  twin runs the same search and evaluation sequentially on the calling
  thread. Both are mandatory deliverables, not alternatives: a
  submission with only one of the two files is incomplete. Both must
  pass §4 and meet §5.

## 2. Allowed API (verbatim)

### 2.1 Module skeleton

Multi-core file — `src/engines/multicore/<engine-id>.rs`:

```rust
use crate::board::{Board, Color, PieceKind};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext,
    SearchOutput, SearchPurpose, SearchRequest,
};

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "<engine-id>",
        name: "<Author>",
        author: "<Author>",
        version: "0.1.0",
        description_key: "engine.<engine-id>.desc",
        multicore: true,
    }
}

pub struct <Name>Engine {
    // your own immutable configuration, if any
}

pub fn create() -> <Name>Engine {
    <Name>Engine { /* ... */ }
}

impl ChessEngine for <Name>Engine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        // TODO: your search. Return None only when cancelled via ctx (`ctx.cancel`);
        // deadline expiry returns the best available complete ranking (§3.4/§3.5).
        let _ = (board, req, ctx);
        None
    }
}
```

Single-core twin — `src/engines/singlecore/<engine-id>sc.rs`:

```rust
pub fn info() -> EngineInfo {
    EngineInfo {
        id: "<engine-id>sc",
        name: "<Author>",
        author: "<Author>",
        version: "0.1.0",
        description_key: "engine.<engine-id>sc.desc",
        multicore: false,
    }
}

pub struct <Name>ScEngine {
    // same immutable configuration as the multi-core engine
}

pub fn create() -> <Name>ScEngine {
    <Name>ScEngine { /* ... */ }
}
```

Both files expose the same `info()` / `create()` / `ChessEngine` shape;
`id`, `description_key` and `multicore` differ exactly as shown (`name`
and `author` are identical and both equal the name of the AI model
that wrote the engine — `id` and `<Name>` derive from that same name
as described in the header; the UI shows the same base name with the
⚡ marker only on the multi-core variant).

### 2.2 Types from `crate::engine`

```rust
pub enum Score {
    Cp(i32),      // centipawns, WHITE's perspective (+ = White better)
    Mate(i32),    // mate in N moves BY THE WINNING SIDE (not plies), White if N > 0, Black if N < 0
}
impl Score {
    pub fn white_value(self) -> i32;  // cp, or ±(100000 - 100*|n|) for mate
    pub fn format(self) -> String;    // "+0.35", "M3", "-M2" (UI helper)
}

pub struct Candidate {
    pub rank: u32,        // 1 = best
    pub score: Score,     // WHITE's perspective, always
    pub depth: u32,       // completed depth this candidate came from
    pub move_uci: String, // e.g. "e2e4", "e7e8q"
    pub pv: Vec<String>,  // UCI line; pv[0] == move_uci
}

pub enum SearchPurpose {
    Opponent { level: u8 },  // ranked output only; the *caller* applies
                             // the level policy, you just rank moves
    Analysis,
    Match,
}

pub struct SearchRequest {
    pub engine_id: &'static str,   // always "<engine-id>" for you
    pub fen: String,               // == board position, informational
    pub request_id: u64,
    pub purpose: SearchPurpose,
    pub multipv: u32,              // you may ignore: always return ALL moves
    pub max_depth: u32,            // respect as your depth cap
    pub time_ms: u64,              // budget; ctx.deadline encodes it
    pub seed: u64,                 // only randomness source allowed (see §3)
}

pub struct SearchContext<'a> {
    pub deadline: Instant,
    pub cancel: &'a AtomicBool,
    pub nodes: u64,
    pub progress: Option<&'a dyn Fn(u32, &[Candidate], u64)>,
}
impl SearchContext<'_> {
    /// Count one visited node; returns true when you must abort
    /// (deadline passed or cancellation requested). Call it in your
    /// search hot loop — this is a hard contract requirement.
    pub fn tick(&mut self) -> bool;
}

pub struct SearchOutput {
    pub depth: u32,              // last *completed* depth
    pub nodes: u64,              // nodes visited (ctx.nodes at return)
    pub ranked: Vec<Candidate>,  // ALL legal root moves, best first
}

pub trait ChessEngine: Send {
    fn info(&self) -> EngineInfo;
    fn search(&mut self, board: &Board, req: &SearchRequest,
              ctx: &mut SearchContext<'_>) -> Option<SearchOutput>;
}
```

Also available if useful: `crate::engine::to_white_score(internal: i32,
side_to_move: Color) -> Score` (converts a side-to-move centipawn score
with mate encoded near ±100000 into the public `Score`) and
`crate::engine::XorShift64Star` (seeded PRNG). Using them is optional.
If your internal mate scores encode the distance in *plies*
(±(100000 − p) for a mate p plies away), the public value counts
*moves by the mating side*: `Mate(±((p + 1) / 2))` — e.g. a mate forced
on ply 3 is `Mate(2)`, not `Mate(3)`. `to_white_score` performs exactly
this conversion; rolling your own must reproduce it (§3.2).

### 2.3 Types from `crate::board`

```rust
pub enum Color { White, Black }
impl Color { pub fn opposite(self) -> Color; }

pub enum PieceKind { King, Queen, Rook, Bishop, Knight, Pawn }
impl PieceKind {
    pub fn material_value(self) -> i32;  // P100 N320 B330 R500 Q900 K20000
    pub fn letter(self) -> char;         // 'P' 'N' 'B' 'R' 'Q' 'K'
}

pub struct Square(u8);  // 0 = a1 .. 63 = h8
impl Square {
    pub fn from_coords(file: u8, rank: u8) -> Square;  // both 0..=7
    pub fn file(self) -> u8;
    pub fn rank(self) -> u8;
    pub fn from_uci(s: &str) -> Option<Square>;
    pub fn to_uci(self) -> String;
    pub fn to_shak(self) -> ShakSquare; // internal adapter; engines should not need it
}

pub struct Move {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<PieceKind>,
    pub captured: Option<PieceKind>,
    pub uci: String,
}

pub struct Board { /* opaque, Clone */ }
impl Board {
    pub fn startpos() -> Board;
    pub fn from_fen(s: &str) -> Result<Board, String>;
    pub fn to_fen(&self) -> String;
    pub fn turn(&self) -> Color;
    pub fn piece_at(&self, sq: Square) -> Option<(Color, PieceKind)>;
    pub fn legal_moves(&self) -> Vec<Move>;
    pub fn legal_from(&self, sq: Square) -> Vec<Move>;
    pub fn play(&mut self, m: &Move) -> Result<(), String>;
    pub fn play_uci(&mut self, uci: &str) -> Result<(), String>;
    pub fn san_of(&self, m: &Move) -> String;
    pub fn is_check(&self) -> bool;
    pub fn is_checkmate(&self) -> bool;
    pub fn is_stalemate(&self) -> bool;
    pub fn is_draw(&self) -> bool;    // stalemate, insufficient material, 50-move
    pub fn is_terminal_draw(&self) -> bool; // insufficient material or 50-move only (mate/stalemate come from the move list)
    pub fn play_trusted(&mut self, m: &Move) -> bool; // hot path for moves from this board's legal_moves(); false only if m.from is empty
    pub fn pieces_iter(&self) -> impl Iterator<Item = (Square, Color, PieceKind)> + '_;
    pub fn attacked_count(&self, color: Color) -> usize; // distinct squares attacked by color, no allocation
    pub fn attacked_by(&self, color: Color) -> HashSet<Square>;
    pub fn attackers_of(&self, sq: Square) -> Vec<(Color, PieceKind)>;
    pub fn pieces(&self) -> Vec<(Square, Color, PieceKind)>;
    pub fn perft(&self, depth: u32) -> u64;
    pub fn fullmove_number(&self) -> u32;
}
```

(`Board` is `Clone`; clone-and-play is the intended way to explore.
Inside search/evaluation hot loops, play moves taken from
`legal_moves()` with `play_trusted`, not `play` (`play` re-validates by
regenerating the legal move list); iterate pieces with `pieces_iter()`
(the allocating `pieces()` above is the convenience form).)

## 3. Behavioral contract

1. **Complete ranking**: return *every* legal root move exactly once,
   sorted best-first for the side to move, `rank` = 1..=n in order.
2. **Score perspective**: every `Candidate.score` is White-perspective,
   regardless of who is to move. Mate scores must carry the correct
   sign and prefer faster mates / slower losses (a mate-in-1 line must
   outrank any non-mating line). `Mate(n)` counts **moves by the
   mating side, not plies**: a mate forced on ply 3 from the root (your
   move, opponent's reply, your mating move) is `Mate(2)` in absolute
   value, and being mated on ply 2 is `Mate(-1)` for the mating side's
   opponent. Reporting the ply count as moves violates this contract
   even though sign and ordering survive — it misstates the forced
   distance everywhere the score is shown (§4 includes a mate-in-2
   position that separates the two encodings).
3. **PV accuracy**: `pv[0] == move_uci`, and the PV must be a legal
   sequence from the given board. `depth` is the depth the ranking was
   computed at.
4. **Depth & time**: search up to `req.max_depth`; stop at
   `ctx.deadline`. If time runs out mid-iteration, return the ranking
   of the last *completed* depth; if no depth has completed yet
   (including when the deadline is already past at entry), return a
   complete deterministic depth-0 static ranking of all legal root
   moves (deadline expiry must never yield `None` or an incomplete
   ranking while legal moves exist). A single legal move needs no
   search: return it ranked first. No legal moves (mate/stalemate/drawn
   terminal): return `Some` with empty `ranked`, `depth` 0.
5. **Abort**: poll `ctx.tick()` throughout the search promptly. When
   the poll reports only that `ctx.deadline` has passed, stop deepening
   and return the best available complete ranking per §3.4 (last
   completed depth, else the deterministic depth-0 static ranking) —
   never `None`. When `ctx.cancel` is set (user/match cancellation),
   unwind promptly and return `None` so callers discard the search
   silently. Conformance: with a 1 ms budget from the start position
   your search must return within 2 s, never hang, and must return
   `Some` with a complete legal ranking (a static depth-0 ranking is
   fine when the deadline was already past). With a merely 50 ms
   budget from the start position, depth 1 must complete and be
   returned.
6. **Determinism**: same board + same `max_depth` + same `seed` →
  -identical top move and identical scores, **independent of the
   worker-thread count** (1..N threads give identical rankings at
   every completed depth, §3.11). Use randomness only
   from `req.seed` (never system time, never global state), if at all.
   In `Match` purpose your top move must be your genuine best; level
   weakening for human games is applied by the caller, not by you.
7. **Purpose**: you may ignore `purpose` entirely except that
   `Opponent{level}`/`Match`/`Analysis` all expect the same honest
   ranking (the caller truncates to `multipv` and picks).
8. **Nodes**: report `ctx.nodes` (or your own consistent counter,
   aggregated across all worker threads) in `SearchOutput.nodes`;
   progress callback, if you emit it, is
   `progress(depth, top_candidates, nodes)` after each completed depth,
   called only by the coordinating thread, where `top_candidates` are
   the first `max(1, req.multipv)` candidates of the completed ranking
   (not the full ranking).
9. **Illegal output = automatic loss**: the caller validates your
   complete output before playing anything. An illegal ranked move,
   a duplicate move, an empty ranking while legal moves exist, a PV
   that does not start with its move or leaves the legal tree, a
   panic, or returning `None` when `ctx.cancel` is not set (deadline
   expiry is not an excuse: see §3.4/§3.5) all count as an engine
   fault: in a human game the engine loses by forfeit with a
   prominent dialog; in matches the game is scored as a loss. There
   is no partial credit and no silent discard — validate mentally
   against §4 before delivering.
10. **Match openings are external**: in matches started from the
   standard start position, the runner (not your engine) first plays a
   seeded opening-book line; you are then asked to search the resulting
   position, with either side possibly to move. Book plies are not
   searched moves and need nothing from you — the §3.6 genuine-best
   rule applies to every position you are actually asked to search.
   The match seed reproducibly selects the line (same seed + same build
   = same match); your per-search determinism is unchanged. Matches
   from a custom FEN skip the book. (If you test your engine directly
   from the start position, expect the same game every time — the
   variation happens in the runner, before your search.)
11. **Both variants are mandatory**: every engine ships as a
    multi-core version (id `<engine-id>`, `multicore: true`) **and** a
    single-core twin (id `<engine-id>sc`, `multicore: false`). The
    multi-core variant parallelizes the search across the machine's
    CPU cores (unless there is nothing to parallelize: no legal moves,
    one legal move, depth 0). The single-core twin performs the same
    search and evaluation sequentially on the calling thread, polling
    `ctx.tick()` throughout; it is otherwise held to the same contract:
    deadline, cancellation, reporting and fairness rules below apply
    unchanged (node total is its own counter written to `ctx.nodes` /
    `SearchOutput.nodes`, progress callback from the search thread once
    per completed depth). For the same board, `max_depth` and `seed`
    the two variants must return the same top move, scores and PVs at
    every completed depth — only the worker parallelism (and therefore
    speed and node totals) differs.
    - Worker count: `std::thread::available_parallelism()`, capped by
      the number of root moves (and by a sane hard cap of your choice);
      with one available core the search must still work — and return
      identical results — single-threaded. Never spawn more workers
      than root moves.
    - Deterministic merge: every root move's score must be exact and
      independent of which worker computed it or when it finished
      (e.g. full-window root scores per move, fresh per-worker
      heuristics, deterministic tie-breaking such as UCI order). The
      merged ranking, top move, scores and PVs must be identical for
      any worker count (§3.6). Time-based aborts are the only allowed
      source of cross-machine variation.
    - Deadline & cancellation: every worker polls the same deadline /
      cancel pair (`ctx.deadline` + `ctx.cancel`, or `ctx.tick()`
      equivalents on shared atomics) at least as often as a
      single-threaded search would. The §3.5 promptness bounds apply
      to the whole parallel search, threads included.
    - Lifecycle: workers are scoped and joined before `search()`
      returns (`std::thread::scope` or equivalent) — no detached
      threads may outlive the call or touch shared state after it.
      No mutable state survives the call (§1); per-worker state
      (history tables, killers, …) is created and dropped inside it.
    - Reporting: node counts are summed over all workers into
      `SearchOutput.nodes` / `ctx.nodes`; the progress callback is
      invoked only by the coordinator, once per completed depth,
      with non-decreasing depths and the top candidates of the merged
      ranking (§3.8).
    - Fairness: matches give every engine the identical budget
      (depth or milliseconds) — how many cores your engine spends it
      on is your own resource choice, like its raw speed. It is
      measured by `--diag`, never compensated by the runner.

## 4. Conformance positions (must pass)

Both delivered modules must include `#[cfg(test)]` tests covering at
least (the twin's tests may duplicate the same conformance table):

| Position (FEN) | Requirement |
|---|---|
| `6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1` | best move `e1e8`, score `Mate(1)` |
| `4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1` | best move `d1d5` (free queen captures it) |
| `8/P7/8/8/8/8/k6K/8 w - - 0 1` | best move `a7a8q` (promote to queen) |
| `3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1` | **Black to move**: best move `d8d4` (free queen), score clearly for Black |
| `4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1` | **Black to move**: best move `e8e1`, score `Mate(-1)` |
| `3q2k1/4R3/5PP1/8/8/8/8/4R1K1 w - - 0 1` | mate in 2 (1.Re8+ Qxe8 2.Re8#): best move `e7e8`, score `Mate(2)` — separates moves from plies: a ply count reports `Mate(3)` |
| `k7/8/1Q6/8/8/8/8/K7 b - - 0 1` | stalemate: `ranked` empty |
| start position, `time_ms = 50`, depth 4 | returns completed depth ≥ 1, never panics |
| start position, `time_ms = 1` | returns within 2 s with `Some` complete legal ranking (depth 0 static is fine; `None` only if cancelled) |
| any position above | every returned `ranked` move is legal; PVs start with their move |

(These are behavioral tests only — they constrain *what* your engine
must find, never *how*.)

## 5. Strength & speed expectations

- **Careful positional evaluation is fundamental**: an evaluation
  that only counts material does not conform, however deep or fast
  the search is. The author is expected to study the state of the art
  on the internet before writing the evaluation: the spec
  intentionally lists no techniques or terms — researching which
  modern positional evaluation methods exist, judging which ones fit
  this engine and implementing them correctly is the core of the
  work. The same standard applies to both variants (`multicore`
  and `sc`). Material-only play, ignoring developed positional
  knowledge, is a rejection reason.
- **Two versions (single-core + multi-core)**: per §3.11 every engine
  is delivered as both variants. The multi-core search must use the
  machine's available cores (deterministic parallel root split or
  equivalent); its single-core twin (`sc`, `multicore: false`) runs the
  same search sequentially. Expect `--diag` to compare both against
  the other engines on the same hardware — a multi-core engine that
  runs single-threaded, or a missing single-core twin, does not
  conform even if every §4 position passes.
- Depth 3 from the start position should complete in well under 2 s
  on a modern laptop core; budget-capped searches must still return
  their last completed depth (see §3.5).
- No strength target is mandated beyond §4 — but note `Mate`/free-piece
  blindness usually means a missing capture-extension (quiescence or
  equivalent): horizon effects are the classic failure this spec's
  tests are designed to expose. How you solve it is your design.

## 6. Delivery & registration (integrator steps, not yours)

**Landing is the integrator's job, never the author's** (owner
decision 2026-12-30: AI authors do not integrate). An authoring
session never integrates: no registration, no edits to the registry /
module lists / `l10n.rs` / `TODO.md` / `CHANGELOG.md` / any other
project document, and no branch, worktree or merge to land its own
engine. It delivers exactly the two engine files plus its report.
The integrator — in a separate session — lands deliveries in the main
checkout, one engine at a time, in sequence: registration,
verification and record-keeping (the steps below). Multiple authors
working in parallel therefore produce deliveries that are queued for
the integrator — never concurrent integration.

After you deliver both files (`src/engines/multicore/<engine-id>.rs`
and `src/engines/singlecore/<engine-id>sc.rs`) and report, the
integrator:

1. **Prep (before handing this spec to the author)**: fill in the
   template values (`<engine-id>`, `<Author>`, `<Name>`, file names)
   and add the `engine.<engine-id>.desc` and
   `engine.<engine-id>sc.desc` rows to `src/l10n.rs` (all five
   languages each). **Landing (after delivery)**: check that the
   delivered names and file names are derived from the writing AI's
   model name (header rule), add the two desc rows only if the prep
   step had not already added them, and register both ids
   (`"<engine-id>"`, `"<engine-id>sc"`) in the registry — including
   the module lists `src/engines/multicore/mod.rs` and
   `src/engines/singlecore/mod.rs` plus `src/engines/mod.rs`
   (`all_engines()` + `create_engine()` arms).
2. Runs the project conformance loop (it automatically covers every
   registered engine, both variants included: mate-in-1, free queen,
   legality, tiny-deadline complete fallback), `--selfcheck`, and `--diag` (per-engine
   depth-3 bench showing both your variants next to the others).
3. Records the delivery in `TODO.md`/`CHANGELOG.md` with your engine
   version from `info()`.

Do not integrate or register in any way from your authoring session:
no registry edits, no module-list edits, no `l10n.rs`, `TODO.md`,
`CHANGELOG.md`, `README.md`, `PLAN.md` or `AGENTS.md` changes, and no
landing branch/worktree/merge for your engine. Do not edit `mod.rs`,
`app.rs`, `main.rs`, `l10n.rs`, `settings.rs` or any other file in
your session — the session ends with the delivery of the two engine
files plus your report. If the contract in §2 seems to force you to
look at a forbidden file, stop and report the ambiguity instead of
opening it.

## 7. Suggested session prompt (after filling in the three values)

```text
Read ENGINE_SPEC.md in this repository and implement ONLY the two
deliverable files, src/engines/multicore/<engine-id>.rs (multi-core)
and src/engines/singlecore/<engine-id>sc.rs (single-core twin), from
scratch — every engine has both versions. Hard isolation
rule: do not open any other engine module in src/engines/, do not
read the search / evaluation implementation in src/engine.rs
(AlphaBetaEngine, negamax, quiescence, evaluate, PST tables,
EngineConfig) or PLAN.md sections 5.3-5.5/5.9, and do not use git
history to recover any of that code. Allowed: ENGINE_SPEC.md itself
and the public API of src/board.rs (§2.3 of the spec). Include the
§4 conformance tests inside both files. Edit no other file:
registration/integration is not the author's job in any form —
landing happens afterwards, by the integrator (§6).
Before designing the evaluation, research modern chess-engine
evaluation techniques on the web (the spec deliberately lists none):
this is required, §5. When done, run `cargo test --release` filtered
to your module's tests only if that does not require opening
forbidden files, and report: your design in 5 lines, what evaluation
techniques you found on the web and how you implemented and tested
each one, the tests you ran, and any assumption you made where the
spec was ambiguous.
```
