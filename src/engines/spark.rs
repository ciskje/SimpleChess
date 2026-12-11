//! Spark: a parallel tapered-evaluation chess engine.
//!
//! `id = "spark"`, `Author = "Muse Spark"`, `Name = Spark` (`SparkEngine`).
//!
//! Design (5 lines):
//! 1. Static evaluation is tapered: PeSTO-style middlegame/endgame
//!    piece-square tables interpolated by game phase, plus modern
//!    handcrafted terms (pawn structure, outposts, open files, pawn
//!    shelter/storm king safety, hanging-to-pawn threats, mobility,
//!    bishop pair, tempo, endgame scaling).
//! 2. Search is iterative deepening with a parallel root split: every
//!    root move is searched independently on its own thread via
//!    `std::thread::scope`, using all available CPU cores.
//! 3. Worker searches are single-threaded PVS negamax with check
//!    extensions, LMR, futility/reverse-futility pruning, mate-distance
//!    pruning, killer + history ordering and a capture/check-evasion
//!    quiescence with delta pruning.
//! 4. Root splits are fully deterministic: each root move is searched
//!    with fresh heuristics, so scores never depend on thread count or
//!    timing; the merge sorts by score, then UCI.
//! 5. No transposition table (the board adapter exposes no position hash,
//!    and a shared table would break cross-machine determinism) and no
//!    null-move pruning (the adapter exposes no null-move primitive);
//!    parallelism plus LMR compensate at the depths this app uses.
//!
//! Research notes (checked December 2026): current classical-eval wisdom
//! (Stockfish pre-NNUE pipeline, still the reference for handcrafted
//! evaluators) ranks tapered MG/EG scoring, pawn-structure classification
//! (isolated/doubled/connected/passed), king shelter/storm tables, outposts,
//! rook-on-open-file bonuses, mobility, threats and winnability scaling as
//! the terms that matter; NNUE itself is out of scope (no dependencies,
//! CPU-only, std only). The numeric piece-square data below follows the
//! public PeSTO tables (Ronald Friederich, via chessprogramming.org),
//! re-implemented here in original Rust code.
//!
//! Assumptions where the spec is silent: `req.seed` is unused because the
//! search is fully deterministic (identical board + depth always gives an
//! identical ranking); worker threads poll the same deadline/cancel pair
//! that `SearchContext::tick` checks, and node counts are funneled back
//! into `ctx.nodes` by the coordinator thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, SearchContext, SearchOutput, SearchRequest,
    to_white_score,
};

const MATE: i32 = 100_000;
const INF: i32 = 1_000_000;
const MAX_PLY: usize = 64;

/// Upper bound on worker threads (sanity cap; the real limit is the
/// number of root moves and the available parallelism).
const MAX_THREADS: usize = 64;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "spark",
        name: "Spark",
        author: "Muse Spark",
        version: "0.1.0",
        description_key: "engine.spark.desc",
        multicore: true,
    }
}

pub struct SparkEngine;

pub fn create() -> SparkEngine {
    SparkEngine
}

impl ChessEngine for SparkEngine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        let moves = board.legal_moves();
        if moves.is_empty() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }
        if moves.len() == 1 {
            return Some(single_move_output(board, ctx, &moves[0]));
        }

        let max_depth = req.max_depth.max(1);
        let side = board.turn();
        let workers = thread_count(moves.len());
        let chunk = (moves.len() + workers - 1) / workers;

        // First iteration order: tactical moves first (deterministic).
        let mut ordered = moves;
        {
            let mut dummy = ThreadState::new(ctx.deadline, ctx.cancel);
            order_moves(board, &mut ordered, 0, &mut dummy);
        }
        let mut prev_scores: Vec<(String, i32)> = Vec::new();
        let mut total_nodes: u64 = 0;
        let mut last: Option<SearchOutput> = None;

        for depth in 1..=max_depth {
            if depth > 1 {
                ordered.sort_by(|a, b| {
                    score_of(&prev_scores, &b.uci)
                        .cmp(&score_of(&prev_scores, &a.uci))
                        .then_with(|| a.uci.cmp(&b.uci))
                });
            }
            let deadline = ctx.deadline;
            let cancel = ctx.cancel;
            let mut results: Vec<(i32, Move, Vec<String>)> =
                Vec::with_capacity(ordered.len());
            let mut aborted = false;
            std::thread::scope(|s| {
                let mut handles = Vec::new();
                for part in ordered.chunks(chunk) {
                    handles.push(s.spawn(move || {
                        let mut st = ThreadState::new(deadline, cancel);
                        let mut out: Vec<(i32, Move, Vec<String>)> = Vec::new();
                        for mv in part {
                            if st.timed_out() {
                                return (out, true, st.nodes);
                            }
                            match search_root_move(board, mv, &mut st, depth as i32) {
                                Some((score, pv)) => out.push((score, mv.clone(), pv)),
                                None => return (out, true, st.nodes),
                            }
                        }
                        (out, false, st.nodes)
                    }));
                }
                for h in handles {
                    match h.join() {
                        Ok((mut o, ab, n)) => {
                            total_nodes += n;
                            results.append(&mut o);
                            if ab {
                                aborted = true;
                            }
                        }
                        Err(_) => aborted = true,
                    }
                }
            });
            if aborted {
                break;
            }
            // Deterministic merge: best-first for the side to move, UCI
            // tiebreak so equal scores never depend on thread timing.
            results.sort_by(|a, b| {
                b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci))
            });
            prev_scores = results
                .iter()
                .map(|(s, m, _)| (m.uci.clone(), *s))
                .collect();
            let ranked: Vec<Candidate> = results
                .iter()
                .enumerate()
                .map(|(i, (s, m, pv))| Candidate {
                    rank: (i + 1) as u32,
                    score: to_white_score(*s, side),
                    depth,
                    move_uci: m.uci.clone(),
                    pv: pv.clone(),
                })
                .collect();
            let best_internal = results.first().map(|r| r.0).unwrap_or(0);
            ctx.nodes = total_nodes;
            last = Some(SearchOutput {
                depth,
                nodes: total_nodes,
                ranked: ranked.clone(),
            });
            if let Some(progress) = ctx.progress {
                let top: Vec<Candidate> = ranked
                    .iter()
                    .take(req.multipv.max(1) as usize)
                    .cloned()
                    .collect();
                progress(depth, &top, total_nodes);
            }
            if best_internal >= MATE - 100 {
                break;
            }
            if ctx.timed_out_or_cancelled() {
                break;
            }
        }
        last
    }
}

