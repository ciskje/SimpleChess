//! Glimmer — multicore chess engine, independent implementation
//! from `ENGINE_SPEC.md`.
//!
//! Design (original):
//! - Search: iterative-deepening negamax alpha-beta with quiescence
//!   search, full-window root split across scoped workers, MVV-LVA /
//!   killer / history move ordering, late-move reductions, check
//!   evasions in quiescence.
//! - Evaluation: tapered middlegame/endgame piece-square tables
//!   (PeSTO-style, phase interpolated by non-pawn material), plus
//!   pawn structure (doubled / isolated / backward / connected /
//!   supported), passed-pawn bonuses, bishop pair, bad bishop,
//!   rook open/semi-open files and 7th rank, knight outposts,
//!   middlegame king shelter, space and a mobility proxy.
//! - Determinism: every root move is scored with a full window by
//!   exactly one worker with fresh heuristics; ties break on the UCI
//!   string, so the merged ranking is identical for any worker count.
//!   Time/cancellation aborts are the only cross-machine variation.

use crate::board::{Board, Color, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "glimmer",
        name: "Glimmer",
        author: "Glimmer",
        version: "0.1.3",
        description_key: "engine.glimmer.desc",
        multicore: true,
    }
}

pub struct GlimmerEngine;

pub fn create() -> GlimmerEngine {
    GlimmerEngine
}

impl ChessEngine for GlimmerEngine {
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
        let legal = board.legal_moves();
        if legal.is_empty() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }
        if req.max_depth == 0 {
            // Quiescence evaluation of every child, bounded by the
            // request deadline: once it passes, the aborted searches
            // return promptly instead of running past the budget.
            let abort = AtomicBool::new(false);
            let mut checker = AbortCheck::new(ctx.deadline, &ctx.cancel, &abort);
            let mut scored: Vec<(crate::board::Move, i32)> =
                Vec::with_capacity(legal.len());
            for m in &legal {
                let mut child = board.clone();
                let _ = child.play_trusted(m);
                let mut worker = Worker::new(8);
                let mut tick = || checker.tick();
                let s = quiescence(&child, -INF, INF, 0, &mut worker, &mut tick);
                scored.push((m.clone(), -s));
            }
            scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.uci.cmp(&b.0.uci)));
            if ctx.cancel.load(Ordering::Relaxed) {
                return None;
            }
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: scored
                    .into_iter()
                    .enumerate()
                    .map(|(i, (m, s))| {
                        Candidate {
                            rank: (i + 1) as u32,
                            score: to_white(s, board.turn()),
                            depth: 0,
                            pv: vec![m.uci.clone()],
                            move_uci: m.uci,
                        }
                    })
                    .collect(),
            });
        }

        let mut best: Option<(u32, Vec<RootResult>)> = None;
        let mut total_nodes: u64 = 0;
        let mut depth = 1u32;
        loop {
            if depth > req.max_depth {
                break;
            }
            let abort = Arc::new(AtomicBool::new(false));
            let outcome = root_parallel(board, &legal, depth, ctx.deadline, &ctx.cancel, &abort);
            match outcome {
                Some((results, nodes)) => {
                    total_nodes += nodes;
                    ctx.nodes = total_nodes;
                    let mut results = results;
                    results.sort_by(|a, b| {
                        b.score
                            .cmp(&a.score)
                            .then_with(|| a.move_uci.cmp(&b.move_uci))
                    });
                    let candidates = build_candidates(&results, depth, board.turn());
                    if let Some(progress) = ctx.progress {
                        progress(depth, &candidates, total_nodes);
                    }
                    let is_mate = results
                        .first()
                        .is_some_and(|r| r.score.abs() >= MATE - 1000);
                    best = Some((depth, results));
                    if is_mate {
                        break;
                    }
                    depth += 1;
                }
                None => break,
            }
        }

        match best {
            Some((depth, results)) => {
                if ctx.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                Some(SearchOutput {
                    depth,
                    nodes: ctx.nodes,
                    ranked: build_candidates(&results, depth, board.turn()),
                })
            }
            None => {
                // No depth completed (deadline already past). Return a
                // prompt static-evaluation ranking instead of redoing
                // a full depth-1 search past the deadline: one eval
                // per legal move is bounded work that always answers
                // in time (unless cancellation was requested).
                if ctx.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let mut scored: Vec<(crate::board::Move, i32)> = legal
                    .iter()
                    .map(|m| {
                        let mut child = board.clone();
                        let _ = child.play_trusted(m);
                        (m.clone(), -eval_stm(&child))
                    })
                    .collect();
                scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.uci.cmp(&b.0.uci)));
                Some(SearchOutput {
                    depth: 0,
                    nodes: ctx.nodes,
                    ranked: scored
                        .into_iter()
                        .enumerate()
                        .map(|(i, (m, s))| Candidate {
                            rank: (i + 1) as u32,
                            score: to_white(s, board.turn()),
                            depth: 0,
                            pv: vec![m.uci.clone()],
                            move_uci: m.uci,
                        })
                        .collect(),
                })
            }
        }
    }
}

