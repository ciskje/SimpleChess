// Qwen4 Basalt chess engine for SimpleChess.
//
// Design (see ENGINE_SPEC.md):
// - Search: iterative deepening + Principal Variation Search (PVS), a
//   fail-soft alpha-beta refinement. At every node the first (ordered)
//   move is searched with the full window; the remaining moves get a
//   null-window probe (alpha, alpha+1) and are re-searched with the full
//   window when they fail high inside it. Quiescence search (captures +
//   promotions, MVV-LVA ordered, stand-pat) extends every leaf so the
//   engine never misses a free capture or a mate at the horizon. While
//   the side to move is in check, quiescence searches ALL legal evasions
//   instead of standing pat (a checked side is forced to answer, so a
//   static score there is meaningless); a qply cap (MAX_QPLY) bounds
//   perpetual-check chains. Move
//   ordering: the transposition-table move first, then MVV-LVA captures,
//   promotions, two killer slots per ply, history heuristic.
// - Draw recognition: negamax and quiescence return 0 at any node whose
//   position is a terminal draw (insufficient material or the fifty-move
//   rule); checkmate and stalemate come from the empty-move-list test.
// - Parallelism (multi-core variant): deterministic split of the root
//   moves. Every root move is searched with its own full window and a
//   read-only snapshot of the shared heuristics (killers/history seeded
//   from the completed iterations), so each root move's score and PV are
//   exact and independent of which worker computes it or when it
//   finishes. The local updates of each root move are merged back into
//   the shared state in base UCI order after the iteration, keeping the
//   merged state worker-count independent. Merging is a total order
//   (score desc, UCI asc), therefore identical for any worker count;
//   the single-core twin reproduces the
//   same results. Workers are scoped and joined before search() returns.
// - Evaluation: tapered hand-crafted evaluation (the pre-NNUE
//   Stockfish / PeSTO / Michniewski family), computed from
//   `Board::pieces_iter` (allocation-free):
//     * material + tapered positional terms (pawn advancement, center
//       control, king placement), interpolated middlegame/endgame by
//       game phase (non-pawn material, clamped at 24, PeSTO scheme);
//     * pawn structure: passed pawns (bonus growing with rank, much
//       larger in the endgame), isolated and doubled pawns;
//     * king safety (middlegame only): pawn shield and open/semi-open
//       files around the king;
//     * bishop pair, rooks on open/semi-open files and on the 7th rank;
//     * a small tempo bonus.
//
// Assumptions recorded where ENGINE_SPEC.md is ambiguous:
// - `req.max_depth` caps the iterative deepening; the effective depth is
//   also capped at 64 for recursion safety. The deadline stops the
//   search far earlier in practice.
// - Mate scores are encoded from the side-to-move perspective as
//   +(100000 - ply) for a mate delivered by the side to move, so
//   `to_score` maps them to `Score::Mate` with the correct sign and
//   faster-mates-first ordering. Non-mate scores are clamped to +/-10000,
//   safely below the mate threshold of 20000.
// - Transposition table: one fixed-size table per worker slot (never
//   shared across workers), persisting across iterative-deepening
//   iterations and never cleared. Keys are Zobrist hashes tracked
//   incrementally from the root position using only public board data
//   (pieces, side to move, castling rights, en-passant square). Every
//   entry is stamped with the index of the root move whose subtree
//   wrote it — a pure function of the deterministic base ordering,
//   stable across iterations — and a probe is accepted only when both
//   the stamp and the full key match, so a root move only ever reads
//   entries its own subtree wrote. That makes the results identical
//   for any worker count and keeps both twins in lockstep. Aborted
//   iterations break the deepening loop, so partial writes are never
//   reused. The table is used at internal nodes only; quiescence has
//   no table (v1).
// - No check extensions: quiescence already removes the horizon effect
//   for captures, and searches every evasion while in check.
// - The seed from `SearchRequest` is unused: the engine is fully
//   deterministic, which the contract prefers.

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Public interface
// ---------------------------------------------------------------------------

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "qwen4basalt",
        name: "Qwen4 Basalt",
        author: "Qwen4 Basalt",
        version: "0.3.0",
        description_key: "engine.qwen4basalt.desc",
        multicore: true,
    }
}

pub struct Qwen4BasaltEngine;

pub fn create() -> Qwen4BasaltEngine {
    Qwen4BasaltEngine
}

impl ChessEngine for Qwen4BasaltEngine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        // Cancellation is the only path that returns None (ENGINE_SPEC.md
        // §3.4); an expired deadline must return a complete ranking.
        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }

        let root = board.legal_moves();
        if root.is_empty() {
            // Terminal position (mate / stalemate / draw): empty ranking.
            ctx.nodes = 0;
            return Some(SearchOutput {
                depth: 0,
                nodes: 0,
                ranked: Vec::new(),
            });
        }

        // Single legal move: no search needed (ENGINE_SPEC.md §3.4).
        if root.len() == 1 {
            let ranked = static_ranking(board, &root);
            ctx.nodes = 0;
            return Some(SearchOutput {
                depth: 0,
                nodes: 0,
                ranked,
            });
        }

        // Deterministic base ordering of the root moves (UCI ascending).
        let mut ordered: Vec<Move> = root.into_iter().collect();
        ordered.sort_by(|a, b| a.uci.cmp(&b.uci));
        let n = ordered.len();

        let deadline = ctx.deadline;
        let cancel = ctx.cancel;
        let cap = std::cmp::min(req.max_depth, MAX_DEPTH);
        let workers = if n <= 1 {
            1
        } else {
            std::cmp::min(
                available_parallelism(),
                std::cmp::min(n, MAX_WORKERS),
            )
        };

        let mut total_nodes: u64 = 0;
        let mut completed: Option<(u32, Vec<Candidate>)> = None;

        // Transposition tables: one per worker slot, persisting across
        // iterative-deepening iterations (stamp-filtered probes keep
        // every root move's view independent of the worker count).
        // Allocated lazily on first use.
        let tables = zobrist_tables();
        let z0 = Zobrist::new(board, &tables);
        let mut tts: Vec<Option<Tt>> = (0..workers).map(|_| None).collect();

        // Heuristics shared across the whole search: killers/history
        // learned by completed iterations seed every root move of the
        // next one. Each root move searches from a read-only snapshot
        // (identical for all root moves) and its local updates are
        // merged back in base UCI order after the iteration, keeping
        // the shared state — and therefore every result — independent
        // of the worker count (ENGINE_SPEC.md §3.11).
        let mut shared_h = Heuristics::new();

        // Iterative deepening. Each iteration gives every root move an
        // exact full-window score, split across the workers; an iteration
        // that aborts (deadline or cancel) is discarded and the last
        // completed iteration is returned.
        for depth in 1..=cap {
            if ctx.tick() {
                // ctx.tick() reports deadline-passed OR cancellation.
                if cancel.load(Ordering::Relaxed) {
                    return None; // cancelled: callers discard the search.
                }
                break; // deadline only: keep the last completed depth.
            }

            let (mut results, aborted, nodes) = run_iteration(
                board,
                &ordered,
                depth,
                deadline,
                cancel,
                workers,
                z0,
                &tables,
                &mut tts,
                &mut shared_h,
            );
            total_nodes += nodes;
            if aborted {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                break;
            }

            // Deterministic merge: score desc (side-to-move), UCI asc.
            results.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| a.mv.uci.cmp(&b.mv.uci))
            });
            let stm = board.turn();
            let cands: Vec<Candidate> = results
                .into_iter()
                .enumerate()
                .map(|(i, r)| Candidate {
                    rank: i as u32 + 1,
                    score: to_score(r.score, stm),
                    depth,
                    move_uci: r.mv.uci.clone(),
                    pv: r.pv.iter().map(|m| m.uci.clone()).collect(),
                })
                .collect();

            // Progress callback: coordinator only, once per completed depth.
            if let Some(f) = ctx.progress {
                f(depth, &cands, total_nodes);
            }
            completed = Some((depth, cands));
        }

        let (depth, ranked) = match completed {
            Some((d, c)) => (d, c),
            None => {
                // No depth completed (deadline already past at entry, or
                // max_depth = 0): deterministic depth-0 static ranking.
                let ranked = static_ranking(board, &ordered);
                ctx.nodes = total_nodes;
                return Some(SearchOutput {
                    depth: 0,
                    nodes: total_nodes,
                    ranked,
                });
            }
        };

        ctx.nodes = total_nodes;
        Some(SearchOutput {
            depth,
            nodes: total_nodes,
            ranked,
        })
    }
}

