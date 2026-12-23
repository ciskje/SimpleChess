//! Qwen4 chess engine — an original implementation written from scratch
//! for SimpleChess, from `ENGINE_SPEC.md` (repo root).
//!
//! Design in five lines:
//! 1. Iterative deepening `1..=max_depth`; every root move is searched with
//!    a full alpha-beta window so each candidate carries an exact score.
//! 2. Negamax with fail-soft bounds; a capture-only quiescence with
//!    stand-pat (plus check evasions) at depth 0 kills horizon effects.
//! 3. Static evaluation: material (`PieceKind::material_value`) plus own
//!    piece-square tables, bishop pair, and a king-table endgame switch.
//! 4. Mate scores are `±(MATE - ply-from-root)`, so faster mates win and
//!    slower losses are preferred; they convert to the public `Score`
//!    (mate distance → `Score::Mate(n)` moves) at the output boundary.
//! 5. Deterministic multi-core (spec §3.11): the canonical root move list
//!    is split into balanced contiguous chunks over
//!    `min(cores, root moves, MAX_WORKERS)` scoped workers; every root
//!    move gets a full-window search, so scores, PVs, the stable merge and
//!    the aggregated node count are identical for any worker count. No
//!    randomness (the `seed` field is unused), no global state; every node
//!    polls the shared deadline/cancel atomics and unwinds promptly.
//!
//! Isolation note: written blind to the other engines and to the search /
//! evaluation internals of `engine.rs`. Only the public contract of
//! `board.rs` and `engine.rs` reproduced in ENGINE_SPEC.md §2 is used.
//!
//! Spec ambiguities resolved (see also the delivery report):
//! - §3.4 vs §3.5 on abort: when the deadline hits mid-iteration and at
//!   least one depth completed, the last completed ranking is returned as
//!   `Some`; if nothing completed (including an already-past deadline),
//!   a complete deterministic depth-0 static ranking is returned. `None`
//!   is returned only when `ctx.cancel` is set.
//!   In the parallel search an abort reported by *any* worker discards the
//!   whole iteration (§3.4: return the last *completed* depth).
//! - A single legal move skips the search (§3.4) and is reported at
//!   depth 0 with a static-evaluation score — unless it delivers mate,
//!   in which case it is reported as `Score::Mate(±1)`.
//! - `max_depth == 0` still ranks every legal move (static evaluation
//!   only, depth 0) so the engine never returns `None` without an abort
//!   (§3.9 makes that an engine fault).
//! - §3.11 worker polling: workers check the `(ctx.deadline, ctx.cancel)`
//!   pair on shared atomics at every visited node — the spec-sanctioned
//!   equivalent of `ctx.tick()`; the coordinating thread additionally
//!   polls `ctx.tick()` once per depth iteration. A worker panic
//!   propagates to the caller (§3.9 engine fault), never swallowed.
//! - Version 0.2.0: multi-core is a behaviour change under time budgets
//!   (the same milliseconds now buy a deeper search), hence a minor bump
//!   per the AGENTS.md engine-version rule; results at equal depth are
//!   unchanged from 0.1.x.

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
// `SearchPurpose` is deliberately not imported: the purpose is ignored on
// purpose (§3.7) and an unused import would break the 0-warning build.

/// Base magnitude of internal mate scores. The ply distance from the root
/// is encoded as `MATE - ply`, so a mate found sooner scores higher.
const MATE: i32 = 100_000;
/// |score| >= this is a mate score, not a material count.
const MATE_THRESHOLD: i32 = 90_000;
/// Search window bound (never reached by real scores; negation-safe).
const INF: i32 = 1_000_000;
/// Safety cap on quiescence plies: capture chains and check evasions are
/// bounded, so pathological positions cannot spin forever.
const QSEARCH_MAX_PLY: u32 = 32;
/// Bonus for holding both bishops.
const BISHOP_PAIR: i32 = 30;
/// Non-king material (both sides) at or below this counts as an endgame,
/// where the king wants the centre instead of shelter.
const ENDGAME_MATERIAL: i32 = 2_500;
/// Hard cap on search workers (§3.11: "a sane hard cap of your choice").
/// 16 keeps large machines well utilized while bounding thread churn per
/// depth iteration; the effective count is also capped by the root move
/// count and by the machine's available parallelism (§3.11).
const MAX_WORKERS: usize = 16;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "qwen4",
        name: "Qwen4",
        author: "Qwen4",
        version: "0.2.1",
        description_key: "engine.qwen4.desc",
        multicore: true,
    }
}

/// Immutable configuration only — the engine keeps no state across
/// `search()` calls (a fresh instance is created per game anyway).
pub struct Qwen4Engine {
    /// Requested worker count: the machine's available parallelism in
    /// `create()` (tests force other values). The effective count per
    /// search is `worker_count(self.max_workers, root_moves)`.
    max_workers: usize,
}

pub fn create() -> Qwen4Engine {
    Qwen4Engine {
        max_workers: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
    }
}