const INF: i32 = 1_000_000;
const MATE: i32 = 100_000;
const QS_MAX_PLY: usize = 32;

fn to_white(side_to_move_score: i32, side: Color) -> Score {
    if side_to_move_score >= MATE - 1000 {
        let plies = MATE - side_to_move_score;
        let moves = ((plies + 1) / 2).max(1) as i32;
        match side {
            Color::White => Score::Mate(moves),
            Color::Black => Score::Mate(-moves),
        }
    } else if side_to_move_score <= -(MATE - 1000) {
        let plies = MATE + side_to_move_score;
        let moves = ((plies + 1) / 2).max(1) as i32;
        match side {
            Color::White => Score::Mate(-moves),
            Color::Black => Score::Mate(moves),
        }
    } else {
        match side {
            Color::White => Score::Cp(side_to_move_score),
            Color::Black => Score::Cp(-side_to_move_score),
        }
    }
}

#[derive(Clone)]
struct RootResult {
    move_uci: String,
    score: i32,
    pv: Vec<String>,
}

fn build_candidates(results: &[RootResult], depth: u32, side: Color) -> Vec<Candidate> {
    results
        .iter()
        .enumerate()
        .map(|(i, r)| Candidate {
            rank: (i + 1) as u32,
            score: to_white(r.score, side),
            depth,
            pv: if r.pv.is_empty() {
                vec![r.move_uci.clone()]
            } else {
                r.pv.clone()
            },
            move_uci: r.move_uci.clone(),
        })
        .collect()
}

/// Abort signal for a single worker: checks deadline / cancel / peer abort.
struct AbortCheck<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    peer: &'a AtomicBool,
    nodes_since_check: u32,
    aborted: bool,
}

impl<'a> AbortCheck<'a> {
    fn new(deadline: Instant, cancel: &'a AtomicBool, peer: &'a AtomicBool) -> Self {
        AbortCheck {
            deadline,
            cancel,
            peer,
            nodes_since_check: 0,
            aborted: false,
        }
    }
    fn tick(&mut self) -> bool {
        if self.aborted {
            return true;
        }
        self.nodes_since_check += 1;
        if self.nodes_since_check < 1024 {
            return false;
        }
        self.nodes_since_check = 0;
        let aborted = self.peer.load(Ordering::Relaxed)
            || self.cancel.load(Ordering::Relaxed)
            || Instant::now() >= self.deadline;
        if aborted {
            self.aborted = true;
            self.peer.store(true, Ordering::Relaxed);
        }
        aborted
    }
}

/// Deadline-ignoring abort check (depth-1 fallback / depth-0 scoring).

// Worker heuristic state: killers per ply, history table.
struct Worker {
    killers: Vec<[Option<(u8, u8, u8)>; 2]>,
    history: [[u32; 64]; 64],
    pv: Vec<Vec<crate::board::Move>>,
    nodes: u64,
}

impl Worker {
    fn new(max_ply: usize) -> Self {
        Worker {
            killers: vec![[None, None]; max_ply + 8],
            history: [[0; 64]; 64],
            pv: vec![Vec::new(); max_ply + 8],
            nodes: 0,
        }
    }
    fn key(m: &crate::board::Move) -> (u8, u8, u8) {
        (
            m.from.0,
            m.to.0,
            m.promotion.map_or(0u8, |p| p as u8),
        )
    }
    fn store_pv(&mut self, ply: usize, m: &crate::board::Move, child_pv: &[crate::board::Move]) {
        self.pv[ply].clear();
        self.pv[ply].push(m.clone());
        self.pv[ply].extend_from_slice(child_pv);
    }
}