// ---------------------------------------------------------------------------
// Search constants and small helpers
// ---------------------------------------------------------------------------

const INF: i32 = 1_000_000;
const MATE_BASE: i32 = 100_000;
const MATE_THRESHOLD: i32 = 20_000;
const MAX_DEPTH: u32 = 64;
const MAX_WORKERS: usize = 16;
const MAX_PLY: usize = 128;
/// Quiescence horizon cap: bounds the length of check-evasion and
/// capture chains inside quiescence (a perpetual-check machine cannot
/// run away forever). Beyond it the node falls back to static eval.
const MAX_QPLY: u32 = 16;

fn available_parallelism() -> usize {
    std::thread::available_parallelism()
        .map(|v| v.get())
        .unwrap_or(1)
        .max(1)
}

/// Prompt abort check shared by the coordinator and every worker: the
/// single-threaded equivalent of `SearchContext::tick()` on shared
/// atomics (ENGINE_SPEC.md §3.11). The cancel flag is polled at every
/// node (one relaxed load); the deadline clock is re-read only every
/// 1024 nodes so the per-node cost stays a single load. An abort is
/// only ever noticed at an iteration boundary (the driver discards
/// incomplete iterations), so the throttle changes when a stalled
/// iteration is noticed, never the content of a completed one.
#[inline]
fn should_abort(deadline: Instant, cancel: &AtomicBool, nodes: u64) -> bool {
    cancel.load(Ordering::Relaxed) || ((nodes & 1023) == 0 && Instant::now() >= deadline)
}

// ---------------------------------------------------------------------------
// Zobrist hashing: incremental, built only from public board data
// ---------------------------------------------------------------------------

/// Castling-rights bits carried by `Zobrist::rights`.
const RK_WK: u8 = 1;
const RK_WQ: u8 = 2;
const RK_BK: u8 = 4;
const RK_BQ: u8 = 8;

/// "No en-passant square" marker for `Zobrist::ep` (which otherwise
/// holds a square index).
const NO_EP: u8 = 255;

/// The fixed random keys, derived from one fixed seed with splitmix64:
/// identical in every build and in both twins, so hashes are
/// reproducible without pulling in a dependency.
struct ZobristTables {
    /// `[color][kind][square]`
    piece: [[[u64; 64]; 6]; 2],
    stm: u64,
    /// Indexed like the RK_* bits: `[WK, WQ, BK, BQ]`.
    castle: [u64; 4],
    ep: [u64; 64],
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn zobrist_tables() -> ZobristTables {
    let mut s = 0x0A17_CE11_5A8B_3F2Du64; // fixed seed: never changes
    let mut piece = [[[0u64; 64]; 6]; 2];
    for c in 0..2 {
        for k in 0..6 {
            for sq in 0..64 {
                piece[c][k][sq] = splitmix64(&mut s);
            }
        }
    }
    let stm = splitmix64(&mut s);
    let mut castle = [0u64; 4];
    for slot in castle.iter_mut() {
        *slot = splitmix64(&mut s);
    }
    let mut ep = [0u64; 64];
    for slot in ep.iter_mut() {
        *slot = splitmix64(&mut s);
    }
    ZobristTables { piece, stm, castle, ep }
}

/// The incremental position hash. Cloned together with the board for
/// every child node; `apply` runs on the PRE-move board, so no unmake
/// (which `Board` does not offer) is ever needed.
#[derive(Clone, Copy)]
struct Zobrist {
    key: u64,
    rights: u8,
    ep: u8, // square index or NO_EP
}

impl Zobrist {
    /// Build the hash of the root position from public board data only:
    /// `pieces_iter` for the placement, `turn` for the side to move,
    /// the castling and en-passant fields of `to_fen()` for rights and
    /// ep square.
    fn new(board: &Board, t: &ZobristTables) -> Zobrist {
        let mut z = Zobrist { key: 0, rights: 0, ep: NO_EP };
        for (sq, color, kind) in board.pieces_iter() {
            z.key ^= t.piece[color as usize][kind as usize][sq.0 as usize];
        }
        if board.turn() == Color::Black {
            z.key ^= t.stm;
        }
        let fen = board.to_fen();
        let mut fields = fen.split(' ');
        if let Some(castling) = fields.nth(2) {
            for c in castling.chars() {
                z.rights |= match c {
                    'K' => RK_WK,
                    'Q' => RK_WQ,
                    'k' => RK_BK,
                    'q' => RK_BQ,
                    _ => 0,
                };
            }
        }
        for (bit, key) in [
            (RK_WK, t.castle[0]),
            (RK_WQ, t.castle[1]),
            (RK_BK, t.castle[2]),
            (RK_BQ, t.castle[3]),
        ] {
            if z.rights & bit != 0 {
                z.key ^= key;
            }
        }
        if let Some(ep_field) = fields.next() {
            if ep_field != "-" {
                if let Some(sq) = Square::from_uci(ep_field) {
                    z.ep = sq.0;
                    z.key ^= t.ep[sq.0 as usize];
                }
            }
        }
        z
    }