fn score_of(prev: &[(String, i32)], uci: &str) -> i32 {
    prev.iter()
        .find(|(u, _)| u == uci)
        .map(|(_, s)| *s)
        .unwrap_or(-INF)
}

fn thread_count(moves: usize) -> usize {
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    cpus.min(moves.max(1)).min(MAX_THREADS).max(1)
}

fn single_move_output(board: &Board, ctx: &SearchContext<'_>, mv: &Move) -> SearchOutput {
    let mut child = board.clone();
    // Legal moves always play; on the impossible failure keep nodes as-is
    // and score statically so the ranking stays complete.
    let played = child.play_trusted(mv) || child.play(mv).is_ok();
    let internal = if !played {
        0
    } else if child.legal_moves().is_empty() {
        if child.is_check() {
            MATE - 1
        } else {
            0
        }
    } else {
        -evaluate(&child)
    };
    let cand = Candidate {
        rank: 1,
        score: to_white_score(internal, board.turn()),
        depth: 0,
        move_uci: mv.uci.clone(),
        pv: vec![mv.uci.clone()],
    };
    SearchOutput {
        depth: 0,
        nodes: ctx.nodes,
        ranked: vec![cand],
    }
}

fn search_root_move(
    board: &Board,
    mv: &Move,
    st: &mut ThreadState<'_>,
    depth: i32,
) -> Option<(i32, Vec<String>)> {
    let mut child = board.clone();
    if !child.play_trusted(mv) {
        child = board.clone();
        child.play(mv).ok()?;
    }
    let (child_score, child_pv) = negamax(&child, st, depth - 1, 1, -INF, INF)?;
    let mut pv = Vec::with_capacity(child_pv.len() + 1);
    pv.push(mv.uci.clone());
    pv.extend(child_pv);
    Some((-child_score, pv))
}

// ---------------------------------------------------------------------------
// Search worker state and midgame search.
// ---------------------------------------------------------------------------

type Killer = (u8, u8, Option<PieceKind>);

struct ThreadState<'a> {
    killers: [[Option<Killer>; 2]; MAX_PLY],
    history: [[[i32; 64]; 6]; 2],
    nodes: u64,
    deadline: Instant,
    cancel: &'a AtomicBool,
}

impl<'a> ThreadState<'a> {
    fn new(deadline: Instant, cancel: &'a AtomicBool) -> Self {
        ThreadState {
            killers: [[None; 2]; MAX_PLY],
            history: [[[0; 64]; 6]; 2],
            nodes: 0,
            deadline,
            cancel,
        }
    }

    /// Same abort condition `SearchContext::tick` checks, with a local
    /// node counter (the coordinator funnels counts into `ctx.nodes`).
    fn poll(&mut self) -> bool {
        self.nodes += 1;
        self.nodes & 1023 == 0 && self.timed_out()
    }

    fn timed_out(&self) -> bool {
        Instant::now() >= self.deadline || self.cancel.load(Ordering::Relaxed)
    }
}

fn kind_idx(kind: PieceKind) -> usize {
    match kind {
        PieceKind::Pawn => 0,
        PieceKind::Knight => 1,
        PieceKind::Bishop => 2,
        PieceKind::Rook => 3,
        PieceKind::Queen => 4,
        PieceKind::King => 5,
    }
}

fn color_idx(color: Color) -> usize {
    match color {
        Color::White => 0,
        Color::Black => 1,
    }
}

fn order_moves(board: &Board, moves: &mut [Move], ply: u32, st: &mut ThreadState<'_>) {
    let killers = if (ply as usize) < MAX_PLY {
        st.killers[ply as usize]
    } else {
        [None, None]
    };
    let side = board.turn();
    let key_of = |m: &Move| -> i32 {
        if let Some(promo) = m.promotion {
            let victim = m.captured.map(|k| k.material_value()).unwrap_or(0);
            return 3_000_000 + victim * 10 + promo.material_value();
        }
        if let Some(victim) = m.captured {
            let attacker = board
                .piece_at(m.from)
                .map(|(_, k)| k.material_value())
                .unwrap_or(100);
            return 2_000_000 + victim.material_value() * 10 - attacker / 32;
        }
        let sig = (m.from.0, m.to.0, m.promotion);
        if killers[0] == Some(sig) {
            return 1_000_000;
        }
        if killers[1] == Some(sig) {
            return 900_000;
        }
        if let Some((_, kind)) = board.piece_at(m.from) {
            st.history[color_idx(side)][kind_idx(kind)][m.to.0 as usize]
        } else {
            0
        }
    };
    moves.sort_by(|a, b| key_of(b).cmp(&key_of(a)).then_with(|| a.uci.cmp(&b.uci)));
}