impl ChessEngine for Qwen4Engine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }
        // `req.purpose` and `req.seed` are intentionally unused: every
        // caller gets the same honest ranking (§3.6/§3.7), and the search
        // is deterministic without randomness.
        let root_moves = board.legal_moves();
        if root_moves.is_empty() {
            // Mate / stalemate / drawn terminal: empty ranking, depth 0.
            return Some(SearchOutput {
                depth: 0,
                nodes: 0,
                ranked: Vec::new(),
            });
        }

        if root_moves.len() == 1 {
            // A single legal move needs no search (§3.4). Score it with a
            // static evaluation of the position it leads to; depth 0.
            // Exception (delivery review): if the only move delivers mate,
            // report it as mate instead of a material count.
            let m = &root_moves[0];
            let mut child = board.clone();
            let played = child.play_trusted(m);
            debug_assert!(played, "legal move must play");
            if !played {
                // `m` came from `legal_moves()`: failure means a broken
                // board implementation. Never ignore it in release (the
                // debug_assert arguments are compiled out there) — with no
                // move actually played there is no honest ranking, so
                // degrade to "no output" (broken-board invariant, not a deadline abort).
                return None;
            }
            let scored = if child.is_checkmate() {
                // Mate delivered at ply 1, encoded the way the search does.
                to_public_score(MATE - 1, board.turn())
            } else {
                Score::Cp(evaluate(&child))
            };
            return Some(SearchOutput {
                depth: 0,
                nodes: 0,
                ranked: vec![Candidate {
                    rank: 1,
                    score: scored,
                    depth: 0,
                    move_uci: m.uci.clone(),
                    pv: vec![m.uci.clone()],
                }],
            });
        }

        if req.max_depth == 0 {
            // No search requested: rank every move by static evaluation
            // so the output contract still holds (never `None` unaborted).
            let Some(ranked) = static_ranking(board, &root_moves) else {
                return None;
            };
            return Some(SearchOutput {
                depth: 0,
                nodes: 0,
                ranked,
            });
        }

        // Iterative deepening. `prev_order` carries the previous iteration's
        // ranking to the front of the next root move list (best-first PV).
        // `poll` is the shared abort state handed to every worker (§3.11):
        // the same deadline/cancel pair `ctx.tick()` watches, checked on
        // shared atomics at every node.
        let poll = AbortPoll {
            deadline: ctx.deadline,
            cancel: ctx.cancel,
        };
        let mut total_nodes: u64 = 0;
        let mut prev_order: Vec<String> = Vec::new();
        let mut last_completed: Option<(u32, Vec<Candidate>)> = None;

        for depth in 1..=req.max_depth {
            // Coordinator-level abort poll (§3.5); the workers carry the
            // per-node polling while they search.
            if ctx.tick() {
                break;
            }
            let mut moves = root_moves.clone();
            order_root_moves(&mut moves, &prev_order);

            // Deterministic parallel split (§3.11): balanced contiguous
            // chunks of the canonical move list, one worker per chunk —
            // or inline on this thread when there is only one worker (a
            // single-core machine must still search, single-threaded, with
            // identical results).
            let workers = worker_count(self.max_workers, moves.len());
            let chunks = split_chunks(&moves, workers);
            let mut outcomes: Vec<ChunkOutcome> = Vec::with_capacity(workers);
            if workers == 1 {
                outcomes.push(search_chunk(board, chunks[0], depth, &poll));
            } else {
                // `poll_ref` is a shared reference (Copy), so each scoped
                // closure captures its own copy instead of moving `poll`.
                let poll_ref = &poll;
                std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(workers);
                    for &chunk in &chunks {
                        handles.push(scope.spawn(move || {
                            search_chunk(board, chunk, depth, poll_ref)
                        }));
                    }
                    for h in handles {
                        // A panicked worker is an engine fault (§3.9): the
                        // panic propagates to the caller, never swallowed.
                        outcomes.push(h.join().expect("qwen4 worker panicked"));
                    }
                });
            }
            total_nodes += outcomes.iter().map(|o| o.nodes).sum::<u64>();
            if outcomes.iter().any(|o| o.aborted) {
                // Mid-iteration abort (deadline or cancellation): the
                // iteration is incomplete, keep the last completed depth.
                break;
            }

            // Merge: chunks are contiguous slices of `moves` in order, so
            // the flattened results follow the canonical order. Every root
            // move was searched with a full window, so its score and PV are
            // exact and independent of which worker ran it (§3.11); the
            // stable rank sort then yields the identical ranking — and the
            // identical node sum — for any worker count (§3.6).
            let results: Vec<&(String, i32, Vec<String>)> = outcomes
                .iter()
                .flat_map(|o| o.results.iter())
                .collect();
            debug_assert_eq!(results.len(), moves.len());
            let mut iter_ranked: Vec<Candidate> = Vec::with_capacity(moves.len());
            for (m, (uci, score, child_pv)) in moves.iter().zip(results) {
                debug_assert_eq!(uci, &m.uci);
                let mut pv = Vec::with_capacity(child_pv.len() + 1);
                pv.push(m.uci.clone());
                pv.extend(child_pv.iter().cloned());
                iter_ranked.push(Candidate {
                    rank: 0,
                    score: to_public_score(*score, board.turn()),
                    depth,
                    move_uci: m.uci.clone(),
                    pv,
                });
            }

            // Depth completed: assign ranks, report progress (coordinator
            // only, §3.11), remember it.
            rank_candidates(&mut iter_ranked, board.turn());
            if let Some(progress) = ctx.progress {
                progress(depth, &iter_ranked, total_nodes);
            }
            prev_order = iter_ranked.iter().map(|c| c.move_uci.clone()).collect();
            last_completed = Some((depth, iter_ranked));
        }

        match last_completed {
            // Either every depth finished, or the deadline hit mid-iteration
            // and we fall back to the last completed one (§3.4/§3.5).
            Some((depth, ranked)) => {
                if ctx.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                Some(SearchOutput {
                    depth,
                    nodes: total_nodes,
                    ranked,
                })
            }
            // Aborted before any depth completed (e.g. a 1 ms budget):
            // return a complete deterministic static ranking on deadline;
            // cancellation still returns None.
            None => {
                if ctx.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                static_ranking(board, &root_moves).map(|ranked| SearchOutput {
                    depth: 0,
                    nodes: total_nodes,
                    ranked,
                })
            }
        }
    }
}

/// Shared abort state for one `search()` call (§3.11): every worker polls
/// the same deadline/cancel pair the coordinating thread's `ctx.tick()`
/// watches — on shared atomics, at every visited node, i.e. at least as
/// often as a single-threaded search would.
struct AbortPoll<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
}