    /// Track the hash across one legal move. `board` is the position
    /// BEFORE `mv` is played: the mover, the captures and the rights
    /// are all read from it; the move itself is not played here.
    fn apply(&mut self, board: &Board, mv: &Move, t: &ZobristTables) {
        let mover = board.turn();
        let moving = board.piece_at(mv.from);
        if let Some((_, kind)) = moving {
            // The mover leaves `from` ...
            self.key ^= t.piece[mover as usize][kind as usize][mv.from.0 as usize];
            if let Some(victim) = mv.captured {
                // Normal capture: the victim sat on `to`. En passant:
                // `to` is empty and the victim pawn sits on the file
                // of `to`, at the rank of `from`.
                let cap_sq = if board.piece_at(mv.to).is_none() {
                    Square::from_coords(mv.to.file(), mv.from.rank()).0 as usize
                } else {
                    mv.to.0 as usize
                };
                self.key ^= t.piece[mover.opposite() as usize][victim as usize][cap_sq];
            }
            // ... and lands on `to`, as the promotion piece when
            // promoting.
            let landed = mv.promotion.unwrap_or(kind);
            self.key ^= t.piece[mover as usize][landed as usize][mv.to.0 as usize];
        }

        // Castling rights: only ever cleared, never set. A king move
        // clears both rights of its side (which also covers castling);
        // a rook move from its own corner, or any capture on a corner
        // square, clears that corner's right. The invariant "right set
        // => the original rook still sits on its corner" makes the
        // mover-color check on rook moves sufficient.
        let mut rights = self.rights;
        if let Some((_, kind)) = moving {
            if kind == PieceKind::King {
                if mover == Color::White {
                    rights &= !(RK_WK | RK_WQ);
                } else {
                    rights &= !(RK_BK | RK_BQ);
                }
                // Castling: the king jumps two files, so the rook
                // jumps too (h-file to f-file, or a-file to d-file,
                // on the king's rank).
                if (mv.from.file() as i32 - mv.to.file() as i32).abs() == 2 {
                    let rank = mv.from.rank();
                    let (old_file, new_file) = if mv.to.file() > mv.from.file() {
                        (7u8, 5u8) // h -> f
                    } else {
                        (0u8, 3u8) // a -> d
                    };
                    let c = mover as usize;
                    let r = PieceKind::Rook as usize;
                    self.key ^= t.piece[c][r][(rank * 8 + old_file) as usize];
                    self.key ^= t.piece[c][r][(rank * 8 + new_file) as usize];
                }
            } else {
                match (mover, mv.from.0) {
                    (Color::White, 0) => rights &= !RK_WQ,  // a1
                    (Color::White, 7) => rights &= !RK_WK,  // h1
                    (Color::Black, 56) => rights &= !RK_BQ, // a8
                    (Color::Black, 63) => rights &= !RK_BK, // h8
                    _ => {}
                }
            }
        }
        if mv.captured.is_some() {
            match mv.to.0 {
                0 => rights &= !RK_WQ,
                7 => rights &= !RK_WK,
                56 => rights &= !RK_BQ,
                63 => rights &= !RK_BK,
                _ => {}
            }
        }
        if rights != self.rights {
            // Re-hash only the bits that actually changed (a cleared
            // bit XORs its key out).
            let changed = (rights ^ self.rights) as usize;
            for (bit, key) in [
                (RK_WK as usize, t.castle[0]),
                (RK_WQ as usize, t.castle[1]),
                (RK_BK as usize, t.castle[2]),
                (RK_BQ as usize, t.castle[3]),
            ] {
                if changed & bit != 0 {
                    self.key ^= key;
                }
            }
            self.rights = rights;
        }

        // En passant: the between-square after a double pawn push,
        // cleared otherwise. This is a conservative descriptor: it may
        // miss transpositions (an ep square no capture can use is still
        // hashed) but never merges positions with different legal move
        // sets.
        let mut new_ep = NO_EP;
        if let Some((_, kind)) = moving {
            if kind == PieceKind::Pawn && (mv.to.rank() as i32 - mv.from.rank() as i32).abs() == 2
            {
                new_ep = Square::from_coords(mv.to.file(), (mv.from.rank() + mv.to.rank()) / 2).0;
            }
        }
        if new_ep != self.ep {
            if self.ep != NO_EP {
                self.key ^= t.ep[self.ep as usize];
            }
            if new_ep != NO_EP {
                self.key ^= t.ep[new_ep as usize];
            }
            self.ep = new_ep;
        }

        // The side to move flips on every move.
        self.key ^= t.stm;
    }
}

// ---------------------------------------------------------------------------
// Transposition table
// ---------------------------------------------------------------------------

const TT_BITS: u32 = 16;
const TT_SIZE: usize = 1 << TT_BITS;
const TT_MASK: u64 = (TT_SIZE as u64) - 1;

/// Bound flags stored with every entry.
const TT_EXACT: u8 = 0;
const TT_LOWER: u8 = 1;
const TT_UPPER: u8 = 2;

/// Compact best move. The promotion byte is 0 for "none", otherwise the
/// `PieceKind` discriminant (promotions are only Queen/Rook/Bishop/
/// Knight, discriminants 1..=4).
#[derive(Clone, Copy)]
struct TtMove {
    from: u8,
    to: u8,
    promo: u8,
}

/// One table slot. `key` 0 marks an empty slot (a random Zobrist key
/// colliding with 0 has probability ~2^-64 and would only cost one
/// entry).
#[derive(Clone, Copy)]
struct TtEntry {
    key: u64,
    stamp: u32, // index of the root move whose subtree wrote this entry
    depth: u8,  // remaining depth the entry covers
    flag: u8,   // TT_EXACT / TT_LOWER / TT_UPPER
    score: i32, // mate scores ply-adjusted (see `Tt::store`)
    mv: TtMove,
}

const TT_EMPTY: TtEntry = TtEntry {
    key: 0,
    stamp: 0,
    depth: 0,
    flag: TT_EXACT,
    score: 0,
    mv: TtMove { from: 0, to: 0, promo: 0 },
};

/// Fixed-size transposition table: one per worker slot, indexed by
/// `key & TT_MASK` with depth-priority replacement. Persisting across
/// iterative-deepening iterations is the whole point: shallow entries
/// simply fail the depth check at deeper iterations.
struct Tt {
    entries: Vec<TtEntry>,
}

impl Tt {
    fn new() -> Tt {
        Tt {
            entries: vec![TT_EMPTY; TT_SIZE],
        }
    }

    #[inline]
    fn probe(&self, key: u64) -> Option<&TtEntry> {
        let e = &self.entries[(key & TT_MASK) as usize];
        if e.key == key {
            Some(e)
        } else {
            None
        }
    }