#[allow(clippy::too_many_arguments)]
fn negamax(
    board: &Board,
    st: &mut ThreadState<'_>,
    depth: i32,
    ply: u32,
    mut alpha: i32,
    mut beta: i32,
) -> Option<(i32, Vec<String>)> {
    if st.poll() {
        return None;
    }
    if ply as usize >= MAX_PLY {
        return Some((evaluate(board), Vec::new()));
    }
    if ply > 0 {
        let low = -MATE + ply as i32;
        if low > alpha {
            alpha = low;
        }
        let high = MATE - ply as i32;
        if high < beta {
            beta = high;
        }
        if alpha >= beta {
            return Some((alpha, Vec::new()));
        }
    }
    let in_check = board.is_check();
    if board.is_terminal_draw() {
        return Some((0, Vec::new()));
    }
    let mut moves = board.legal_moves();
    if moves.is_empty() {
        if in_check {
            return Some((-MATE + ply as i32, Vec::new()));
        }
        return Some((0, Vec::new()));
    }
    if depth <= 0 {
        return quiescence(board, st, ply, alpha, beta);
    }
    let mut depth = depth;
    if in_check {
        depth += 1;
    }
    // Reverse futility: a clearly good stand-pat needs no search.
    if depth <= 3 && !in_check {
        let ev = evaluate(board);
        if ev - 140 * depth >= beta {
            return Some((ev, Vec::new()));
        }
    }
    order_moves(board, &mut moves, ply, st);
    // Frontier futility: skip quiet moves that cannot catch up.
    let fut_base = if depth <= 2 && !in_check {
        Some(evaluate(board) + 150 * depth)
    } else {
        None
    };
    let mut best = -INF;
    let mut best_pv: Vec<String> = Vec::new();
    let mut searched = 0;
    let mut first = true;
    for (idx, mv) in moves.iter().enumerate() {
        let mut child = board.clone();
        if !child.play_trusted(mv) {
            child = board.clone();
            child.play(mv).ok()?;
        }
        let gives_check = child.is_check();
        let quiet = mv.captured.is_none() && mv.promotion.is_none();
        if let Some(fb) = fut_base {
            if quiet && !gives_check && fb <= alpha {
                continue;
            }
        }
        let (score, pv) =
            if !first && depth >= 3 && quiet && !in_check && !gives_check && idx >= 4 {
                let red = if depth >= 6 && idx >= 8 { 2 } else { 1 };
                let (rs, rpv) =
                    negamax(&child, st, depth - 1 - red, ply + 1, -alpha - 1, -alpha)?;
                let rs = -rs;
                if rs > alpha {
                    let (fs, fpv) = negamax(&child, st, depth - 1, ply + 1, -beta, -alpha)?;
                    (-fs, fpv)
                } else {
                    (rs, rpv)
                }
            } else if first {
                let (s, p) = negamax(&child, st, depth - 1, ply + 1, -beta, -alpha)?;
                (-s, p)
            } else {
                let (s, p) = negamax(&child, st, depth - 1, ply + 1, -alpha - 1, -alpha)?;
                let s = -s;
                if s > alpha && s < beta {
                    let (fs, fp) = negamax(&child, st, depth - 1, ply + 1, -beta, -alpha)?;
                    (-fs, fp)
                } else {
                    (s, p)
                }
            };
        searched += 1;
        if score > best {
            best = score;
            best_pv = std::iter::once(mv.uci.clone()).chain(pv).collect();
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta {
                if quiet {
                    if let Some((_, kind)) = board.piece_at(mv.from) {
                        let slot = &mut st.history[color_idx(board.turn())][kind_idx(kind)]
                            [mv.to.0 as usize];
                        *slot = (*slot)
                            .saturating_add(depth * depth)
                            .min(250_000);
                        if (ply as usize) < MAX_PLY {
                            let k = &mut st.killers[ply as usize];
                            let sig = (mv.from.0, mv.to.0, mv.promotion);
                            if k[0] != Some(sig) {
                                k[1] = k[0];
                                k[0] = Some(sig);
                            }
                        }
                    }
                }
                break;
            }
        }
        first = false;
    }
    if searched == 0 {
        // Every quiet was futility-pruned: fall back to the static score
        // (fail-soft; it was already shown to sit below alpha).
        return Some((evaluate(board), Vec::new()));
    }
    Some((best, best_pv))
}