impl AbortPoll<'_> {
    fn tick(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || Instant::now() >= self.deadline
    }
}

/// Mutable state of one worker chunk (or of the inline single-worker
/// search). Created inside the worker and dropped when the chunk ends —
/// nothing mutable survives the `search()` call (§3.11 lifecycle).
struct Searcher<'s, 'a> {
    poll: &'s AbortPoll<'a>,
    nodes: u64,
    aborted: bool,
}

impl<'s, 'a> Searcher<'s, 'a> {
    /// Poll the hard abort contract (§3.5/§3.11); remembers the first `true`.
    fn tick(&mut self) -> bool {
        if self.aborted {
            return true;
        }
        let stop = self.poll.tick();
        self.aborted = stop;
        stop
    }

    /// Negamax with fail-soft alpha-beta. Returns (score from the side-to-
    /// move perspective, principal variation as UCI strings). Mate scores
    /// are `±(MATE - ply)`; the PV is only valid when not aborted.
    fn negamax(
        &mut self,
        board: &Board,
        depth: u32,
        ply: u32,
        alpha: i32,
        beta: i32,
    ) -> (i32, Vec<String>) {
        if self.tick() {
            return (0, Vec::new());
        }
        self.nodes += 1;

        if depth == 0 {
            // Leaf: quiescence generates the move list itself (terminal
            // detection included) — one generation per node, not two.
            return (self.qsearch(board, ply, alpha, beta), Vec::new());
        }
        let moves = board.legal_moves();
        if moves.is_empty() {
            // No legal move: mated (side to move lost) or stalemate (draw).
            let score = if board.is_check() {
                -(MATE - ply as i32)
            } else {
                0
            };
            return (score, Vec::new());
        }

        let mut moves = moves;
        order_moves(&mut moves, board);
        let mut alpha = alpha;
        let mut best = i32::MIN + 1;
        let mut best_pv: Vec<String> = Vec::new();

        for m in &moves {
            let mut child = board.clone();
            let played = child.play_trusted(m);
            debug_assert!(played, "legal move must play");
            if !played {
                // Unreachable invariant (move came from `legal_moves()`);
                // abort-safe sentinel, exactly like the ctx-abort path.
                self.aborted = true;
                return (0, Vec::new());
            }
            let (score, mut pv) = self.negamax(&child, depth - 1, ply + 1, -beta, -alpha);
            if self.aborted {
                return (0, Vec::new());
            }
            let score = -score;
            pv.insert(0, m.uci.clone());
            if score > best {
                best = score;
                best_pv = pv;
            }
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta {
                break; // fail-soft cutoff
            }
        }
        (best, best_pv)
    }

    /// Capture-only quiescence with stand-pat; checks are answered with
    /// all legal evasions so a check at the horizon cannot be ignored.
    fn qsearch(&mut self, board: &Board, ply: u32, mut alpha: i32, beta: i32) -> i32 {
        if self.tick() {
            return 0;
        }
        self.nodes += 1;

        let moves = board.legal_moves();
        if moves.is_empty() {
            let score = if board.is_check() {
                -(MATE - ply as i32)
            } else {
                0
            };
            return score;
        }
        if ply >= QSEARCH_MAX_PLY {
            // Cap reached: return the static score instead of diving deeper.
            return self.stand_pat(board);
        }

        let in_check = board.is_check();
        let stand = if in_check {
            i32::MIN + 1 // standing pat is illegal in check
        } else {
            self.stand_pat(board)
        };
        if !in_check && stand >= beta {
            return stand;
        }
        let mut best = stand;
        if best > alpha {
            alpha = best;
        }

        let mut moves = moves;
        if !in_check {
            // Strictly captures: promotions are NOT extended here. They are
            // first-class moves of the main search (always available at the
            // root and at every depth >= 1 node), so the horizon never hides
            // them where it counts; extending them here would let a *deferred*
            // promotion outscore an immediate one on pure PST noise
            // (spec §4: the promotion position must rank the promotion first).
            moves.retain(|m| m.captured.is_some());
        }
        order_moves(&mut moves, board);

        for m in &moves {
            let mut child = board.clone();
            let played = child.play_trusted(m);
            debug_assert!(played, "legal move must play");
            if !played {
                // Unreachable invariant (move came from `legal_moves()`);
                // abort-safe sentinel, exactly like the ctx-abort path.
                self.aborted = true;
                return 0;
            }
            let score = -self.qsearch(&child, ply + 1, -beta, -alpha);
            if self.aborted {
                return 0;
            }
            if score > best {
                best = score;
            }
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta {
                break;
            }
        }
        best
    }

    /// Static evaluation from the side-to-move perspective (quiescence
    /// stand-pat baseline).
    fn stand_pat(&self, board: &Board) -> i32 {
        let white = evaluate(board);
        if board.turn() == Color::White {
            white
        } else {
            -white
        }
    }
}

// ---------------------------------------------------------------------------
// Parallel root search (§3.11): deterministic chunk split, per-worker state,
// merged ranking. Written from the spec only — the merge invariant is that
// every root move carries a full-window exact score, so the outcome cannot
// depend on which worker computed it or when it finished.
// ---------------------------------------------------------------------------

/// Result of one worker chunk: per-move outcomes in chunk order
/// (root move UCI, root-side score, child PV), the worker's node count,
/// and whether it aborted.
struct ChunkOutcome {
    results: Vec<(String, i32, Vec<String>)>,
    nodes: u64,
    aborted: bool,
}