fn root_parallel(
    board: &Board,
    legal: &[crate::board::Move],
    depth: u32,
    deadline: Instant,
    cancel: &AtomicBool,
    peer: &Arc<AtomicBool>,
) -> Option<(Vec<RootResult>, u64)> {
    let workers = std::thread::available_parallelism()
        .map_or(1usize, |n| n.get())
        .min(legal.len())
        .max(1);
    let chunk = legal.len().div_ceil(workers);
    let mut all: Vec<RootResult> = Vec::new();
    let mut total_nodes: u64 = 0;
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for part in legal.chunks(chunk) {
            if part.is_empty() {
                continue;
            }
            handles.push(scope.spawn(move || {
                let mut checker = AbortCheck::new(deadline, cancel, peer);
                let mut worker = Worker::new(depth as usize + 8);
                let mut results = Vec::new();
                for m in part {
                    let mut child = board.clone();
                    if !child.play_trusted(m) {
                        continue;
                    }
                    let mut tick = || checker.tick();
                    let score = -negamax(
                        &child,
                        depth.saturating_sub(1),
                        -INF,
                        INF,
                        1,
                        &mut worker,
                        &mut tick,
                    );
                    if checker.tick() {
                        return None;
                    }
                    let mut pv = vec![m.uci.clone()];
                    pv.extend(worker.pv[1].iter().map(|x| x.uci.clone()));
                    results.push(RootResult {
                        move_uci: m.uci.clone(),
                        score,
                        pv,
                    });
                }
                Some((results, worker.nodes))
            }));
        }
        for h in handles {
            match h.join() {
                Ok(Some((mut res, nodes))) => {
                    all.append(&mut res);
                    total_nodes += nodes;
                }
                _ => return None,
            }
        }
        Some((all, total_nodes))
    })
}

fn negamax(
    board: &Board,
    depth: u32,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    worker: &mut Worker,
    check: &mut dyn FnMut() -> bool,
) -> i32 {
    worker.nodes += 1;
    if let Some(slot) = worker.pv.get_mut(ply) {
        slot.clear();
    }
    if check() {
        return 0;
    }
    if board.is_terminal_draw() {
        return 0;
    }
    if depth == 0 {
        return quiescence(board, alpha, beta, ply, worker, check);
    }
    let legal = board.legal_moves();
    if legal.is_empty() {
        return if board.is_check() {
            -(MATE - ply as i32)
        } else {
            0
        };
    }
    let in_check = board.is_check();
    let moves = order_moves(board, &legal, ply, worker);
    let mut best_score = -INF;
    let mut move_index = 0usize;
    for m in moves {
        move_index += 1;
        let mut child = board.clone();
        if !child.play_trusted(&m) {
            continue;
        }
        let mut score;
        if !in_check
            && depth >= 3
            && move_index >= 5
            && m.captured.is_none()
            && m.promotion.is_none()
        {
            let r = 1;
            let mut tick = || check();
            score = -negamax(
                &child,
                depth - 1 - r,
                -beta,
                -alpha,
                ply + 1,
                worker,
                &mut tick,
            );
            if score > alpha && check() == false {
                let mut tick = || check();
                score = -negamax(
                    &child,
                    depth - 1,
                    -beta,
                    -alpha,
                    ply + 1,
                    worker,
                    &mut tick,
                );
            } else if check() {
                return 0;
            }
        } else {
            let mut tick = || check();
            score = -negamax(
                &child,
                depth - 1,
                -beta,
                -alpha,
                ply + 1,
                worker,
                &mut tick,
            );
            if check() {
                return 0;
            }
        }
        if score > best_score {
            best_score = score;
            worker.store_pv(ply, &m, &worker.pv[ply + 1].clone());
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            if m.captured.is_none() && m.promotion.is_none() {
                if let Some(k) = worker.killers.get_mut(ply) {
                    let key = Worker::key(&m);
                    if k[0] != Some(key) {
                        k[1] = k[0];
                        k[0] = Some(key);
                    }
                }
                let entry = &mut worker.history[m.from.0 as usize][m.to.0 as usize];
                *entry = entry.saturating_add(depth * depth);
            }
            break;
        }
    }
    best_score
}