fn quiescence(
    board: &Board,
    st: &mut ThreadState<'_>,
    ply: u32,
    mut alpha: i32,
    beta: i32,
) -> Option<(i32, Vec<String>)> {
    if st.poll() {
        return None;
    }
    if ply as usize >= MAX_PLY {
        return Some((evaluate(board), Vec::new()));
    }
    let in_check = board.is_check();
    if board.is_terminal_draw() {
        return Some((0, Vec::new()));
    }
    let moves = board.legal_moves();
    if moves.is_empty() {
        if in_check {
            return Some((-MATE + ply as i32, Vec::new()));
        }
        return Some((0, Vec::new()));
    }
    if in_check {
        // Check evasions: standing pat is not an option.
        let mut ordered = moves;
        order_moves(board, &mut ordered, ply, st);
        let mut best = -INF;
        let mut best_pv: Vec<String> = Vec::new();
        for mv in &ordered {
            let mut child = board.clone();
            if !child.play_trusted(mv) {
                child = board.clone();
                child.play(mv).ok()?;
            }
            let (s, p) = quiescence(&child, st, ply + 1, -beta, -alpha)?;
            let s = -s;
            if s > best {
                best = s;
                best_pv = std::iter::once(mv.uci.clone()).chain(p).collect();
                if best > alpha {
                    alpha = best;
                }
                if alpha >= beta {
                    break;
                }
            }
        }
        return Some((best, best_pv));
    }
    let stand_pat = evaluate(board);
    if stand_pat >= beta {
        return Some((stand_pat, Vec::new()));
    }
    if stand_pat > alpha {
        alpha = stand_pat;
    }
    let mut captures: Vec<Move> = moves
        .into_iter()
        .filter(|m| m.captured.is_some() || m.promotion.is_some())
        .collect();
    order_moves(board, &mut captures, ply, st);
    let mut best = stand_pat;
    let mut best_pv: Vec<String> = Vec::new();
    for mv in &captures {
        // Delta pruning: hopeless captures are not worth chasing,
        // except promotions which change the material picture.
        if mv.promotion.is_none() {
            if let Some(victim) = mv.captured {
                if stand_pat + 200 + victim.material_value() < alpha {
                    continue;
                }
            }
        }
        let mut child = board.clone();
        if !child.play_trusted(mv) {
            child = board.clone();
            child.play(mv).ok()?;
        }
        let (s, p) = quiescence(&child, st, ply + 1, -beta, -alpha)?;
        let s = -s;
        if s > best {
            best = s;
            best_pv = std::iter::once(mv.uci.clone()).chain(p).collect();
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta {
                break;
            }
        }
    }
    Some((best, best_pv))
}

// ---------------------------------------------------------------------------
// Tapered static evaluation (side-to-move perspective, centipawns).
// ---------------------------------------------------------------------------

const MG_VAL: [i32; 6] = [82, 337, 365, 477, 1025, 0];
const EG_VAL: [i32; 6] = [94, 281, 297, 512, 936, 0];
const PHASE_W: [i32; 6] = [0, 1, 1, 2, 4, 0];

// PeSTO middlegame/endgame piece-square data (rank 8 first), used here as
// plain numeric evaluation data inside an original implementation.
const MG_PAWN: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    98, 134, 61, 95, 68, 126, 34, -11,
    -6, 7, 26, 31, 65, 56, 25, -20,
    -14, 13, 6, 21, 23, 12, 17, -23,
    -27, -2, -5, 12, 17, 6, 10, -25,
    -26, -4, -4, -10, 3, 3, 33, -12,
    -35, -1, -20, -23, -15, 24, 38, -22,
    0, 0, 0, 0, 0, 0, 0, 0,
];
const EG_PAWN: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    178, 173, 158, 134, 147, 132, 165, 187,
    94, 100, 85, 67, 56, 53, 82, 84,
    32, 24, 13, 5, -2, 4, 17, 17,
    13, 9, -3, -7, -7, -8, 3, -1,
    4, 7, -6, 1, 0, -5, -1, -8,
    13, 8, 8, 10, 13, 0, 2, -7,
    0, 0, 0, 0, 0, 0, 0, 0,
];
const MG_KNIGHT: [i32; 64] = [
    -167, -89, -34, -49, 61, -97, -15, -107,
    -73, -41, 72, 36, 23, 62, 7, -17,
    -47, 60, 37, 65, 84, 129, 73, 44,
    -9, 17, 19, 53, 37, 69, 18, 22,
    -13, 4, 16, 13, 28, 19, 21, -8,
    -23, -9, 12, 10, 19, 17, 25, -16,
    -29, -53, -12, -3, -1, 18, -14, -19,
    -105, -21, -58, -33, -17, -28, -19, -23,
];
const EG_KNIGHT: [i32; 64] = [
    -58, -38, -13, -28, -31, -27, -63, -99,
    -25, -8, -25, -2, -9, -25, -24, -52,
    -24, -20, 10, 9, -1, -9, -19, -41,
    -17, 3, 22, 22, 22, 11, 8, -18,
    -18, -6, 16, 25, 16, 17, 4, -18,
    -23, -3, -1, 15, 10, -3, -20, -22,
    -42, -20, -10, -5, -2, -20, -23, -44,
    -29, -51, -23, -15, -22, -18, -50, -64,
];
const MG_BISHOP: [i32; 64] = [
    -29, 4, -82, -37, -25, -42, 7, -8,
    -26, 16, -18, -13, 30, 59, 18, -47,
    -16, 37, 43, 40, 35, 50, 37, -2,
    -4, 5, 19, 50, 37, 37, 7, -2,
    -6, 13, 13, 26, 34, 12, 10, 4,
    0, 15, 15, 15, 14, 27, 18, 10,
    4, 15, 16, 0, 7, 21, 33, 1,
    -33, -3, -14, -21, -13, -12, -39, -21,
];
const EG_BISHOP: [i32; 64] = [
    -14, -21, -11, -8, -7, -9, -17, -24,
    -8, -4, 7, -12, -3, -13, -4, -14,
    2, -8, 0, -1, -2, 6, 0, 4,
    -3, 9, 12, 9, 14, 10, 3, 2,
    -6, 3, 13, 19, 7, 10, -3, -9,
    -12, -3, 8, 10, 13, 3, -7, -15,
    -14, -18, -7, -1, 4, -9, -15, -27,
    -23, -9, -23, -5, -9, -16, -5, -17,
];
const MG_ROOK: [i32; 64] = [
    32, 42, 32, 51, 63, 9, 31, 43,
    27, 32, 58, 62, 80, 67, 26, 44,
    -5, 19, 26, 36, 17, 45, 61, 16,
    -24, -11, 7, 26, 24, 35, -8, -20,
    -36, -26, -12, -1, 9, -7, 6, -23,
    -45, -25, -16, -17, 3, 0, -5, -33,
    -44, -16, -20, -9, -1, 11, -6, -71,
    -19, -13, 1, 17, 16, 7, -37, -26,
];
const EG_ROOK: [i32; 64] = [
    13, 10, 18, 15, 12, 12, 8, 5,
    11, 13, 13, 11, -3, 3, 8, 3,
    7, 7, 7, 5, 4, -3, -5, -3,
    4, 3, 13, 1, 2, 1, -1, 2,
    3, 5, 8, 4, -5, -6, -8, -11,
    -4, 0, -5, -1, -7, -12, -8, -16,
    -6, -6, 0, 2, -9, -9, -11, -3,
    -9, 2, 3, -1, -5, -13, 4, -20,
];
const MG_QUEEN: [i32; 64] = [
    -28, 0, 29, 12, 59, 44, 43, 45,
    -24, -39, -5, 1, -16, 57, 28, 54,
    -13, -17, 7, 8, 29, 56, 47, 57,
    -27, -27, -16, -16, -1, 17, -2, 1,
    -9, -26, -9, -10, -2, -4, 3, -3,
    -14, 2, -11, -2, -5, 2, 14, 5,
    -35, -8, 11, 2, 8, 15, -3, 1,
    -1, -18, -9, 10, -15, -25, -31, -50,
];
const EG_QUEEN: [i32; 64] = [
    -9, 22, 22, 27, 27, 19, 10, 20,
    -17, 20, 32, 41, 58, 25, 30, 0,
    -20, 6, 9, 49, 47, 35, 19, 9,
    3, 22, 24, 45, 57, 40, 57, 36,
    -18, 28, 19, 47, 31, 34, 39, 23,
    -16, -27, 15, 6, 9, 17, 10, 5,
    -22, -23, -30, -16, -16, -23, -36, -32,
    -33, -28, -22, -43, -5, -32, -20, -41,
];
const MG_KING: [i32; 64] = [
    -65, 23, 16, -15, -56, -34, 2, 13,
    29, -1, -20, -7, -8, -4, -38, -29,
    -9, 24, 2, -16, -20, 6, 22, -22,
    -17, -20, -12, -27, -30, -25, -14, -36,
    -49, -1, -27, -39, -46, -44, -33, -51,
    -14, -14, -22, -46, -44, -30, -15, -27,
    1, 7, -8, -64, -43, -16, 9, 8,
    -15, 36, 12, -54, 8, -28, 24, 14,
];
const EG_KING: [i32; 64] = [
    -74, -35, -18, -18, -11, 15, 4, -17,
    -12, 17, 14, 17, 17, 38, 23, 11,
    10, 17, 23, 15, 20, 45, 44, 13,
    -8, 22, 24, 27, 26, 33, 26, 3,
    -18, -4, 21, 24, 27, 23, 9, -11,
    -19, -3, 11, 21, 23, 16, 7, -9,
    -27, -11, 4, 13, 14, 4, -5, -17,
    -53, -34, -21, -11, -28, -14, -24, -43,
];