/// Search one contiguous chunk of root moves at `depth`. Every move gets
/// a full alpha-beta window, so its score and PV are exact and independent
/// of the chunking or of the worker that runs it.
fn search_chunk(
    board: &Board,
    moves: &[Move],
    depth: u32,
    poll: &AbortPoll<'_>,
) -> ChunkOutcome {
    let mut s = Searcher {
        poll,
        nodes: 0,
        aborted: false,
    };
    let mut results = Vec::with_capacity(moves.len());
    for m in moves {
        let mut child = board.clone();
        let played = child.play_trusted(m);
        debug_assert!(played, "legal move must play");
        if !played {
            // Unreachable invariant (move came from `legal_moves()`);
            // abort-safe sentinel, exactly like the deadline-abort path.
            s.aborted = true;
            break;
        }
        // negamax returns the score from the *child's* perspective, so
        // negate it to get the root side's view of the move.
        let (child_score, child_pv) = s.negamax(&child, depth - 1, 1, -INF, INF);
        if s.aborted {
            break;
        }
        results.push((m.uci.clone(), -child_score, child_pv));
    }
    ChunkOutcome {
        results,
        nodes: s.nodes,
        aborted: s.aborted,
    }
}

/// Effective worker count (§3.11): the requested cores, never more than
/// the root move count, never more than `MAX_WORKERS`; at least one while
/// there is work (a degenerate request still searches, single-threaded).
fn worker_count(requested: usize, root_moves: usize) -> usize {
    requested.max(1).min(root_moves).min(MAX_WORKERS)
}

/// Balanced contiguous split of the canonical root move list: the first
/// `rem` chunks carry one extra move, so every worker gets at least one.
/// Deterministic — the same input always yields the same split, and the
/// split cannot influence scores (full windows per root move).
fn split_chunks<'a>(moves: &'a [Move], workers: usize) -> Vec<&'a [Move]> {
    debug_assert!(workers >= 1 && workers <= moves.len());
    let base = moves.len() / workers;
    let rem = moves.len() % workers;
    let mut chunks = Vec::with_capacity(workers);
    let mut start = 0;
    for i in 0..workers {
        let len = base + usize::from(i < rem);
        chunks.push(&moves[start..start + len]);
        start += len;
    }
    chunks
}

// ---------------------------------------------------------------------------
// Static evaluation (own tables, written from scratch for this engine).
// ---------------------------------------------------------------------------

/// Table index helper: row 0 = rank 1 ... row 7 = rank 8 (White's view).
fn table_index(sq: Square) -> usize {
    (sq.rank() * 8 + sq.file()) as usize
}

/// Mirror a White-perspective table index for a Black piece (rank flip).
fn mirror_index(idx: usize) -> usize {
    (7 - (idx / 8)) * 8 + idx % 8
}

/// Static evaluation in centipawns, White's perspective.
fn evaluate(board: &Board) -> i32 {
    let mut score = 0i32;
    let mut non_king_material = 0i32;
    let mut white_king: Option<Square> = None;
    let mut black_king: Option<Square> = None;
    let mut white_bishops = 0u8;
    let mut black_bishops = 0u8;

    for (sq, color, kind) in board.pieces_iter() {
        if kind == PieceKind::King {
            if color == Color::White {
                white_king = Some(sq);
            } else {
                black_king = Some(sq);
            }
            continue;
        }
        non_king_material += kind.material_value();
        // Tables are written from White's perspective (row 0 = rank 1), so
        // Black pieces look up the rank-mirrored square (integrator review:
        // without this, a black pawn on e7 collected the e2 "about to
        // promote"-style values and startpos evaluated to ~-390 cp).
        let idx = if color == Color::Black {
            mirror_index(table_index(sq))
        } else {
            table_index(sq)
        };
        let bonus = match kind {
            PieceKind::Pawn => PAWN_TABLE[idx],
            PieceKind::Knight => KNIGHT_TABLE[idx],
            PieceKind::Bishop => {
                if color == Color::White {
                    white_bishops += 1;
                } else {
                    black_bishops += 1;
                }
                BISHOP_TABLE[idx]
            }
            PieceKind::Rook => ROOK_TABLE[idx],
            PieceKind::Queen => QUEEN_TABLE[idx],
            PieceKind::King => 0,
        };
        if color == Color::White {
            score += kind.material_value() + bonus;
        } else {
            score -= kind.material_value() + bonus;
        }
    }

    if white_bishops >= 2 {
        score += BISHOP_PAIR;
    }
    if black_bishops >= 2 {
        score -= BISHOP_PAIR;
    }

    // Kings: shelter in the middlegame, centralise in the endgame.
    let endgame = non_king_material <= ENDGAME_MATERIAL;
    if let Some(sq) = white_king {
        let idx = table_index(sq);
        score += if endgame {
            KING_END_TABLE[idx]
        } else {
            KING_MIDDLE_TABLE[idx]
        };
    }
    if let Some(sq) = black_king {
        let idx = mirror_index(table_index(sq));
        score -= if endgame {
            KING_END_TABLE[idx]
        } else {
            KING_MIDDLE_TABLE[idx]
        };
    }
    score
}

// Piece-square tables, White's perspective: row 0 = rank 1 ... row 7 = rank 8.
// Black pieces mirror the row index (see `mirror_index`).

const PAWN_TABLE: [i32; 64] = [
    // rank 1
      0,  0,  0,  0,  0,  0,  0,  0,
    // rank 2
      5, 10, 10,-20,-20, 10, 10,  5,
    // rank 3
      5, -5,-10,  0,  0,-10, -5,  5,
    // rank 4
      0,  0,  0, 20, 20,  0,  0,  0,
    // rank 5
      5,  5, 10, 25, 25, 10,  5,  5,
    // rank 6
     10, 10, 20, 30, 30, 20, 10, 10,
    // rank 7
     50, 50, 50, 50, 50, 50, 50, 50,
    // rank 8
      0,  0,  0,  0,  0,  0,  0,  0,
];