    /// Store the result of a node. Mate scores are ply-adjusted so the
    /// entry stays valid at any probe distance from the root: with
    /// |score| >= MATE_THRESHOLD the value is ±(MATE_BASE - distance
    /// from THIS node), so a positive mate stores `score + ply` and a
    /// negative one `score - ply` (`tt_restore` reverses it).
    fn store(
        &mut self,
        key: u64,
        stamp: u32,
        depth: u32,
        flag: u8,
        score: i32,
        ply: u32,
        mv: Option<&Move>,
    ) {
        let i = (key & TT_MASK) as usize;
        let e = &mut self.entries[i];
        if e.key != 0 && depth < e.depth as u32 {
            return; // keep the deeper entry
        }
        let stored = if score >= MATE_THRESHOLD {
            score + ply as i32
        } else if score <= -MATE_THRESHOLD {
            score - ply as i32
        } else {
            score
        };
        let (from, to, promo) = match mv {
            Some(m) => (m.from.0, m.to.0, m.promotion.map_or(0, |k| k as u8)),
            None => (0, 0, 0),
        };
        *e = TtEntry {
            key,
            stamp,
            depth: depth as u8,
            flag,
            score: stored,
            mv: TtMove { from, to, promo },
        };
    }
}

/// Reverse of the ply adjustment in `Tt::store`.
fn tt_restore(stored: i32, ply: u32) -> i32 {
    if stored >= MATE_THRESHOLD {
        stored - ply as i32
    } else if stored <= -MATE_THRESHOLD {
        stored + ply as i32
    } else {
        stored
    }
}

/// Does `mv` match a stored table move?
#[inline]
fn tt_move_matches(mv: &Move, tm: TtMove) -> bool {
    mv.from.0 == tm.from && mv.to.0 == tm.to && mv.promotion.map_or(0, |k| k as u8) == tm.promo
}

/// One root move's exact full-window result.
struct RootResult {
    mv: Move,
    /// Score from the ROOT side-to-move's perspective.
    score: i32,
    /// Principal variation, starting with `mv`.
    pv: Vec<Move>,
}

/// Convert a side-to-move internal score into the public White-perspective
/// `Score`, decoding the mate encoding described in the module header.
fn to_score(stm_score: i32, stm: Color) -> Score {
    let w = if stm == Color::White {
        stm_score
    } else {
        -stm_score
    };
    if w.abs() >= MATE_THRESHOLD {
        // |w| = MATE_BASE - ply, with ply = plies until the mate lands.
        let ply = MATE_BASE - w.abs();
        let n = (ply + 1) / 2; // moves until the mate
        if w > 0 {
            Score::Mate(n)
        } else {
            Score::Mate(-n)
        }
    } else {
        Score::Cp(w.clamp(-10_000, 10_000))
    }
}

/// Static evaluation from the side-to-move's perspective.
#[inline]
fn side_eval(board: &Board) -> i32 {
    if board.turn() == Color::White {
        evaluate(board)
    } else {
        -evaluate(board)
    }
}

/// Deterministic depth-0 static ranking of the given root moves.
fn static_ranking(board: &Board, moves: &[Move]) -> Vec<Candidate> {
    let stm = board.turn();
    let mut items: Vec<(i32, String, Vec<String>)> = Vec::with_capacity(moves.len());
    for m in moves {
        let mut after = board.clone();
        // `m` is legal by construction, so play() cannot fail here.
        let _ = after.play(m);
        // After the move the opponent is to move; flip to the root
        // side-to-move's perspective.
        let score_stm = -side_eval(&after);
        items.push((score_stm, m.uci.clone(), vec![m.uci.clone()]));
    }
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    items
        .into_iter()
        .enumerate()
        .map(|(i, (sc, uci, pv))| Candidate {
            rank: i as u32 + 1,
            score: to_score(sc, stm),
            depth: 0,
            move_uci: uci,
            pv,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Iteration driver (multi-core: deterministic parallel root split)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn run_iteration(
    board: &Board,
    ordered: &[Move],
    depth: u32,
    deadline: Instant,
    cancel: &AtomicBool,
    workers: usize,
    z0: Zobrist,
    tables: &ZobristTables,
    tts: &mut [Option<Tt>],
    heuristics: &mut Heuristics,
) -> (Vec<RootResult>, bool, u64) {
    let n = ordered.len();
    // Local heuristic updates of every searched root move, merged into
    // the shared state in base UCI order AFTER the iteration — never
    // during it, which would make a root move's result depend on the
    // worker count (ENGINE_SPEC.md §3.11).
    let mut locals: Vec<(usize, Heuristics)> = Vec::with_capacity(n);
    if workers <= 1 || n <= 1 {
        // Sequential path (also the exact code the single-core twin runs).
        let mut results = Vec::with_capacity(n);
        let mut nodes = 0u64; // one accumulator across the root moves
        let mut aborted = false;
        let tt = tts[0].get_or_insert_with(Tt::new);
        for (idx, mv) in ordered.iter().enumerate() {
            // Deadline/cancel checked BETWEEN root moves: an expired
            // deadline never starts a new root-move subtree.
            if Instant::now() >= deadline || cancel.load(Ordering::Relaxed) {
                aborted = true;
                break;
            }
            let (r, ab, local) = search_root_move(
                board,
                mv,
                depth,
                deadline,
                cancel,
                idx as u32,
                tt,
                z0,
                tables,
                &mut nodes,
                heuristics,
            );
            results.push(r);
            locals.push((idx, local));
            if ab {
                aborted = true;
                break;
            }
        }
        merge_locals(&mut locals, heuristics, !aborted);
        return (results, aborted, nodes);
    }

    // Parallel path: split the root moves into contiguous chunks. Every root
    // move is searched independently, so any partition yields the same merged
    // ranking (score desc, UCI asc) for any worker count. Each worker owns
    // one table slot for the whole iteration — and across iterations, since
    // the partition is deterministic and stamps confine every slot's entries
    // to the root moves that worker owns. The shared heuristics are only
    // READ during the iteration (one immutable snapshot for every root
    // move) and merged by the coordinator afterwards.
    let (tx, rx) = std::sync::mpsc::channel();
    let seed: &Heuristics = heuristics;
    std::thread::scope(|s| {
        let mut start = 0usize;
        for w in 0..workers {
            let remaining_workers = workers - w;
            let remaining_moves = n - start;
            let base = remaining_moves / remaining_workers;
            let extra = usize::from(w < remaining_moves % remaining_workers);
            let len = base + extra;
            if len == 0 {
                continue;
            }
            let chunk = &ordered[start..start + len];
            let tx = tx.clone();
            let mut tt = tts[w].take().unwrap_or_else(Tt::new);
            s.spawn(move || {
                let mut results = Vec::with_capacity(len);
                let mut chunk_locals: Vec<(usize, Heuristics)> = Vec::with_capacity(len);
                let mut nodes = 0u64; // one accumulator across this chunk
                let mut aborted = false;
                for (i, mv) in chunk.iter().enumerate() {
                    // Deadline/cancel checked BETWEEN root moves.
                    if Instant::now() >= deadline || cancel.load(Ordering::Relaxed) {
                        aborted = true;
                        break;
                    }
                    let (r, ab, local) = search_root_move(
                        board,
                        mv,
                        depth,
                        deadline,
                        cancel,
                        (start + i) as u32,
                        &mut tt,
                        z0,
                        tables,
                        &mut nodes,
                        seed,
                    );
                    results.push(r);
                    chunk_locals.push((start + i, local));
                    if ab {
                        aborted = true;
                        break;
                    }
                }
                let _ = tx.send((w, results, chunk_locals, nodes, aborted, tt));
            });
            start += len;
        }
        drop(tx); // drop the coordinator's sender so rx can drain and end
    });

    let mut all = Vec::with_capacity(n);
    let mut total_nodes = 0u64;
    let mut aborted = false;
    for (w, results, chunk_locals, nodes, ab, tt) in rx.iter() {
        all.extend(results);
        locals.extend(chunk_locals);
        total_nodes += nodes;
        if ab {
            aborted = true;
        }
        tts[w] = Some(tt); // hand the table back for the next iteration
    }
    merge_locals(&mut locals, heuristics, !aborted);
    (all, aborted, total_nodes)
}

/// Merge the local heuristic updates of the searched root moves into the
/// shared state, in base UCI order (the index each entry carries). Skipped
/// for aborted iterations: their completion set depends on the worker
/// interleaving, and no later iteration will consume the state anyway.
fn merge_locals(
    locals: &mut [(usize, Heuristics)],
    heuristics: &mut Heuristics,
    completed: bool,
) {
    if !completed {
        return;
    }
    locals.sort_by_key(|(idx, _)| *idx);
    for (_, local) in locals.iter() {
        heuristics.merge(local);
    }
}

/// Search one root move with its own full window, seeded from a read-only
/// snapshot of the shared heuristics, so its score and PV are exact and
/// independent of any other root move. The table slot `tt` together with
/// `stamp` identifies this root move's view of the transposition table;
/// `z0` is the hash of the root position. `nodes` is the caller's node
/// accumulator (one across all root moves of a worker, so the deadline
/// throttle stays consistent within an iteration). Returns the result, the
/// abort flag, and the local heuristics to merge afterwards.
#[allow(clippy::too_many_arguments)]
fn search_root_move(
    board: &Board,
    mv: &Move,
    depth: u32,
    deadline: Instant,
    cancel: &AtomicBool,
    stamp: u32,
    tt: &mut Tt,
    z0: Zobrist,
    tables: &ZobristTables,
    nodes: &mut u64,
    seed: &Heuristics,
) -> (RootResult, bool, Heuristics) {
    let mut child = board.clone();
    // `mv` is a legal root move, so play() succeeds.
    let _ = child.play(mv);
    // Hash of the position after the root move, tracked from the root.
    let mut z = z0;
    z.apply(board, mv, tables);
    let mut h = seed.clone();
    let (child_score, child_pv, aborted) = negamax(
        &child,
        depth.saturating_sub(1),
        -INF,
        INF,
        1,
        &mut h,
        nodes,
        deadline,
        cancel,
        tt,
        z,
        stamp,
        tables,
    );
    let score = -child_score;
    let mut pv = Vec::with_capacity(child_pv.len() + 1);
    pv.push(mv.clone());
    pv.extend(child_pv);
    (RootResult { mv: mv.clone(), score, pv }, aborted, h)
}

// ---------------------------------------------------------------------------
// Search core: heuristics, move ordering, PVS negamax, quiescence
// ---------------------------------------------------------------------------

/// Heuristic state shared across the whole search: created once, seeded
/// empty, and updated after every completed iteration (merge in base UCI
/// order). Every root move of an iteration starts from a read-only clone
/// of the state — identical for all root moves, so results stay
/// independent of the worker count (ENGINE_SPEC.md §3.11) — and its local
/// updates are merged back into the shared state afterwards.
#[derive(Clone)]
struct Heuristics {
    killers: Vec<[Option<Move>; 2]>,
    history: Vec<Vec<i32>>, // [from][to]
}

impl Heuristics {
    fn new() -> Heuristics {
        Heuristics {
            killers: vec![[None, None]; MAX_PLY],
            history: vec![vec![0i32; 64]; 64],
        }
    }

    fn record_killer(&mut self, ply: usize, mv: &Move) {
        if ply >= MAX_PLY {
            return;
        }
        let slot = &mut self.killers[ply];
        if slot[0].as_ref().is_some_and(|k| same_move(k, mv)) {
            return; // already the primary killer
        }
        slot[1] = slot[0].take();
        slot[0] = Some(mv.clone());
    }

    fn record_history(&mut self, mv: &Move, depth: u32) {
        let bonus = (depth as i32) * (depth as i32);
        let cell = &mut self.history[mv.from.0 as usize][mv.to.0 as usize];
        *cell = (*cell + bonus).min(65_536);
    }

    /// Merge another search's local updates into this state. Callers
    /// always merge in base UCI order, so the result is deterministic.
    /// Killers fill empty slots (duplicates skipped, primary slot first);
    /// history adds with the same per-cell cap as `record_history`.
    fn merge(&mut self, other: &Heuristics) {
        for ply in 0..self.killers.len().min(other.killers.len()) {
            for slot in 0..2 {
                let Some(mv) = &other.killers[ply][slot] else {
                    continue;
                };
                let dst = &mut self.killers[ply];
                if dst.iter().any(|k| k.as_ref().is_some_and(|x| same_move(x, mv))) {
                    continue;
                }
                if let Some(empty) = dst.iter_mut().find(|k| k.is_none()) {
                    *empty = Some(mv.clone());
                }
            }
        }
        for (from, row) in self.history.iter_mut().enumerate() {
            for (to, cell) in row.iter_mut().enumerate() {
                *cell = (*cell + other.history[from][to]).min(65_536);
            }
        }
    }
}

#[inline]
fn same_move(a: &Move, b: &Move) -> bool {
    a.from == b.from && a.to == b.to && a.promotion == b.promotion
}

/// Ordering score for a move at `ply`: captures (MVV-LVA) and promotions on
/// top, then killers, then the history heuristic.
fn move_score(board: &Board, mv: &Move, h: &Heuristics, ply: usize) -> i32 {
    let mut s = 0i32;
    if let Some(victim) = mv.captured {
        let attacker = board
            .piece_at(mv.from)
            .map(|(_, k)| k.material_value())
            .unwrap_or(100);
        s += 100_000 + victim.material_value() * 10 - attacker;
    } else if let Some(promo) = mv.promotion {
        s += 90_000 + promo.material_value();
    }
    if ply < MAX_PLY {
        if h.killers[ply][0].as_ref().is_some_and(|k| same_move(k, mv)) {
            s += 80_000;
        } else if h.killers[ply][1].as_ref().is_some_and(|k| same_move(k, mv)) {
            s += 70_000;
        }
    }
    s += h.history[mv.from.0 as usize][mv.to.0 as usize].min(50_000);
    s
}

/// MVV-LVA ordering score for quiescence (no heuristic state there).
fn quiescence_score(board: &Board, mv: &Move) -> i32 {
    if let Some(victim) = mv.captured {
        let attacker = board
            .piece_at(mv.from)
            .map(|(_, k)| k.material_value())
            .unwrap_or(100);
        return victim.material_value() * 10 - attacker;
    }
    if let Some(promo) = mv.promotion {
        return promo.material_value();
    }
    0
}

/// Fail-soft PVS negamax. Returns (score from the side-to-move's perspective,
/// principal variation starting at this node, aborted flag). `moves` are the
/// legal moves of `board`, generated once by the caller.
#[allow(clippy::too_many_arguments)]
fn negamax(
    board: &Board,
    depth: u32,
    mut alpha: i32,
    beta: i32,
    ply: u32,
    h: &mut Heuristics,
    nodes: &mut u64,
    deadline: Instant,
    cancel: &AtomicBool,
    tt: &mut Tt,
    z: Zobrist,
    stamp: u32,
    tables: &ZobristTables,
) -> (i32, Vec<Move>, bool) {
    *nodes += 1;
    if should_abort(deadline, cancel, *nodes) {
        return (0, Vec::new(), true);
    }
    let alpha_orig = alpha;

    // Transposition-table probe (internal nodes only; quiescence has no
    // table). Only entries stamped with the current root move are
    // accepted, and only when they cover at least the remaining depth;
    // the table move is used for ordering even when it cannot cut off.
    // A cutoff returns an empty PV: the line simply ends here (the root
    // PV always starts with its own root move, so it stays valid).
    let mut tt_move: Option<TtMove> = None;
    if depth >= 1 {
        if let Some(e) = tt.probe(z.key) {
            if e.stamp == stamp {
                tt_move = Some(e.mv);
                if u32::from(e.depth) >= depth {
                    let s = tt_restore(e.score, ply);
                    let cutoff = match e.flag {
                        TT_EXACT => true,
                        TT_LOWER => s >= beta,
                        _ => s <= alpha, // TT_UPPER
                    };
                    if cutoff {
                        return (s, Vec::new(), false);
                    }
                }
            }
        }
    }

    let moves = board.legal_moves();
    if moves.is_empty() {
        if board.is_check() {
            return (-(MATE_BASE - ply as i32), Vec::new(), false);
        }
        return (0, Vec::new(), false);
    }

    // Draw recognition: insufficient material or the fifty-move rule ends
    // the game — zero for the side to move. Checked AFTER the move-list
    // test so checkmate (which can in principle coincide with the
    // fifty-move counter) still scores as mate, never as a draw.
    if board.is_terminal_draw() {
        return (0, Vec::new(), false);
    }

    if depth == 0 {
        return quiescence(board, moves, alpha, beta, ply, 0, nodes, deadline, cancel);
    }

    // Order moves (deterministic: score desc, UCI asc on ties; the
    // transposition-table move always sorts first).
    let mut scored: Vec<(i32, Move)> = moves
        .into_iter()
        .map(|m| {
            let mut s = move_score(board, &m, h, ply as usize);
            if tt_move.is_some_and(|tm| tt_move_matches(&m, tm)) {
                s += 200_000;
            }
            (s, m)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));

    let mut best_score = -INF;
    let mut best_move: Option<Move> = None;
    let mut best_pv: Vec<Move> = Vec::new();

    for (idx, (_, mv)) in scored.iter().enumerate() {
        let mut child = board.clone();
        let _ = child.play(mv);
        let mut cz = z;
        cz.apply(board, mv, tables);

        let (score, pv) = if idx == 0 {
            // First move: full window.
            let (cs, cpv, ab) = negamax(
                &child, depth - 1, -beta, -alpha, ply + 1, h, nodes, deadline, cancel, tt, cz,
                stamp, tables,
            );
            if ab {
                return (0, Vec::new(), true);
            }
            (-cs, cpv)
        } else {
            // Null-window probe (alpha, alpha+1); full re-search on fail-high.
            let (cs, cpv, ab) = negamax(
                &child, depth - 1, -alpha - 1, -alpha, ply + 1, h, nodes, deadline, cancel, tt, cz,
                stamp, tables,
            );
            if ab {
                return (0, Vec::new(), true);
            }
            if -cs > alpha && -cs < beta {
                let (cs2, cpv2, ab2) = negamax(
                    &child, depth - 1, -beta, -alpha, ply + 1, h, nodes, deadline, cancel, tt, cz,
                    stamp, tables,
                );
                if ab2 {
                    return (0, Vec::new(), true);
                }
                (-cs2, cpv2)
            } else {
                (-cs, cpv)
            }
        };

        if score > best_score {
            best_score = score;
            best_move = Some(mv.clone());
            let mut line = Vec::with_capacity(pv.len() + 1);
            line.push(mv.clone());
            line.extend(pv);
            best_pv = line;
        }
        if score > alpha {
            alpha = score;
        }
        if score >= beta {
            // Beta cutoff: punish the quiet move that caused it.
            if mv.captured.is_none() && mv.promotion.is_none() {
                h.record_killer(ply as usize, mv);
                h.record_history(mv, depth);
            }
            tt.store(z.key, stamp, depth, TT_LOWER, score, ply, best_move.as_ref());
            return (score, best_pv, false);
        }
    }

    // Fail-soft bound flags: the stored value is an upper bound when the
    // node failed low (a beta cutoff was stored above as a lower bound),
    // exact otherwise.
    let flag = if best_score <= alpha_orig { TT_UPPER } else { TT_EXACT };
    tt.store(z.key, stamp, depth, flag, best_score, ply, best_move.as_ref());

    (best_score, best_pv, false)
}

/// Quiescence search: captures and promotions only (MVV-LVA ordered, with
/// a stand-pat), plus a full evasion search while the side to move is in
/// check. A checked side is forced to answer the check, so standing pat
/// there scores a meaningless static position and a capture-only filter
/// can miss the only legal evasion: while in check EVERY legal move is
/// searched instead (deterministic order: score desc, UCI asc). The
/// `qply` depth bounds check-evasion and capture chains (MAX_QPLY);
/// beyond the cap the node falls back to static eval. Terminal draws
/// (insufficient material / fifty-move rule) score 0 — checked after the
/// move-list test so checkmate still scores as mate. `moves` are the
/// current position's legal moves (generated once by the caller).
/// Returns the same triple as `negamax`.
#[allow(clippy::too_many_arguments)]
fn quiescence(
    board: &Board,
    moves: Vec<Move>,
    mut alpha: i32,
    beta: i32,
    ply: u32,
    qply: u32,
    nodes: &mut u64,
    deadline: Instant,
    cancel: &AtomicBool,
) -> (i32, Vec<Move>, bool) {
    *nodes += 1;
    if should_abort(deadline, cancel, *nodes) {
        return (0, Vec::new(), true);
    }

    if moves.is_empty() {
        if board.is_check() {
            return (-(MATE_BASE - ply as i32), Vec::new(), false);
        }
        return (0, Vec::new(), false);
    }

    // Draw recognition: insufficient material or the fifty-move rule.
    if board.is_terminal_draw() {
        return (0, Vec::new(), false);
    }

    // Horizon cap: bounds perpetual-check and capture chains.
    if qply >= MAX_QPLY {
        return (side_eval(board), Vec::new(), false);
    }

    let in_check = board.is_check();

    // Not in check: stand pat (the position is quiet enough to evaluate).
    // In check: no stand pat — every legal move is searched below.
    let mut best_score = if in_check { -INF } else { side_eval(board) };
    if !in_check {
        if best_score >= beta {
            return (best_score, Vec::new(), false);
        }
        if best_score > alpha {
            alpha = best_score;
        }
    }

    let mut tactical: Vec<(i32, Move)> = moves
        .into_iter()
        .filter(|m| in_check || m.captured.is_some() || m.promotion.is_some())
        .map(|m| (quiescence_score(board, &m), m))
        .collect();
    tactical.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));

    let mut best_pv: Vec<Move> = Vec::new();

    for (_, mv) in tactical {
        let mut child = board.clone();
        let _ = child.play(&mv);
        let child_moves = child.legal_moves();
        let (cs, cpv, ab) = quiescence(
            &child,
            child_moves,
            -beta,
            -alpha,
            ply + 1,
            qply + 1,
            nodes,
            deadline,
            cancel,
        );
        if ab {
            return (0, Vec::new(), true);
        }
        let score = -cs;
        if score > best_score {
            best_score = score;
            let mut line = Vec::with_capacity(cpv.len() + 1);
            line.push(mv.clone());
            line.extend(cpv);
            best_pv = line;
        }
        if score > alpha {
            alpha = score;
        }
        if score >= beta {
            return (score, best_pv, false);
        }
    }

    (best_score, best_pv, false)
}

// ---------------------------------------------------------------------------
// Evaluation: tapered hand-crafted score (White's perspective)
//
// Techniques (researched: the pre-NNUE Stockfish / PeSTO / Michniewski
// family): material, tapered positional terms interpolated by game phase,
// pawn structure (passed / isolated / doubled), bishop pair, rooks on open
// files and the 7th rank, king safety (pawn shield + open files near the
// king), and tempo. Everything is computed from `pieces_iter` into
// fixed-capacity stacks: the hot path allocates nothing at all.
// ---------------------------------------------------------------------------

/// Chebyshev proximity to the central 2x2 squares (d4/e4/d5/e5): 3 = center,
/// 0 = corner.
#[inline]
fn center_proximity(sq: Square) -> i32 {
    let f = sq.file() as i8;
    let r = sq.rank() as i8;
    let df = (3 - f).max(f - 4).max(0);
    let dr = (3 - r).max(r - 4).max(0);
    (3 - df.max(dr)) as i32
}

/// How far a pawn has advanced toward promotion (0 = its starting rank).
#[inline]
fn pawn_advanced(sq: Square, color: Color) -> i32 {
    let r = sq.rank() as i32;
    if color == Color::White {
        r - 1
    } else {
        6 - r
    }
}

/// Tapered positional bonus `(middlegame, endgame)` for one piece.
#[inline]
fn positional(sq: Square, color: Color, kind: PieceKind) -> (i32, i32) {
    let cp = center_proximity(sq);
    match kind {
        PieceKind::Pawn => {
            let adv = pawn_advanced(sq, color);
            (adv / 2 + cp / 2, adv * 2 + cp)
        }
        PieceKind::Knight => (cp * 4, cp * 2),
        PieceKind::Bishop => (cp * 4, cp * 3),
        PieceKind::Rook => (cp, cp),
        PieceKind::Queen => (cp * 2, cp * 2),
        PieceKind::King => {
            let r = sq.rank();
            let back = if color == Color::White { r == 0 } else { r == 7 };
            (if back { 12 - cp } else { -cp }, cp * 4)
        }
    }
}

/// Passed-pawn bonuses by advanced rank (index = rank counted from the
/// owner's home rank; pawns only ever occupy 1..6, so indices 1..6).
/// Tuned to the Argon reference values.
const PASSED_PAWN_MG: [i32; 8] = [0, 6, 12, 22, 38, 65, 110, 0];
const PASSED_PAWN_EG: [i32; 8] = [0, 12, 22, 40, 68, 110, 175, 0];

/// Pawn-structure terms for one side: doubled and isolated pawns counted
/// per file, plus passed pawns valued by an advancing-rank table.
/// `pawns` / `enemy` are the two pawn lists as squares.
fn pawn_structure(pawns: &[Square], enemy: &[Square], color: Color) -> (i32, i32) {
    let mut mg = 0i32;
    let mut eg = 0i32;
    let mut file_count = [0i32; 8];
    for &sq in pawns {
        file_count[sq.file() as usize] += 1;
    }
    // Doubled and isolated, per file: each pawn beyond the first on a
    // file is a doubled penalty; a file with no pawn on either neighbour
    // is fully isolated.
    for f in 0..8usize {
        let count = file_count[f];
        if count == 0 {
            continue;
        }
        if count > 1 {
            mg -= 12 * (count - 1);
            eg -= 18 * (count - 1);
        }
        let left = if f > 0 { file_count[f - 1] } else { 0 };
        let right = if f < 7 { file_count[f + 1] } else { 0 };
        if left == 0 && right == 0 {
            mg -= 14 * count;
            eg -= 16 * count;
        }
    }
    // Passed: no enemy pawn on the neighbouring files standing ahead;
    // valued by how far the pawn has advanced.
    for &sq in pawns {
        let f = sq.file() as usize;
        let r = sq.rank() as i32;
        let mut blocked = false;
        for &esq in enemy {
            let ef = esq.file() as i32;
            let er = esq.rank() as i32;
            if (ef - f as i32).abs() <= 1 {
                let ahead = if color == Color::White { er > r } else { er < r };
                if ahead {
                    blocked = true;
                    break;
                }
            }
        }
        if !blocked {
            let adv = if color == Color::White { r - 1 } else { 6 - r };
            let idx = (adv + 1).clamp(0, 7) as usize;
            mg += PASSED_PAWN_MG[idx];
            eg += PASSED_PAWN_EG[idx];
        }
    }
    (mg, eg)
}

/// Middlegame king safety: pawn-shield bonus in front of a CASTLED king
/// (king file and the two adjacent files, the two ranks directly ahead,
/// Argon-style +10 per pawn) minus a penalty for each of the three king
/// files without an own pawn. A king that has not castled gets no shield
/// bonus — advancing its own pawns is not a safety plan.
fn king_safety(
    board: &Board,
    color: Color,
    king_sq: Square,
    own_pawn_files: &[bool; 8],
) -> i32 {
    let kf = king_sq.file() as i8;
    let kr = king_sq.rank() as i8;
    let dir: i8 = if color == Color::White { 1 } else { -1 };
    let castled =
        (if color == Color::White { kr <= 1 } else { kr >= 6 }) && (kf <= 2 || kf >= 5);
    let mut shield = 0i32;
    let mut open = 0i32;
    for df in -1i8..=1 {
        let f = kf + df;
        if f < 0 || f > 7 {
            continue;
        }
        let f_us = f as usize;
        if castled {
            for dr in 1i8..=2 {
                let r = kr + dir * dr;
                if r < 0 || r > 7 {
                    continue;
                }
                let sq = Square::from_coords(f as u8, r as u8);
                if let Some((c, PieceKind::Pawn)) = board.piece_at(sq) {
                    if c == color {
                        shield += 1;
                    }
                }
            }
        }
        if !own_pawn_files[f_us] {
            open += 1;
        }
    }
    shield * 10 - open * 12
}

/// Static evaluation from White's perspective, clamped to +/-10000.
fn evaluate(board: &Board) -> i32 {
    let mut mg = 0i64;
    let mut eg = 0i64;
    let mut phase = 0i32;
    // Fixed-capacity stacks instead of per-call `Vec`s: `evaluate` runs at
    // every quiescence leaf, and a side has at most 8 pawns and 10 rooks
    // (2 + 8 promotions) in any position shakmaty accepts. The count
    // guards make even a malformed FEN overflow-proof — a dropped rook
    // would still count for material and phase.
    let mut white_pawns = [Square(0); 8];
    let mut white_pawns_n = 0usize;
    let mut black_pawns = [Square(0); 8];
    let mut black_pawns_n = 0usize;
    let mut white_pawn_files = [false; 8];
    let mut black_pawn_files = [false; 8];
    let mut bishops = [0i32; 2];
    let mut kings: [Option<Square>; 2] = [None, None];
    let mut rooks = [(Square(0), Color::White); 20];
    let mut rooks_n = 0usize;

    for (sq, color, kind) in board.pieces_iter() {
        let idx = if color == Color::White { 0 } else { 1 };
        let sign: i64 = if color == Color::White { 1 } else { -1 };

        // Material (the two kings cancel).
        mg += sign * kind.material_value() as i64;
        eg += sign * kind.material_value() as i64;

        // Game phase from non-pawn material (PeSTO scheme).
        match kind {
            PieceKind::Knight | PieceKind::Bishop => phase += 1,
            PieceKind::Rook => phase += 2,
            PieceKind::Queen => phase += 4,
            _ => {}
        }

        // Tapered positional term.
        let (p_mg, p_eg) = positional(sq, color, kind);
        mg += sign * p_mg as i64;
        eg += sign * p_eg as i64;

        // Gather structural facts.
        match kind {
            PieceKind::Pawn => {
                if color == Color::White {
                    if white_pawns_n < white_pawns.len() {
                        white_pawns[white_pawns_n] = sq;
                        white_pawns_n += 1;
                    }
                    white_pawn_files[sq.file() as usize] = true;
                } else {
                    if black_pawns_n < black_pawns.len() {
                        black_pawns[black_pawns_n] = sq;
                        black_pawns_n += 1;
                    }
                    black_pawn_files[sq.file() as usize] = true;
                }
            }
            PieceKind::Bishop => bishops[idx] += 1,
            PieceKind::Rook => {
                if rooks_n < rooks.len() {
                    rooks[rooks_n] = (sq, color);
                    rooks_n += 1;
                }
            }
            PieceKind::King => kings[idx] = Some(sq),
            _ => {}
        }
    }

    let phase = std::cmp::min(phase, 24);

    // Pawn structure.
    let (w_mg, w_eg) =
        pawn_structure(&white_pawns[..white_pawns_n], &black_pawns[..black_pawns_n], Color::White);
    let (b_mg, b_eg) =
        pawn_structure(&black_pawns[..black_pawns_n], &white_pawns[..white_pawns_n], Color::Black);
    mg += w_mg as i64 - b_mg as i64;
    eg += w_eg as i64 - b_eg as i64;

    // Bishop pair.
    if bishops[0] >= 2 {
        mg += 30;
        eg += 50;
    }
    if bishops[1] >= 2 {
        mg -= 30;
        eg -= 50;
    }

    // Rooks: open / semi-open files and the 7th rank.
    for &(sq, color) in &rooks[..rooks_n] {
        let f = sq.file() as usize;
        let own = if color == Color::White {
            white_pawn_files[f]
        } else {
            black_pawn_files[f]
        };
        let enemy = if color == Color::White {
            black_pawn_files[f]
        } else {
            white_pawn_files[f]
        };
        let mut bonus = 0i64;
        if !own && !enemy {
            bonus += 15; // open file
        } else if !own {
            bonus += 8; // semi-open file
        }
        let seventh = if color == Color::White { sq.rank() == 6 } else { sq.rank() == 1 };
        if seventh {
            bonus += 15;
        }
        let sign: i64 = if color == Color::White { 1 } else { -1 };
        mg += sign * bonus;
        eg += sign * (bonus / 2);
    }

    // King safety (middlegame; the phase interpolation fades it out).
    if let Some(ks) = kings[0] {
        mg += king_safety(board, Color::White, ks, &white_pawn_files) as i64;
    }
    if let Some(ks) = kings[1] {
        mg -= king_safety(board, Color::Black, ks, &black_pawn_files) as i64;
    }

    // Interpolate middlegame / endgame.
    let mut score = (mg * phase as i64 + eg * (24 - phase) as i64) / 24;

    // Tempo: a small edge for the side to move.
    if board.turn() == Color::White {
        score += 10;
    } else {
        score -= 10;
    }

    score.clamp(-10_000, 10_000) as i32
}

// ---------------------------------------------------------------------------
// Conformance tests (ENGINE_SPEC.md §4)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{validate_ranked, SearchContext, SearchPurpose, SearchRequest};
    use std::time::Duration;

    fn request(board: &Board, max_depth: u32, time_ms: u64, purpose: SearchPurpose) -> SearchRequest {
        SearchRequest {
            engine_id: info().id,
            fen: board.to_fen(),
            request_id: 1,
            purpose,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 0,
        }
    }

    fn run(board: &Board, max_depth: u32, time_ms: u64) -> SearchOutput {
        let cancel = AtomicBool::new(false);
        let mut ctx =
            SearchContext::new(Instant::now() + Duration::from_millis(time_ms.max(1)), &cancel);
        let req = request(board, max_depth, time_ms, SearchPurpose::Analysis);
        let mut engine = create();
        engine
            .search(board, &req, &mut ctx)
            .expect("search must answer Some unless cancelled")
    }

    #[test]
    fn finds_mate_in_one_as_white() {
        let board = Board::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
        let out = run(&board, 3, 10_000);
        validate_ranked(&board, &out.ranked).unwrap();
        let best = out.ranked.into_iter().next().unwrap();
        assert_eq!(best.move_uci, "e1e8", "must find the back-rank mate");
        let wv = best.score.white_value();
        assert!(wv >= 99_000, "mate in 1 must score as mate, got {wv}");
    }

    #[test]
    fn captures_free_queen() {
        let board = Board::from_fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1").unwrap();
        let out = run(&board, 3, 10_000);
        validate_ranked(&board, &out.ranked).unwrap();
        let best = out.ranked.into_iter().next().unwrap();
        assert_eq!(best.move_uci, "d1d5", "must capture the free queen");
    }

    #[test]
    fn promotes_to_queen() {
        let board = Board::from_fen("8/P7/8/8/8/8/k6K/8 w - - 0 1").unwrap();
        let out = run(&board, 3, 10_000);
        validate_ranked(&board, &out.ranked).unwrap();
        let best = out.ranked.into_iter().next().unwrap();
        assert_eq!(best.move_uci, "a7a8q", "must promote to a queen");
    }

    #[test]
    fn black_captures_free_queen() {
        let board = Board::from_fen("3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1").unwrap();
        let out = run(&board, 3, 10_000);
        validate_ranked(&board, &out.ranked).unwrap();
        let best = out.ranked.into_iter().next().unwrap();
        assert_eq!(best.move_uci, "d8d4", "must capture the free white queen");
        let wv = best.score.white_value();
        // After Rxd4 the position is K+R vs K: Black is up a full rook.
        assert!(wv <= -400, "Black must be clearly better after Rxd4, got {wv}");
    }

    #[test]
    fn finds_mate_in_one_as_black() {
        let board = Board::from_fen("4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1").unwrap();
        let out = run(&board, 3, 10_000);
        validate_ranked(&board, &out.ranked).unwrap();
        let best = out.ranked.into_iter().next().unwrap();
        assert_eq!(best.move_uci, "e8e1", "must find the back-rank mate");
        let wv = best.score.white_value();
        assert!(wv <= -99_000, "mate against White must score as mate, got {wv}");
    }

    #[test]
    fn stalemate_returns_empty_ranking() {
        let board = Board::from_fen("k7/8/1Q6/8/8/8/8/K7 b - - 0 1").unwrap();
        let out = run(&board, 3, 10_000);
        assert!(out.ranked.is_empty(), "stalemate must rank no moves");
    }

    #[test]
    fn startpos_50ms_completes_at_least_depth_1() {
        let board = Board::startpos();
        let out = run(&board, 4, 50);
        validate_ranked(&board, &out.ranked).unwrap();
        assert!(out.depth >= 1, "50 ms must complete depth 1, got {}", out.depth);
    }

    #[test]
    fn startpos_depth3_within_2s() {
        let board = Board::startpos();
        let started = Instant::now();
        let out = run(&board, 3, 2_000);
        validate_ranked(&board, &out.ranked).unwrap();
        assert_eq!(out.depth, 3, "depth 3 must complete well under 2 s");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn startpos_tiny_deadline_completes_within_2s() {
        let board = Board::startpos();
        let started = Instant::now();
        let out = run(&board, 4, 1);
        validate_ranked(&board, &out.ranked).unwrap();
        assert_eq!(
            out.ranked.len(),
            board.legal_moves().len(),
            "tiny deadline must still return every legal move"
        );
        assert!(started.elapsed() < Duration::from_secs(2), "deadline ignored");
    }

    #[test]
    fn cancelled_search_returns_none() {
        let board =
            Board::from_fen("2bq2r1/1p6/r1kNp3/1R1Rn3/2p5/5BP1/pQ5P/6K1 w - - 0 40").unwrap();
        let cancel = AtomicBool::new(true);
        let mut ctx = SearchContext::new(Instant::now() + Duration::from_secs(10), &cancel);
        let req = request(&board, 4, 10_000, SearchPurpose::Match);
        let mut engine = create();
        assert!(engine.search(&board, &req, &mut ctx).is_none());
    }

    #[test]
    fn past_deadline_returns_complete_ranking() {
        // ENGINE_SPEC.md §3.5: a deadline already past at entry must return
        // the deterministic depth-0 static ranking, never None.
        let board =
            Board::from_fen("2bq2r1/1p6/r1kNp3/1R1Rn3/2p5/5BP1/pQ5P/6K1 w - - 0 40").unwrap();
        let cancel = AtomicBool::new(false);
        let past = Instant::now() - Duration::from_millis(5);
        let mut ctx = SearchContext::new(past, &cancel);
        let req = request(&board, 4, 1, SearchPurpose::Match);
        let mut engine = create();
        let out = engine
            .search(&board, &req, &mut ctx)
            .expect("expired deadline must return Some");
        validate_ranked(&board, &out.ranked).unwrap();
        assert_eq!(out.ranked.len(), 48, "every legal root move must be ranked");
    }

    #[test]
    fn worker_count_does_not_change_results() {
        // ENGINE_SPEC.md §3.11: the merged ranking (and every root move's
        // score/PV) is identical for any worker count; the sequential path
        // is exactly what the single-core twin runs.
        let board = Board::startpos();
        let mut ordered: Vec<Move> = board.legal_moves();
        ordered.sort_by(|a, b| a.uci.cmp(&b.uci));
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + Duration::from_secs(60);
        let tables = zobrist_tables();
        let z0 = Zobrist::new(&board, &tables);
        // Fresh tables and fresh shared heuristics per side: both start
        // empty, so the comparison is about the worker count only.
        let mut seq_tts: Vec<Option<Tt>> = (0..1).map(|_| None).collect();
        let mut par_tts: Vec<Option<Tt>> = (0..8).map(|_| None).collect();
        let mut seq_h = Heuristics::new();
        let mut par_h = Heuristics::new();
        let (seq, _, _) = run_iteration(
            &board,
            &ordered,
            2,
            deadline,
            &cancel,
            1,
            z0,
            &tables,
            &mut seq_tts,
            &mut seq_h,
        );
        let (par, _, _) = run_iteration(
            &board,
            &ordered,
            2,
            deadline,
            &cancel,
            8,
            z0,
            &tables,
            &mut par_tts,
            &mut par_h,
        );
        let keys = |v: &Vec<RootResult>| -> Vec<(i32, String, Vec<String>)> {
            let mut k: Vec<_> = v
                .iter()
                .map(|r| {
                    (
                        r.score,
                        r.mv.uci.clone(),
                        r.pv.iter().map(|m| m.uci.clone()).collect(),
                    )
                })
                .collect();
            k.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            k
        };
        assert_eq!(keys(&seq), keys(&par), "parallel and sequential splits must agree");
    }
}