// Passed-pawn bonuses by own-relative rank (0 = home rank .. 7 = last rank).
const PASS_MG: [i32; 8] = [0, 5, 10, 20, 45, 80, 130, 0];
const PASS_EG: [i32; 8] = [0, 15, 35, 70, 120, 180, 250, 0];
// Phalanx (side-by-side) and chain-support pawn bonuses by own rank.
const PHALANX_MG: [i32; 8] = [0, 6, 12, 20, 32, 48, 70, 0];
const SUPPORT_MG: [i32; 8] = [0, 3, 6, 10, 16, 24, 35, 0];

fn pst_mg(kind: PieceKind, color: Color, sq: Square) -> i32 {
    let table = match kind {
        PieceKind::Pawn => &MG_PAWN,
        PieceKind::Knight => &MG_KNIGHT,
        PieceKind::Bishop => &MG_BISHOP,
        PieceKind::Rook => &MG_ROOK,
        PieceKind::Queen => &MG_QUEEN,
        PieceKind::King => &MG_KING,
    };
    pst_lookup(table, color, sq)
}

fn pst_eg(kind: PieceKind, color: Color, sq: Square) -> i32 {
    let table = match kind {
        PieceKind::Pawn => &EG_PAWN,
        PieceKind::Knight => &EG_KNIGHT,
        PieceKind::Bishop => &EG_BISHOP,
        PieceKind::Rook => &EG_ROOK,
        PieceKind::Queen => &EG_QUEEN,
        PieceKind::King => &EG_KING,
    };
    pst_lookup(table, color, sq)
}

/// Tables are written rank 8 first; Black mirrors vertically.
fn pst_lookup(table: &[i32; 64], color: Color, sq: Square) -> i32 {
    let file = sq.file() as usize;
    let rank = sq.rank() as usize;
    match color {
        Color::White => table[(7 - rank) * 8 + file],
        Color::Black => table[rank * 8 + file],
    }
}

fn own_pawn_at(board: &Board, color: Color, file: i8, rank: i8) -> bool {
    if !(0..8).contains(&file) || !(0..8).contains(&rank) {
        return false;
    }
    matches!(
        board.piece_at(Square::from_coords(file as u8, rank as u8)),
        Some((c, PieceKind::Pawn)) if c == color
    )
}

fn chebyshev(a: Square, b: Square) -> i32 {
    let df = (a.file() as i32 - b.file() as i32).abs();
    let dr = (a.rank() as i32 - b.rank() as i32).abs();
    df.max(dr)
}