const KNIGHT_TABLE: [i32; 64] = [
    // rank 1
    -50,-40,-30,-30,-30,-30,-40,-50,
    // rank 2
    -40,-20,  0,  5,  5,  0,-20,-40,
    // rank 3
    -30,  5, 10, 15, 15, 10,  5,-30,
    // rank 4
    -30,  0, 15, 20, 20, 15,  0,-30,
    // rank 5
    -30,  5, 15, 20, 20, 15,  5,-30,
    // rank 6
    -30,  0, 10, 15, 15, 10,  5,-30,
    // rank 7
    -40,-20,  0,  0,  0,  0,-20,-40,
    // rank 8
    -50,-40,-30,-30,-30,-30,-40,-50,
];

const BISHOP_TABLE: [i32; 64] = [
    // rank 1
    -20,-10,-10,-10,-10,-10,-10,-20,
    // rank 2
    -10,  0,  0,  0,  0,  0,  0,-10,
    // rank 3
    -10,  0,  5, 10, 10,  5,  0,-10,
    // rank 4
    -10,  5,  5, 10, 10,  5,  5,-10,
    // rank 5
    -10,  5, 10, 10, 10, 10,  5,-10,
    // rank 6
    -10,  0, 10, 10, 10, 10,  0,-10,
    // rank 7
    -10,  5,  0,  0,  0,  0,  5,-10,
    // rank 8
    -20,-10,-10,-10,-10,-10,-10,-20,
];

const ROOK_TABLE: [i32; 64] = [
    // rank 1
      0,  0,  0,  0,  0,  0,  0,  0,
    // rank 2
     -5,  0,  0,  0,  0,  0,  0, -5,
    // rank 3
     -5,  0,  0,  0,  0,  0,  0, -5,
    // rank 4
     -5,  0,  0,  0,  0,  0,  0, -5,
    // rank 5
     -5,  0,  0,  0,  0,  0,  0, -5,
    // rank 6
     -5,  0,  0,  0,  0,  0,  0, -5,
    // rank 7
      5, 10, 10, 10, 10, 10, 10,  5,
    // rank 8
      0,  0,  5, 10, 10,  5,  0,  0,
];

const QUEEN_TABLE: [i32; 64] = [
    // rank 1
    -20,-10,-10, -5, -5,-10,-10,-20,
    // rank 2
    -10,  0,  0,  0,  0,  0,  0,-10,
    // rank 3
    -10,  0,  5,  5,  5,  5,  0,-10,
    // rank 4
    -10,  0,  5,  5,  5,  5,  0,-10,
    // rank 5
    -10,  0,  5,  5,  5,  5,  0,-10,
    // rank 6
    -10,  0,  5,  5,  5,  5,  0,-10,
    // rank 7
    -10,  0,  0,  0,  0,  0,  0,-10,
    // rank 8
    -20,-10,-10, -5, -5,-10,-10,-20,
];

/// King shelter (middlegame): corners and back rank are best.
const KING_MIDDLE_TABLE: [i32; 64] = [
    // rank 1
     20, 30, 10,  0,  0, 10, 30, 20,
    // rank 2
     20, 20,  0,  0,  0,  0, 20, 20,
    // rank 3
    -10,-20,-20,-20,-20,-20,-20,-10,
    // rank 4
    -20,-30,-30,-40,-40,-30,-30,-20,
    // rank 5
    -30,-40,-40,-50,-50,-40,-40,-30,
    // rank 6
    -30,-40,-40,-50,-50,-40,-40,-30,
    // rank 7
    -40,-50,-50,-60,-60,-50,-50,-40,
    // rank 8
    -50,-60,-60,-70,-70,-60,-60,-50,
];

/// King centralisation (endgame): the king becomes a fighting piece.
const KING_END_TABLE: [i32; 64] = [
    // rank 1
    -50,-40,-30,-20,-20,-30,-40,-50,
    // rank 2
    -30,-20,-10,  0,  0,-10,-20,-30,
    // rank 3
    -30,-10, 20, 30, 30, 20,-10,-30,
    // rank 4
    -30,-10, 30, 40, 40, 30,-10,-30,
    // rank 5
    -30,-10, 30, 40, 40, 30,-10,-30,
    // rank 6
    -30,-10, 20, 30, 30, 20,-10,-30,
    // rank 7
    -30,-30,  0,  0,  0,  0,-30,-30,
    // rank 8
    -50,-30,-30,-30,-30,-30,-30,-50,
];

// ---------------------------------------------------------------------------
// Move ordering (deterministic: MVV-LVA, stable within equal keys).
// ---------------------------------------------------------------------------

/// Ordering key: captures and promotions first, richer victims before
/// cheaper ones, cheaper attackers before pricier ones (MVV-LVA).
fn order_key(m: &Move, board: &Board) -> i32 {
    match (m.captured, m.promotion) {
        (Some(victim), _) => {
            let attacker = board
                .piece_at(m.from)
                .map_or(0, |(_, k)| k.material_value());
            10_000 + victim.material_value() - attacker / 100
        }
        (None, Some(promo)) => 9_000 + promo.material_value(),
        _ => 0,
    }
}

fn order_moves(moves: &mut [Move], board: &Board) {
    moves.sort_by(|a, b| order_key(b, board).cmp(&order_key(a, board)));
}

/// Root ordering: the previous iteration's ranking first (PV move on top),
/// everything else keeps its board-generation order. Stable + deterministic.
fn order_root_moves(moves: &mut [Move], prev_order: &[String]) {
    if prev_order.is_empty() {
        return;
    }
    moves.sort_by(|a, b| {
        let ia = prev_order.iter().position(|o| o == &a.uci).unwrap_or(usize::MAX);
        let ib = prev_order.iter().position(|o| o == &b.uci).unwrap_or(usize::MAX);
        ia.cmp(&ib)
    });
}