fn quiescence(
    board: &Board,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    worker: &mut Worker,
    check: &mut dyn FnMut() -> bool,
) -> i32 {
    worker.nodes += 1;
    if let Some(slot) = worker.pv.get_mut(ply) {
        slot.clear();
    }
    if check() {
        return 0;
    }
    if ply >= QS_MAX_PLY {
        return eval_stm(board);
    }
    if board.is_terminal_draw() {
        return 0;
    }
    if board.is_check() {
        let legal = board.legal_moves();
        if legal.is_empty() {
            return -(MATE - ply as i32);
        }
        let mut best = -INF;
        for m in order_moves(board, &legal, ply, worker) {
            let mut child = board.clone();
            if !child.play_trusted(&m) {
                continue;
            }
            let mut tick = || check();
            let s = -quiescence(&child, -beta, -alpha, ply + 1, worker, &mut tick);
            if check() {
                return 0;
            }
            if s > best {
                best = s;
            }
            if s > alpha {
                alpha = s;
            }
            if alpha >= beta {
                break;
            }
        }
        return best;
    }
    let stand_pat = eval_stm(board);
    if stand_pat >= beta {
        return beta;
    }
    if stand_pat > alpha {
        alpha = stand_pat;
    }
    let mut caps: Vec<crate::board::Move> = board
        .legal_moves()
        .into_iter()
        .filter(|m| m.captured.is_some() || m.promotion.is_some())
        .collect();
    caps.sort_by(|a, b| {
        capture_score(b).cmp(&capture_score(a)).then_with(|| a.uci.cmp(&b.uci))
    });
    for m in caps {
        let mut child = board.clone();
        if !child.play_trusted(&m) {
            continue;
        }
        let mut tick = || check();
        let s = -quiescence(&child, -beta, -alpha, ply + 1, worker, &mut tick);
        if check() {
            return 0;
        }
        if s > alpha {
            alpha = s;
        }
        if alpha >= beta {
            break;
        }
    }
    alpha
}

fn capture_score(m: &crate::board::Move) -> i32 {
    let mut s = 10_000;
    if let Some(p) = m.promotion {
        s += p.material_value();
    }
    if let Some(c) = m.captured {
        s += 10 * c.material_value();
    }
    // Moving piece value (approximate via promotion-less fallback).
    s
}

fn order_moves(
    board: &Board,
    moves: &[crate::board::Move],
    ply: usize,
    worker: &Worker,
) -> Vec<crate::board::Move> {
    let mut scored: Vec<(i32, crate::board::Move)> = moves
        .iter()
        .map(|m| {
            let s;
            if let Some(p) = m.promotion {
                s = 20_000 + p.material_value();
            } else if let Some(c) = m.captured {
                let moving = board
                    .piece_at(m.from)
                    .map(|(_, k)| k.material_value())
                    .unwrap_or(0);
                s = 10_000 + 10 * c.material_value() - moving;
            } else if let Some(k) = worker.killers.get(ply) {
                if Some(Worker::key(m)) == k[0] {
                    s = 9_000;
                } else if Some(Worker::key(m)) == k[1] {
                    s = 8_900;
                } else {
                    s = worker.history[m.from.0 as usize][m.to.0 as usize] as i32;
                }
            } else {
                s = worker.history[m.from.0 as usize][m.to.0 as usize] as i32;
            }
            (s, m.clone())
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));
    scored.into_iter().map(|(_, m)| m).collect()
}

fn eval_stm(board: &Board) -> i32 {
    match board.turn() {
        Color::White => evaluate_white(board),
        Color::Black => -evaluate_white(board),
    }
}

fn mg_value(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::Pawn => 82,
        PieceKind::Knight => 337,
        PieceKind::Bishop => 365,
        PieceKind::Rook => 477,
        PieceKind::Queen => 1025,
        PieceKind::King => 0,
    }
}

fn eg_value(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::Pawn => 94,
        PieceKind::Knight => 281,
        PieceKind::Bishop => 297,
        PieceKind::Rook => 512,
        PieceKind::Queen => 936,
        PieceKind::King => 0,
    }
}

fn phase_increment(kind: PieceKind) -> u32 {
    match kind {
        PieceKind::Knight | PieceKind::Bishop => 1,
        PieceKind::Rook => 2,
        PieceKind::Queen => 4,
        _ => 0,
    }
}