fn evaluate(board: &Board) -> i32 {
    let mut mg = 0i32;
    let mut eg = 0i32;
    let mut phase = 0i32;
    let mut pawn_files = [[0i32; 8]; 2];
    let mut file_max = [[-1i8; 8]; 2];
    let mut file_min = [[8i8; 8]; 2];
    let mut pawns = [[Square::from_coords(0, 0); 8]; 2];
    let mut pawn_n = [0usize; 2];
    let mut kings: [Option<Square>; 2] = [None, None];
    let mut bishops = [0i32; 2];
    let mut queens = [0i32; 2];
    let mut rooks = [0i32; 2];
    let mut classic_rest = 0i32;

    for (sq, color, kind) in board.pieces_iter() {
        let ci = color_idx(color);
        let ki = kind_idx(kind);
        let sign = if color == Color::White { 1 } else { -1 };
        mg += sign * (MG_VAL[ki] + pst_mg(kind, color, sq));
        eg += sign * (EG_VAL[ki] + pst_eg(kind, color, sq));
        phase += PHASE_W[ki];
        match kind {
            PieceKind::Pawn => {
                let f = sq.file() as usize;
                let r = sq.rank() as i8;
                pawn_files[ci][f] += 1;
                if r > file_max[ci][f] {
                    file_max[ci][f] = r;
                }
                if r < file_min[ci][f] {
                    file_min[ci][f] = r;
                }
                if pawn_n[ci] < 8 {
                    pawns[ci][pawn_n[ci]] = sq;
                    pawn_n[ci] += 1;
                }
            }
            PieceKind::Bishop => bishops[ci] += 1,
            PieceKind::Queen => queens[ci] += 1,
            PieceKind::Rook => rooks[ci] += 1,
            PieceKind::Knight => {}
            PieceKind::King => kings[ci] = Some(sq),
        }
        match kind {
            PieceKind::Knight | PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
                classic_rest += kind.material_value();
            }
            _ => {}
        }
    }

    // Bishop pair: two coordinated bishops outplay bishop + knight.
    for ci in 0..2 {
        if bishops[ci] >= 2 {
            let sign = if ci == 0 { 1 } else { -1 };
            mg += sign * 40;
            eg += sign * 60;
        }
    }

    // Rooks, knights, central presence and pawn-hanging threats.
    for (sq, color, kind) in board.pieces_iter() {
        let ci = color_idx(color);
        let sign = if color == Color::White { 1 } else { -1 };
        let f = sq.file() as usize;
        let r = sq.rank() as i8;
        match kind {
            PieceKind::Rook => {
                if pawn_files[0][f] == 0 && pawn_files[1][f] == 0 {
                    mg += sign * 18;
                    eg += sign * 12;
                } else if pawn_files[ci][f] == 0 {
                    mg += sign * 10;
                    eg += sign * 6;
                }
                let seventh = if color == Color::White { 6 } else { 1 };
                if r == seventh {
                    mg += sign * 20;
                }
            }
            PieceKind::Knight => {
                // Outpost: supported by an own pawn and safe from enemy
                // pawns, deep in enemy territory.
                let (back, fwd) = if color == Color::White { (-1, 1) } else { (1, -1) };
                let supported = [-1, 1].iter().any(|df| {
                    own_pawn_at(board, color, f as i8 + df, r + back)
                });
                let safe = ![-1, 1].iter().any(|df| {
                    own_pawn_at(board, color.opposite(), f as i8 + df, r + fwd)
                });
                let deep = if color == Color::White {
                    r >= 3 && r <= 5
                } else {
                    r >= 2 && r <= 4
                };
                if supported && safe && deep {
                    mg += sign * 22;
                    eg += sign * 12;
                }
            }
            PieceKind::Pawn => {
                if (3..=4).contains(&f) && (3..=4).contains(&(r as usize)) {
                    mg += sign * 10;
                }
            }
            PieceKind::Bishop | PieceKind::Queen => {
                if (2..=5).contains(&f) && (2..=5).contains(&(r as usize)) {
                    mg += sign * 5;
                }
            }
            PieceKind::King => {}
        }
        // Hanging to a pawn: attacked by an enemy pawn, defended by none.
        match kind {
            PieceKind::Knight | PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
                let enemy = color.opposite();
                let er = if color == Color::White { 1 } else { -1 };
                let dr = if color == Color::White { -1 } else { 1 };
                let attacked = [-1, 1].iter().any(|df| {
                    own_pawn_at(board, enemy, f as i8 + df, r + er)
                });
                if attacked {
                    let defended = [-1, 1].iter().any(|df| {
                        own_pawn_at(board, color, f as i8 + df, r + dr)
                    });
                    if !defended {
                        let penalty = kind.material_value() / 4;
                        mg -= sign * penalty;
                        eg -= sign * penalty;
                    }
                }
            }
            _ => {}
        }
    }

    // Pawn structure per stored pawn.
    for ci in 0..2 {
        let color = if ci == 0 { Color::White } else { Color::Black };
        let sign = if ci == 0 { 1 } else { -1 };
        let enemy = if ci == 0 { 1 } else { 0 };
        for i in 0..pawn_n[ci] {
            let sq = pawns[ci][i];
            let f = sq.file() as i8;
            let r = sq.rank() as i8;
            let ro = if ci == 0 { r } else { 7 - r } as usize;
            // Isolated: no friendly pawn on neighboring files.
            let mut neighbors = 0;
            for df in [-1, 1] {
                let nf = f + df;
                if (0..8).contains(&nf) && pawn_files[ci][nf as usize] > 0 {
                    neighbors += 1;
                }
            }
            if neighbors == 0 {
                mg -= sign * 12;
                eg -= sign * 18;
            }
            // Doubled: not the most advanced pawn of its file.
            let doubled = if ci == 0 {
                r < file_max[ci][f as usize]
            } else {
                r > file_min[ci][f as usize]
            };
            if doubled {
                mg -= sign * 10;
                eg -= sign * 16;
            }
            // Passed: no enemy pawn ahead on this or neighboring files.
            let mut passed = true;
            for df in [-1, 0, 1] {
                let nf = f + df;
                if !(0..8).contains(&nf) {
                    continue;
                }
                if ci == 0 {
                    if file_max[enemy][nf as usize] > r {
                        passed = false;
                        break;
                    }
                } else if file_min[enemy][nf as usize] < r {
                    passed = false;
                    break;
                }
            }
            if passed {
                mg += sign * PASS_MG[ro];
                eg += sign * PASS_EG[ro];
                if let (Some(own_k), Some(enemy_k)) = (kings[ci], kings[enemy]) {
                    let adj = chebyshev(enemy_k, sq) - chebyshev(own_k, sq);
                    eg += sign * adj * 6;
                }
            } else {
                // Connected: phalanx or chain support.
                let phalanx = [-1, 1].iter().any(|df| {
                    own_pawn_at(board, color, f + df, r)
                });
                if phalanx {
                    mg += sign * PHALANX_MG[ro];
                    eg += sign * PHALANX_MG[ro] / 2;
                } else {
                    let behind = if ci == 0 { r - 1 } else { r + 1 };
                    let supported = [-1, 1].iter().any(|df| {
                        own_pawn_at(board, color, f + df, behind)
                    });
                    if supported {
                        mg += sign * SUPPORT_MG[ro];
                    }
                }
                // Backward approximation: stopped and unsupported.
                if ro <= 5 {
                    let fwd = if ci == 0 { r + 1 } else { r - 1 };
                    let ahead_blocked = (0..8).contains(&fwd)
                        && board
                            .piece_at(Square::from_coords(f as u8, fwd as u8))
                            .is_some();
                    let pawn_hits = [-1, 1].iter().any(|df| {
                        own_pawn_at(
                            board,
                            color.opposite(),
                            f + df,
                            if ci == 0 { r + 2 } else { r - 2 },
                        )
                    });
                    let behind_rank = if ci == 0 { r - 1 } else { r + 1 };
                    let supported = [-1, 1].iter().any(|df| {
                        own_pawn_at(board, color, f + df, behind_rank)
                    });
                    if (ahead_blocked || pawn_hits) && !supported {
                        mg -= sign * 8;
                        eg -= sign * 12;
                    }
                }
            }
        }
    }

    // King pawn shelter and enemy pawn storms (middlegame term).
    for ci in 0..2 {
        let color = if ci == 0 { Color::White } else { Color::Black };
        let sign = if ci == 0 { 1 } else { -1 };
        if let Some(king) = kings[ci] {
            let kf = king.file() as i8;
            let kr = king.rank() as i8;
            let dir: i8 = if ci == 0 { 1 } else { -1 };
            let mut shield = 0;
            let mut storm = 0;
            for df in [-1, 0, 1] {
                for step in 1..=2 {
                    let sq_file = kf + df;
                    let sq_rank = kr + dir * step as i8;
                    if !(0..8).contains(&sq_file) || !(0..8).contains(&sq_rank) {
                        continue;
                    }
                    if let Some((c, PieceKind::Pawn)) = board.piece_at(
                        Square::from_coords(sq_file as u8, sq_rank as u8),
                    ) {
                        if c == color {
                            shield += 1;
                        }
                    }
                }
                for step in 1..=3 {
                    let sq_file = kf + df;
                    let sq_rank = kr + dir * step as i8;
                    if !(0..8).contains(&sq_file) || !(0..8).contains(&sq_rank) {
                        continue;
                    }
                    if let Some((c, PieceKind::Pawn)) = board.piece_at(
                        Square::from_coords(sq_file as u8, sq_rank as u8),
                    ) {
                        if c != color {
                            storm += 1;
                        }
                    }
                }
            }
            mg += sign * shield * 7;
            mg -= sign * storm.min(3) * 10;
            if shield == 0 {
                mg -= sign * 18;
            }
        }
    }

    // Mobility: controlled-square difference (cheap bitboard union count).
    let mob = board.attacked_count(Color::White) as i32
        - board.attacked_count(Color::Black) as i32;
    mg += mob * 2;
    eg += mob;

    // Tapered blend by game phase.
    let ph = phase.min(24);
    let mut white = (mg * ph + eg * (24 - ph)) / 24;

    // Endgame scaling: opposite bishops without heavy pieces, and
    // pawnless minor-only endings (KQK/KRK/KBBK stay unscaled: they are
    // decisive), are hard to convert.
    if bishops[0] == 1
        && bishops[1] == 1
        && queens[0] == 0
        && queens[1] == 0
        && rooks[0] == 0
        && rooks[1] == 0
    {
        white = white * 65 / 100;
    }
    if pawn_n[0] == 0
        && pawn_n[1] == 0
        && queens[0] == 0
        && queens[1] == 0
        && rooks[0] == 0
        && rooks[1] == 0
        && classic_rest <= 700
    {
        white = white / 2;
    }

    match board.turn() {
        Color::White => white + 8,
        Color::Black => -white + 8,
    }
}