// ---------------------------------------------------------------------------
// Output shaping.
// ---------------------------------------------------------------------------

/// Convert an internal side-to-move score (mate encoded as `±(MATE - ply)`)
/// to the public White-perspective `Score`. Mate distance in plies becomes
/// a mate distance in moves: White mates on plies 1, 3, 5... (moves 1, 2,
/// 3), Black on plies 2, 4, 6...
fn to_public_score(internal: i32, stm: Color) -> Score {
    let white = if stm == Color::White { internal } else { -internal };
    if white.abs() >= MATE_THRESHOLD {
        let ply = MATE - white.abs();
        let moves = ((ply + 1) / 2).max(1);
        if white > 0 {
            Score::Mate(moves)
        } else {
            Score::Mate(-moves)
        }
    } else {
        Score::Cp(white)
    }
}

/// Assign ranks 1..=n best-first **for the side to move** and keep the
/// search order for equal scores (stable sort → deterministic). Candidate
/// scores stay White-perspective (public contract §5.6); only the order
/// follows the mover. Sorting by White value alone made Black rank
/// White's best move first — i.e. play its own worst move.
fn rank_candidates(ranked: &mut [Candidate], stm: Color) {
    let value = |c: &Candidate| {
        let v = c.score.white_value();
        if stm == Color::Black {
            -v
        } else {
            v
        }
    };
    ranked.sort_by(|a, b| value(b).cmp(&value(a)));
    for (i, c) in ranked.iter_mut().enumerate() {
        c.rank = i as u32 + 1;
    }
}

/// Complete deterministic depth-0 static ranking of every legal root move,
/// used when a deadline abort happens before any depth completes.
fn static_ranking(board: &Board, root_moves: &[Move]) -> Option<Vec<Candidate>> {
    let mut ranked: Vec<Candidate> = Vec::with_capacity(root_moves.len());
    for m in root_moves {
        let mut child = board.clone();
        let played = child.play_trusted(m);
        debug_assert!(played, "legal move must play");
        if !played {
            return None;
        }
        ranked.push(Candidate {
            rank: 0,
            score: Score::Cp(evaluate(&child)),
            depth: 0,
            move_uci: m.uci.clone(),
            pv: vec![m.uci.clone()],
        });
    }
    rank_candidates(&mut ranked, board.turn());
    Some(ranked)
}