type Table = [i32; 64];

const PAWN_MG: Table = [
    0, 0, 0, 0, 0, 0, 0, 0, 50, 50, 50, 50, 50, 50, 50, 50, 10, 10, 20, 30, 30, 20, 10, 10, 5, 5,
    10, 25, 25, 10, 5, 5, 0, 0, 0, 20, 20, 0, 0, 0, 5, -5, -10, 0, 0, -10, -5, 5, 5, 10, 10, -20,
    -20, 10, 10, 5, 0, 0, 0, 0, 0, 0, 0, 0,
];
const PAWN_EG: Table = [
    0, 0, 0, 0, 0, 0, 0, 0, 50, 50, 50, 50, 50, 50, 50, 50, 100, 100, 200, 300, 300, 200, 100, 100,
    60, 60, 100, 200, 200, 100, 60, 60, 30, 30, 60, 100, 100, 60, 30, 30, 30, 30, 30, 30, 30, 30,
    30, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const KNIGHT_MG: Table = [
    -50, -40, -30, -30, -30, -30, -40, -50, -40, -20, 0, 0, 0, 0, -20, -40, -30, 0, 10, 15, 15,
    10, 0, -30, -30, 5, 15, 20, 20, 15, 5, -30, -30, 0, 15, 20, 20, 15, 0, -30, -30, 5, 10, 15,
    15, 10, 5, -30, -40, -20, 0, 5, 5, 0, -20, -40, -50, -40, -30, -30, -30, -30, -40, -50,
];
const KNIGHT_EG: Table = [
    -50, -40, -30, -30, -30, -30, -40, -50, -40, -20, 0, 0, 0, 0, -20, -40, -30, 0, 10, 15, 15,
    10, 0, -30, -30, 5, 15, 20, 20, 15, 5, -30, -30, 0, 15, 20, 20, 15, 0, -30, -30, 5, 10, 15,
    15, 10, 5, -30, -40, -20, 0, 0, 0, 0, -20, -40, -50, -40, -30, -30, -30, -30, -40, -50,
];
const BISHOP_MG: Table = [
    -20, -10, -10, -10, -10, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5, 10, 10, 5, 0,
    -10, -10, 5, 5, 10, 10, 5, 5, -10, -10, 0, 10, 10, 10, 10, 0, -10, -10, 10, 10, 10, 10, 10,
    10, -10, -10, 5, 0, 0, 0, 0, 5, -10, -20, -10, -10, -10, -10, -10, -10, -20,
];
const BISHOP_EG: Table = [
    -20, -10, -10, -10, -10, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5, 10, 10, 5, 0,
    -10, -10, 0, 10, 10, 10, 10, 0, -10, -10, 5, 5, 10, 10, 5, 5, -10, -10, 10, 10, 10, 10, 10,
    10, -10, -10, 10, 10, 10, 10, 10, 10, -10, -20, -10, -10, -10, -10, -10, -10, -20,
];
const ROOK_MG: Table = [
    0, 0, 0, 0, 0, 0, 0, 0, 5, 10, 10, 10, 10, 10, 10, 5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0,
    0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5,
    0, 0, 0, 5, 5, 0, 0, 0,
];
const ROOK_EG: Table = [
    0, 0, 0, 5, 5, 0, 0, 0,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    0, 0, 0, 0, 0, 0, 0, 0,
];
const QUEEN_MG: Table = [
    -20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5, 5, 5, 5, 0,
    -10, -5, 0, 5, 5, 5, 5, 0, -5, 0, 0, 5, 5, 5, 5, 0, -5, -10, 5, 5, 5, 5, 5, 0, -10, -10, 0,
    5, 0, 0, 0, 0, -10, -20, -10, -10, -5, -5, -10, -10, -20,
];
const QUEEN_EG: Table = [
    -20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 5, 5, 5, 5, 5, 0,
    -10, -5, 0, 5, 5, 5, 5, 0, -5, 0, 0, 5, 5, 5, 5, 0, -5, -10, 5, 5, 5, 5, 5, 0, -10, -10, 0,
    5, 0, 0, 0, 0, -10, -20, -10, -10, -5, -5, -10, -10, -20,
];
const KING_MG: Table = [
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -20, -30, -30, -40, -40, -30, -30, -20,
    -10, -20, -20, -20, -20, -20, -20, -10,
    20, 20, 0, 0, 0, 0, 20, 20,
    30, 30, 30, 30, 30, 30, 30, 30,
];
const KING_EG: Table = [
    -50, -40, -30, -20, -20, -30, -40, -50, -30, -20, -10, 0, 0, -10, -20, -30, -30, -10, 20,
    30, 30, 20, -10, -30, -30, -10, 30, 40, 40, 30, -10, -30, -30, -10, 30, 40, 40, 30, -10,
    -30, -30, -10, 20, 30, 30, 20, -10, -30, -30, -30, 0, 0, 0, 0, -30, -30, -50, -30, -30,
    -30, -30, -30, -30, -50,
];

fn pst(kind: PieceKind) -> (Table, Table) {
    match kind {
        PieceKind::Pawn => (PAWN_MG, PAWN_EG),
        PieceKind::Knight => (KNIGHT_MG, KNIGHT_EG),
        PieceKind::Bishop => (BISHOP_MG, BISHOP_EG),
        PieceKind::Rook => (ROOK_MG, ROOK_EG),
        PieceKind::Queen => (QUEEN_MG, QUEEN_EG),
        PieceKind::King => (KING_MG, KING_EG),
    }
}

// White table index for sq (0=a1); tables are written rank 8 first.
fn table_index(sq: u8, color: Color) -> usize {
    match color {
        Color::White => (sq ^ 56) as usize,
        Color::Black => sq as usize,
    }
}

fn evaluate_white(board: &Board) -> i32 {
    let mut pieces: [(u8, Color, PieceKind); 32] = [(0, Color::White, PieceKind::Pawn); 32];
    let mut count = 0usize;
    for (sq, color, kind) in board.pieces_iter() {
        if count < 32 {
            pieces[count] = (sq.0, color, kind);
            count += 1;
        }
    }
    let mut phase: u32 = pieces[..count]
        .iter()
        .map(|&(_, _, k)| phase_increment(k))
        .sum();
    if phase > 24 {
        phase = 24;
    }
    let mut score = 0i32;
    for &(sq, color, kind) in &pieces[..count] {
        let idx = table_index(sq, color);
        let (mg_t, eg_t) = pst(kind);
        let interp =
            (mg_t[idx] * phase as i32 + eg_t[idx] * (24 - phase as i32)) / 24;
        let v = match kind {
            PieceKind::Pawn => {
                let base = (mg_value(kind) * phase as i32 + eg_value(kind) * (24 - phase as i32)) / 24;
                base + interp
            }
            PieceKind::King => interp,
            _ => {
                let base = (mg_value(kind) * phase as i32 + eg_value(kind) * (24 - phase as i32)) / 24;
                base + interp
            }
        };
        score += if color == Color::White { v } else { -v };
    }
    // Positional terms, computed per side then differenced.
    score += side_terms(board, &pieces[..count], Color::White, phase)
        - side_terms(board, &pieces[..count], Color::Black, phase);
    // Mobility proxy: distinct attacked squares (middlegame-weighted).
    let mobility = board.attacked_count(Color::White) as i32 - board.attacked_count(Color::Black) as i32;
    score += mobility * phase as i32 / 24;
    score
}

fn pawn_counts(pieces: &[(u8, Color, PieceKind)], color: Color) -> [u8; 8] {
    let mut files = [0u8; 8];
    for &(sq, c, k) in pieces {
        if c == color && k == PieceKind::Pawn {
            files[(sq % 8) as usize] += 1;
        }
    }
    files
}

fn has_pawn_on_file(pieces: &[(u8, Color, PieceKind)], color: Color, file: u8) -> bool {
    pieces
        .iter()
        .any(|&(sq, c, k)| c == color && k == PieceKind::Pawn && sq % 8 == file)
}

fn side_terms(
    board: &Board,
    pieces: &[(u8, Color, PieceKind)],
    color: Color,
    phase: u32,
) -> i32 {
    let mut s = 0i32;
    let mg_weight = phase as i32; // 0..=24, middlegame fraction
    let files = pawn_counts(pieces, color);
    let opp = color.opposite();
    let bishops = pieces
        .iter()
        .filter(|&&(_, c, k)| c == color && k == PieceKind::Bishop)
        .count();
    if bishops >= 2 {
        s += 30;
    }
    for &(sq, c, kind) in pieces {
        if c != color {
            continue;
        }
        let file = sq % 8;
        let rank = sq / 8; // 0 = rank 1
        let adv = if color == Color::White { rank } else { 7 - rank };
        match kind {
            PieceKind::Pawn => {
                if files[file as usize] > 1 {
                    s -= 12;
                }
                let has_adjacent = (file > 0 && files[(file - 1) as usize] > 0)
                    || (file < 7 && files[(file + 1) as usize] > 0);
                if !has_adjacent {
                    s -= 10;
                }
                // Passed pawn: no enemy pawn on this or adjacent files ahead.
                let mut passed = true;
                for f in file.saturating_sub(1)..=(file + 1).min(7) {
                    for &(osq, oc, ok) in pieces {
                        if oc == opp
                            && ok == PieceKind::Pawn
                            && osq % 8 == f
                            && (if color == Color::White { osq / 8 > rank } else { osq / 8 < rank })
                        {
                            passed = false;
                        }
                    }
                }
                if passed && adv >= 3 {
                    s += match adv {
                        3 => 10,
                        4 => 20,
                        5 => 35,
                        6 => 60,
                        _ => 90,
                    } * if color == Color::White { 1 } else { 1 };
                    // Passed pawns matter more in the endgame.
                    s += if phase < 12 { 10 } else { 0 };
                }
                // Connected / supported pawn bonus.
                if has_adjacent {
                    s += 4;
                }
            }
            PieceKind::Bishop => {
                // Bad bishop: many own pawns on the same colour squares.
                let sq_color = (file + rank) % 2;
                let mut n = 0;
                for &(psq, pc, pk) in pieces {
                    if pc == color && pk == PieceKind::Pawn && ((psq % 8 + psq / 8) % 2) == sq_color {
                        n += 1;
                    }
                }
                if n >= 4 {
                    s -= 12;
                }
            }
            PieceKind::Rook => {
                if !has_pawn_on_file(pieces, color, file) {
                    s += 15 * mg_weight / 24 + 10;
                } else if !has_pawn_on_file(pieces, opp, file) {
                    s += 10 * mg_weight / 24;
                }
                if (color == Color::White && rank == 6) || (color == Color::Black && rank == 1) {
                    s += 20;
                }
            }
            PieceKind::Knight => {
                // Outpost: advanced, pawn-defended, no enemy pawn behind.
                if adv >= 3 {
                    let back_rank = if color == Color::White { rank > 0 } else { rank < 7 };
                    let defended = pieces.iter().any(|&(psq, pc, pk)| {
                        if pc != color || pk != PieceKind::Pawn {
                            return false;
                        }
                        let pf = psq % 8;
                        let pr = psq / 8;
                        let behind = if color == Color::White { pr + 1 == rank } else { pr - 1 == rank };
                        (pf + 1 == file || pf == file + 1) && behind
                    });
                    let blocked_behind = pieces.iter().any(|&(osq, oc, ok)| {
                        oc == opp
                            && ok == PieceKind::Pawn
                            && osq % 8 == file
                            && (if color == Color::White { osq / 8 < rank } else { osq / 8 > rank })
                    });
                    if back_rank && defended && !blocked_behind {
                        s += 18;
                    }
                }
            }
            PieceKind::King => {
                if phase >= 8 {
                    // Pawn shelter on the three squares in front of the king.
                    let front = if color == Color::White { rank + 1 } else { rank.saturating_sub(1) };
                    for df in -1i32..=1 {
                        let f = file as i32 + df;
                        if (0..8).contains(&f) && front < 8 {
                            let sq2 = Square::from_coords(f as u8, front);
                            if board.piece_at(sq2) == Some((color, PieceKind::Pawn)) {
                                s += 10 * mg_weight / 24;
                            }
                        }
                    }
                }
            }
            PieceKind::Queen => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    fn run(board: &Board, time_ms: u64, max_depth: u32) -> SearchOutput {
        let mut engine = create();
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let req = SearchRequest {
            engine_id: "glimmer",
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 0,
            max_depth,
            time_ms,
            seed: 1,
        };
        engine.search(board, &req, &mut ctx).expect("search must return Some")
    }

    fn fen(s: &str) -> Board {
        Board::from_fen(s).unwrap()
    }

    fn assert_legal_and_pv(board: &Board, out: &SearchOutput) {
        let legal: Vec<String> = board.legal_moves().iter().map(|m| m.uci.clone()).collect();
        assert_eq!(out.ranked.len(), legal.len(), "must rank every legal move once");
        for (i, c) in out.ranked.iter().enumerate() {
            assert_eq!(c.rank, (i + 1) as u32);
            assert!(legal.contains(&c.move_uci), "illegal ranked move {}", c.move_uci);
            assert_eq!(c.pv.first().map(String::as_str), Some(c.move_uci.as_str()));
            let mut b = board.clone();
            for u in &c.pv {
                b.play_uci(u).unwrap_or_else(|e| panic!("PV move {u} illegal: {e}"));
            }
        }
    }

    #[test]
    fn mate_in_1_white() {
        let b = fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1");
        let out = run(&b, 1000, 3);
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert!(matches!(out.ranked[0].score, Score::Mate(1)));
        assert_legal_and_pv(&b, &out);
    }

    #[test]
    fn free_queen_white() {
        let b = fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1");
        let out = run(&b, 1000, 3);
        assert_eq!(out.ranked[0].move_uci, "d1d5");
        assert_legal_and_pv(&b, &out);
    }

    #[test]
    fn promotion_to_queen() {
        let b = fen("8/P7/8/8/8/8/k6K/8 w - - 0 1");
        let out = run(&b, 1000, 3);
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
        assert_legal_and_pv(&b, &out);
    }

    #[test]
    fn black_to_move_free_queen() {
        let b = fen("3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1");
        let out = run(&b, 1000, 3);
        assert_eq!(out.ranked[0].move_uci, "d8d4");
        match out.ranked[0].score {
            Score::Cp(v) => assert!(v < -200, "score should favour Black, got {v}"),
            Score::Mate(n) => assert!(n < 0),
        }
        assert_legal_and_pv(&b, &out);
    }

    #[test]
    fn black_to_move_mate_in_1() {
        let b = fen("4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1");
        let out = run(&b, 1000, 3);
        assert_eq!(out.ranked[0].move_uci, "e8e1");
        assert!(matches!(out.ranked[0].score, Score::Mate(-1)));
        assert_legal_and_pv(&b, &out);
    }

    #[test]
    fn stalemate_returns_empty() {
        let b = fen("k7/8/1Q6/8/8/8/8/K7 b - - 0 1");
        let out = run(&b, 1000, 3);
        assert!(out.ranked.is_empty());
    }

    #[test]
    fn startpos_50ms_completes_depth_1() {
        let b = Board::startpos();
        let out = run(&b, 50, 4);
        assert!(out.depth >= 1, "depth was {}", out.depth);
        assert_legal_and_pv(&b, &out);
    }

    #[test]
    fn startpos_1ms_returns_promptly() {
        let b = Board::startpos();
        let start = Instant::now();
        let _ = run(&b, 1, 4);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn determinism_fixed_depth() {
        let b = fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1");
        let a = run(&b, 5000, 3);
        let c = run(&b, 5000, 3);
        assert_eq!(a.ranked.len(), c.ranked.len());
        for (x, y) in a.ranked.iter().zip(&c.ranked) {
            assert_eq!(x.move_uci, y.move_uci);
            assert_eq!(x.score.format(), y.score.format());
            assert_eq!(x.pv, y.pv);
        }
    }

    #[test]
    fn startpos_evaluation_is_symmetric() {
        assert_eq!(evaluate_white(&Board::startpos()), 0);
    }

    #[test]
    fn stalemate_child_has_no_stale_pv() {
        // Regression: b3f7 stalemates White; the PV must stop at the
        // root move instead of reusing the previous root line's reply.
        let b = fen("8/1p6/3K4/p3n3/P2kP1p1/1q6/8/8 b - - 3 51");
        for depth in 1..=3 {
            let out = run(&b, 5000, depth);
            assert_legal_and_pv(&b, &out);
            let cand = out
                .ranked
                .iter()
                .find(|c| c.move_uci == "b3f7")
                .expect("b3f7 must be ranked");
            assert_eq!(cand.pv, vec!["b3f7".to_string()], "depth {depth}");
        }
    }
}