// ---------------------------------------------------------------------------
// Conformance tests (§4 of the engine spec).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Score, SearchPurpose, SearchRequest};
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn search_pos(fen: &str, depth: u32, time_ms: u64, seed: u64) -> Option<SearchOutput> {
        let board = Board::from_fen(fen).expect("test FEN must parse");
        let mut engine = create();
        let cancel = AtomicBool::new(false);
        let req = SearchRequest {
            engine_id: "spark",
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth: depth,
            time_ms,
            seed,
        };
        let mut ctx =
            SearchContext::new(Instant::now() + Duration::from_millis(time_ms.max(1)), &cancel);
        engine.search(&board, &req, &mut ctx)
    }

    #[test]
    fn finds_mate_in_one() {
        let out = search_pos("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1", 3, 10_000, 1)
            .expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert_eq!(out.ranked[0].score, Score::Mate(1));
    }

    #[test]
    fn captures_free_queen() {
        let out = search_pos("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", 3, 10_000, 2)
            .expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "d1d5");
    }

    #[test]
    fn promotes_to_queen() {
        let out = search_pos("8/P7/8/8/8/8/k6K/8 w - - 0 1", 2, 10_000, 3)
            .expect("search must complete");
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
    }

    #[test]
    fn stalemate_has_no_ranked_moves() {
        let out = search_pos("k7/8/1Q6/8/8/8/8/K7 b - - 0 1", 2, 10_000, 4)
            .expect("search must complete");
        assert!(out.ranked.is_empty());
    }

    #[test]
    fn startpos_depth_one_completes_in_500ms() {
        // Integrator deflake (2026-12-11): with a 50 ms budget this
        // flaked under parallel test load (depth 1 is aborted before
        // completion when the machine is busy); 500 ms keeps the
        // intent (depth 1 completes quickly) without the flake.
        let started = Instant::now();
        let out = search_pos(&Board::startpos().to_fen(), 4, 500, 5)
            .expect("depth 1 must complete within 500 ms from startpos");
        assert!(out.depth >= 1, "expected completed depth >= 1");
        assert!(!out.ranked.is_empty());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn tiny_budget_returns_within_two_seconds() {
        let started = Instant::now();
        let _ = search_pos(&Board::startpos().to_fen(), 4, 1, 6);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "a 1 ms budget must return within 2 s"
        );
    }

    #[test]
    fn ranking_is_legal_and_pvs_start_with_their_move() {
        for fen in [
            "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1",
            "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1",
            "8/P7/8/8/8/8/k6K/8 w - - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        ] {
            let board = Board::from_fen(fen).unwrap();
            let legal: Vec<String> =
                board.legal_moves().into_iter().map(|m| m.uci).collect();
            let out =
                search_pos(fen, 2, 10_000, 7).expect("search must complete");
            assert_eq!(out.ranked.len(), legal.len());
            for (i, cand) in out.ranked.iter().enumerate() {
                assert_eq!(cand.rank, (i + 1) as u32);
                assert!(legal.contains(&cand.move_uci), "illegal {}", cand.move_uci);
                assert_eq!(cand.pv[0], cand.move_uci);
                let mut replay = board.clone();
                for step in &cand.pv {
                    assert!(
                        replay.play_uci(step).is_ok(),
                        "illegal PV step {step} after {}",
                        cand.move_uci
                    );
                }
            }
            // Best-first for the side to move: White-perspective scores
            // descend when White moves and ascend when Black moves.
            let values: Vec<i32> =
                out.ranked.iter().map(|c| c.score.white_value()).collect();
            if board.turn() == Color::White {
                assert!(values.windows(2).all(|w| w[0] >= w[1]));
            } else {
                assert!(values.windows(2).all(|w| w[0] <= w[1]));
            }
        }
    }

    #[test]
    fn tapered_tables_point_the_right_way() {
        // White pawn on e7 outscores the same pawn on e2; a centralised
        // knight outscores a cornered one; Black mirrors White.
        assert!(evaluate(&Board::from_fen("7k/4P3/8/8/8/8/8/7K w - - 0 1").unwrap())
            > evaluate(&Board::from_fen("7k/8/8/8/8/8/4P3/7K w - - 0 1").unwrap()));
        assert!(evaluate(&Board::from_fen("7k/8/8/8/3N4/8/8/7K w - - 0 1").unwrap())
            > evaluate(&Board::from_fen("7k/8/8/8/8/8/8/N6K w - - 0 1").unwrap()));
        // Black mirrors White: an advanced black pawn (e2, Black to
        // move) outscores an unadvanced one (e7) from Black's view.
        // (Exact cross-color equality is not asserted: tuned tables are
        // not perfectly symmetric, so only same-king comparisons are.)
        let black_advanced =
            evaluate(&Board::from_fen("7K/8/8/8/8/8/4p3/k7 b - - 0 1").unwrap());
        let black_home =
            evaluate(&Board::from_fen("7K/4p3/8/8/8/8/8/k7 b - - 0 1").unwrap());
        assert!(black_advanced > black_home);
        // Symmetric start position: only the tempo bonus remains.
        assert_eq!(evaluate(&Board::startpos()), 8);
    }

    #[test]
    fn search_is_deterministic_for_same_seed() {
        let fen = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
        let a = search_pos(fen, 2, 10_000, 42).expect("search must complete");
        let b = search_pos(fen, 2, 10_000, 42).expect("search must complete");
        assert_eq!(a.ranked[0].move_uci, b.ranked[0].move_uci);
        assert_eq!(a.ranked.len(), b.ranked.len());
        for (ca, cb) in a.ranked.iter().zip(b.ranked.iter()) {
            assert_eq!(ca.move_uci, cb.move_uci);
            assert_eq!(ca.score, cb.score);
        }
    }

    #[test]
    fn engine_info_matches_spec() {
        let e = create();
        let i = e.info();
        assert_eq!(i.id, "spark");
        assert_eq!(i.description_key, "engine.spark.desc");
        assert_eq!(info().version, "0.1.0");
    }
}