// ---------------------------------------------------------------------------
// Conformance tests (ENGINE_SPEC.md §4).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    fn run(fen: &str, max_depth: u32, time_ms: u64) -> Option<SearchOutput> {
        let board = Board::from_fen(fen).expect("test FEN must be valid");
        run_on(&board, max_depth, time_ms)
    }

    fn run_on(board: &Board, max_depth: u32, time_ms: u64) -> Option<SearchOutput> {
        let req = SearchRequest {
            engine_id: "qwen4",
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 7,
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut ctx = SearchContext::new(
            Instant::now() + Duration::from_millis(time_ms.max(1)),
            &cancel,
        );
        create().search(board, &req, &mut ctx)
    }

    #[test]
    fn engine_info_is_coherent() {
        let i = info();
        assert_eq!(i.id, "qwen4");
        assert_eq!(i.name, "Qwen4");
        assert_eq!(i.author, "Qwen4");
        assert_eq!(i.description_key, "engine.qwen4.desc");
        assert!(!i.version.is_empty());
    }

    /// §3/§4 invariants: complete, legal, uniquely ranked, best-first, with
    /// PVs that start with their move and stay inside the legal tree.
    fn assert_ranking_valid(board: &Board, out: &SearchOutput) {
        let legal: Vec<String> = board.legal_moves().into_iter().map(|m| m.uci).collect();
        assert!(
            !out.ranked.is_empty(),
            "legal moves exist, ranking must not be empty"
        );
        let mut seen = HashSet::new();
        for (i, c) in out.ranked.iter().enumerate() {
            assert_eq!(c.rank as usize, i + 1, "ranks must be 1..=n in order");
            assert!(legal.contains(&c.move_uci), "{} is not legal", c.move_uci);
            assert!(seen.insert(c.move_uci.clone()), "duplicate move {}", c.move_uci);
            assert_eq!(
                c.pv.first().map(String::as_str),
                Some(c.move_uci.as_str()),
                "PV of {} must start with its move",
                c.move_uci
            );
            let mut b = board.clone();
            for u in &c.pv {
                assert!(
                    b.play_uci(u).is_ok(),
                    "PV of {} left the legal tree at {u}",
                    c.move_uci
                );
            }
        }
        assert_eq!(
            out.ranked.len(),
            legal.len(),
            "every legal move must be ranked exactly once"
        );
        // Best-first for the side to move (scores stay White-perspective).
        let stm = board.turn();
        for w in out.ranked.windows(2) {
            let value = |c: &Candidate| {
                let v = c.score.white_value();
                if stm == Color::Black {
                    -v
                } else {
                    v
                }
            };
            assert!(
                value(&w[0]) >= value(&w[1]),
                "ranking is not best-first for the side to move"
            );
        }
    }

    #[test]
    fn finds_mate_in_one() {
        let fen = "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let out = run(fen, 4, 5_000).expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert!(
            matches!(out.ranked[0].score, Score::Mate(1)),
            "expected Mate(1) for the back-rank mate"
        );
        assert!(out.depth >= 1);
        assert_ranking_valid(&board, &out);
    }

    #[test]
    fn black_finds_mate_in_one() {
        let fen = "4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let out = run(fen, 4, 5_000).expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "e8e1");
        assert!(
            matches!(out.ranked[0].score, Score::Mate(-1)),
            "expected Mate(-1) for Black's back-rank mate"
        );
        assert_ranking_valid(&board, &out);
    }

    #[test]
    fn captures_free_queen() {
        let fen = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let out = run(fen, 3, 5_000).expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "d1d5");
        // Rook for nothing after the capture: clearly ahead.
        assert!(out.ranked[0].score.white_value() >= 400);
        assert_ranking_valid(&board, &out);
    }

    #[test]
    fn black_ranks_its_own_best_move_first() {
        // Colour-swapped + rank-mirrored `captures_free_queen` with the turn
        // flipped: Black to move, Rd8 takes the hanging White queen on d4.
        // Regression: ranking by White-perspective value alone put White's
        // best move (Black's worst) at rank 1 whenever Black was to move.
        let fen = "3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let out = run(fen, 3, 5_000).expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "d8d4");
        assert!(
            out.ranked[0].score.white_value() <= -400,
            "winning the queen must rank first for Black"
        );
        assert_ranking_valid(&board, &out);
    }

    #[test]
    fn black_does_not_hang_queen_in_caro_kann() {
        let fen = "rnbqkbnr/pp2pppp/2p5/8/3PN3/8/PPP2PPP/R1BQKBNR b KQkq - 0 4";
        let board = Board::from_fen(fen).unwrap();
        let out = run(fen, 3, 5_000).expect("search must complete");
        assert_ne!(out.ranked[0].move_uci, "d8d4");
        assert_eq!(out.ranked[0].move_uci, "g8f6");
        assert!(
            out.ranked[0].score.white_value().abs() < 150,
            "rough equality, got {}",
            out.ranked[0].score.format()
        );
        assert_ranking_valid(&board, &out);
    }

    #[test]
    fn promotes_to_queen() {
        let out = run("8/P7/8/8/8/8/k6K/8 w - - 0 1", 2, 5_000)
            .expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
    }

    #[test]
    fn stalemate_returns_empty_ranking() {
        let out = run("k7/8/1Q6/8/8/8/8/K7 b - - 0 1", 4, 2_000)
            .expect("terminal position must return Some");
        assert!(out.ranked.is_empty());
        assert_eq!(out.depth, 0);
    }

    #[test]
    fn checkmate_terminal_returns_empty_ranking() {
        // Back-rank mate: Black Kg8 is checked by Re8, pawns f7/g7/h7 trap
        // it, f8/h8 are covered by the rook. No legal moves.
        let fen = "4R1k1/5ppp/8/8/8/8/8/6K1 b - - 0 1";
        let out = run(fen, 2, 2_000).expect("terminal position must return Some");
        assert!(out.ranked.is_empty());
        assert_eq!(out.depth, 0);
    }

    #[test]
    fn single_legal_move_is_returned_without_search() {
        // White king h8: only g8 is legal (g7/h7 are covered by the black
        // king on h6).
        let out = run("7K/8/7k/8/8/8/8/8 w - - 0 1", 3, 2_000)
            .expect("search must complete");
        assert_eq!(out.ranked.len(), 1);
        assert_eq!(out.ranked[0].move_uci, "h8g8");
        assert_eq!(out.ranked[0].pv, vec!["h8g8".to_string()]);
    }

    #[test]
    fn zero_depth_cap_still_ranks_every_move() {
        let fen = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let out = run(fen, 0, 2_000).expect("must not return None without abort");
        assert_eq!(out.depth, 0);
        assert_eq!(out.ranked.len(), board.legal_moves().len());
        assert_eq!(out.ranked[0].move_uci, "d1d5");
    }

    #[test]
    fn startpos_tiny_budget_completes_depth_one() {
        let out = run_on(&Board::startpos(), 4, 50)
            .expect("depth 1 must complete within a 50 ms budget");
        assert!(out.depth >= 1);
        assert_eq!(out.ranked.len(), 20);
    }

    #[test]
    fn tiny_deadline_never_hangs() {
        let started = Instant::now();
        let out = run_on(&Board::startpos(), 4, 1)
            .expect("deadline expiry must return a complete ranking, not None");
        assert!(
            crate::engine::validate_ranked(&Board::startpos(), &out.ranked).is_ok(),
            "tiny-deadline ranking must be complete and legal"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the engine ignored its deadline"
        );
    }

    /// Run with a forced worker count (test-only knob; `create()` uses the
    /// machine's available parallelism).
    fn run_with_workers(
        board: &Board,
        max_depth: u32,
        time_ms: u64,
        workers: usize,
    ) -> SearchOutput {
        let req = SearchRequest {
            engine_id: "qwen4",
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 7,
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut ctx = SearchContext::new(
            Instant::now() + Duration::from_millis(time_ms.max(1)),
            &cancel,
        );
        Qwen4Engine { max_workers: workers }
            .search(board, &req, &mut ctx)
            .expect("search must complete")
    }

    #[test]
    fn ranking_is_identical_for_any_worker_count() {
        // §3.6/§3.11: 1..N threads must give identical rankings at every
        // completed depth — same order, same scores, same PVs — and the
        // same aggregated node count. The budget is fixed generously so
        // no depth aborts (time-based aborts are the only permitted
        // cross-run variation, §3.11).
        let board = Board::startpos();
        let base = run_with_workers(&board, 3, 60_000, 1);
        assert_eq!(base.depth, 3);
        for workers in [2usize, 3, 5, 8, 16] {
            let other = run_with_workers(&board, 3, 60_000, workers);
            assert_eq!(
                base.depth, other.depth,
                "depth differs with {workers} workers"
            );
            assert_eq!(
                base.nodes, other.nodes,
                "node counts differ with {workers} workers"
            );
            assert_eq!(base.ranked.len(), other.ranked.len());
            for (x, y) in base.ranked.iter().zip(&other.ranked) {
                assert_eq!(x.rank, y.rank);
                assert_eq!(x.move_uci, y.move_uci);
                assert_eq!(x.score.white_value(), y.score.white_value());
                assert_eq!(x.pv, y.pv);
            }
        }
    }

    #[test]
    fn worker_count_is_capped_sensibly() {
        // §3.11: never more workers than root moves, never more than the
        // hard cap, never fewer than one while there is work.
        assert_eq!(worker_count(24, 20), 16); // hard cap binds first
        assert_eq!(worker_count(24, 5), 5); // root-move cap binds
        assert_eq!(worker_count(100, 3), 3);
        assert_eq!(worker_count(1, 20), 1); // single core: single-threaded
        assert_eq!(worker_count(0, 20), 1); // degenerate request still searches
    }

    #[test]
    fn capped_parallel_search_on_a_few_moves() {
        // White Kh8 with exactly three king moves; 16 workers requested,
        // so the effective count is capped to the root move count (3).
        // The ranking must stay complete and legal (§3.1/§3.9).
        let fen = "7K/8/3k4/8/8/8/8/8 w - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        assert_eq!(board.legal_moves().len(), 3);
        let out = run_with_workers(&board, 3, 5_000, 16);
        assert_eq!(out.ranked.len(), 3);
        assert_ranking_valid(&board, &out);
    }

    #[test]
    fn deterministic_same_input_same_output() {
        // Fixed budget large enough for every depth to complete, so the
        // outputs are directly comparable (§3.6).
        let board = Board::startpos();
        let a = run_on(&board, 3, 10_000).expect("must complete");
        let b = run_on(&board, 3, 10_000).expect("must complete");
        assert_eq!(a.depth, b.depth);
        assert_eq!(a.ranked.len(), b.ranked.len());
        for (x, y) in a.ranked.iter().zip(&b.ranked) {
            assert_eq!(x.move_uci, y.move_uci);
            assert_eq!(x.score.white_value(), y.score.white_value());
            assert_eq!(x.pv, y.pv);
        }
    }

    #[test]
    fn depth3_startpos_completes_quickly() {
        // §5: depth 3 from the start position, well under 2 s.
        let started = Instant::now();
        let out = run_on(&Board::startpos(), 3, 60_000).expect("must complete");
        assert_eq!(out.depth, 3);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "depth 3 took {:?}, too slow",
            started.elapsed()
        );
    }

    // -----------------------------------------------------------------------
    // Evaluation-symmetry regressions (delivery review): the PSTs are
    // White-perspective, so every Black piece must look up its mirrored
    // square. Before the fix only the king tables mirrored, and startpos
    // evaluated to ~-390 cp instead of 0.
    // -----------------------------------------------------------------------

    #[test]
    fn startpos_evaluates_to_zero() {
        // Startpos is symmetric under colour swap + rank mirror, so every
        // White term cancels its Black counterpart exactly.
        let ev = evaluate(&Board::startpos());
        assert_eq!(ev, 0, "startpos must evaluate to exactly 0 cp, got {ev}");
    }

    /// Colour-swap + rank-mirror a FEN (board part only; castling and
    /// en-passant reset to "-", which `evaluate` never reads).
    fn mirror_fen(fen: &str) -> String {
        let mut parts = fen.split(' ');
        let ranks: Vec<String> = parts
            .next()
            .unwrap()
            .split('/')
            .map(|rank| {
                rank.chars()
                    .map(|c| {
                        if c.is_ascii_uppercase() {
                            c.to_ascii_lowercase()
                        } else {
                            c.to_ascii_uppercase()
                        }
                    })
                    .collect()
            })
            .collect();
        let turn = parts.next().unwrap();
        // Rank mirror = reverse the rank order (FEN lists rank 8 first);
        // `mirror_index` is an involution, so the lookup mirrors back.
        let mut mirrored = ranks;
        mirrored.reverse();
        let other_turn = if turn == "w" { "b" } else { "w" };
        format!("{} {} - - 0 1", mirrored.join("/"), other_turn)
    }

    #[test]
    fn mirrored_position_evaluates_to_negation() {
        // eval(mirror(P)) == -eval(P): material, PSTs (mirrored lookups),
        // king tables and the bishop pair all flip sign together.
        for fen in [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1",
            "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1",
            "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b - - 0 1",
            "8/P7/8/8/8/8/k6K/8 w - - 0 1",
            "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1",
        ] {
            let board = Board::from_fen(fen).expect("test FEN must be valid");
            let mirrored_fen = mirror_fen(fen);
            let mirrored =
                Board::from_fen(&mirrored_fen).expect("mirrored FEN must be valid");
            assert_eq!(
                evaluate(&mirrored),
                -evaluate(&board),
                "eval must be antisymmetric under colour swap + rank mirror:\n\
                 original {fen}\nmirrored  {mirrored_fen}"
            );
        }
    }

    #[test]
    fn black_pawn_e7_mirrors_white_pawn_e2() {
        // Kings on h1/h8 are each other's mirror image, so their table
        // terms cancel; the pawn terms then isolate the PST lookup.
        let white = Board::from_fen("7k/8/8/8/8/8/4P3/7K w - - 0 1").unwrap();
        let black = Board::from_fen("7k/4p3/8/8/8/8/8/7K w - - 0 1").unwrap();
        let pawn = PieceKind::Pawn.material_value();
        // White pawn e2 contributes +material + T[e2]; the black pawn e7
        // must contribute -material - T[mirror(e7)] with T[mirror(e7)] == T[e2].
        assert_eq!(
            evaluate(&white) - pawn,
            -(evaluate(&black) + pawn),
            "black pawn on e7 must mirror the white pawn on e2"
        );
    }
}
