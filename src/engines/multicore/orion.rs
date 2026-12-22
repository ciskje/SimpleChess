//! Orion chess engine.
//!
//! This module intentionally depends only on the public `crate::board` and
//! `crate::engine` APIs. It keeps no mutable state between search calls.

use crate::board::{Board, Color, Move, PieceKind};
use crate::engine::{Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest};
use std::cmp::Ordering as CmpOrdering;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const MATE_SCORE: i32 = 100_000;
const INFINITY: i32 = 1_100_000;
const MATE_THRESHOLD: i32 = MATE_SCORE - 10_000;
const MAX_QUIESCENCE_PLY: u32 = 16;
const MAX_WORKERS: usize = 16;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "orion",
        name: "Orion",
        author: "Orion",
        version: "0.1.0",
        description_key: "engine.orion.desc",
        multicore: true,
    }
}

/// The engine has no mutable configuration: all search state is call-local.
pub struct OrionEngine;

pub fn create() -> OrionEngine {
    OrionEngine
}

impl ChessEngine for OrionEngine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        let mut legal_moves = board.legal_moves();
        if legal_moves.is_empty() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }

        legal_moves.sort_by(|a, b| a.uci.cmp(&b.uci));
        let root_side = board.turn();

        // A forced move requires no tree search, as permitted by the contract.
        if legal_moves.len() == 1 {
            let mv = &legal_moves[0];
            let mut child = board.clone();
            if child.play(mv).is_err() {
                // The move came directly from legal_moves(); this is only a
                // defensive fallback for an inconsistent board adapter.
                // Degrade like an abort (None) — never an empty ranking
                // while a legal move exists (that is an engine fault).
                return None;
            }
            let white_score = evaluate_white(&child);
            let candidate = Candidate {
                rank: 1,
                score: Score::Cp(white_score),
                depth: 0,
                move_uci: mv.uci.clone(),
                pv: vec![mv.uci.clone()],
            };
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: vec![candidate],
            });
        }

        // Root child positions are prepared on the coordinating thread. Workers
        // receive FEN strings, so Board itself need not be Send or Sync.
        let mut root_positions: Vec<(String, Board)> = Vec::with_capacity(legal_moves.len());
        for mv in legal_moves.iter() {
            if ctx.tick() {
                return None;
            }
            let mut child = board.clone();
            if child.play(mv).is_err() {
                // A legal move must always be playable; do not emit a partial,
                // potentially invalid root ranking if the adapter disagrees.
                return None;
            }
            root_positions.push((mv.uci.clone(), child));
        }

        // Depth zero is a useful, complete fallback when explicitly requested.
        if req.max_depth == 0 {
            let mut scored = Vec::with_capacity(root_positions.len());
            for (uci, child) in root_positions {
                scored.push((uci, evaluate_white(&child)));
            }
            scored.sort_by(|a, b| {
                compare_root_scores(a.1, b.1, root_side).then_with(|| a.0.cmp(&b.0))
            });
            let ranked = scored
                .into_iter()
                .enumerate()
                .map(|(rank, (uci, white_score))| Candidate {
                    rank: rank as u32 + 1,
                    score: Score::Cp(white_score),
                    depth: 0,
                    pv: vec![uci.clone()],
                    move_uci: uci,
                })
                .collect();
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked,
            });
        }

        let available = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let worker_count = available
            .min(root_positions.len())
            .min(MAX_WORKERS)
            .max(1);

        let mut completed_depth = 0u32;
        let mut completed_ranking: Option<Vec<Candidate>> = None;

        for depth in 1..=req.max_depth {
            if ctx.tick() {
                return completed_ranking.map(|ranked| SearchOutput {
                    depth: completed_depth,
                    nodes: ctx.nodes,
                    ranked,
                });
            }

            let (results, iteration_nodes, aborted) = run_root_iteration(
                &root_positions,
                depth,
                worker_count,
                ctx.deadline,
                ctx.cancel,
            );
            ctx.nodes = ctx.nodes.saturating_add(iteration_nodes);

            // An interrupted iteration is discarded in its entirety. The
            // preceding completed iteration remains a valid complete ranking.
            if aborted || results.len() != root_positions.len() {
                return completed_ranking.map(|ranked| SearchOutput {
                    depth: completed_depth,
                    nodes: ctx.nodes,
                    ranked,
                });
            }

            let mut merged = results;
            merged.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| a.uci.cmp(&b.uci))
            });

            let ranked: Vec<Candidate> = merged
                .into_iter()
                .enumerate()
                .map(|(rank, result)| Candidate {
                    rank: rank as u32 + 1,
                    score: score_for_white(result.score, root_side),
                    depth,
                    move_uci: result.uci,
                    pv: result.pv,
                })
                .collect();

            completed_depth = depth;
            completed_ranking = Some(ranked);

            // Only the coordinating thread emits progress, after a whole
            // iteration has completed and the deterministic merge is done.
            if let Some(progress) = ctx.progress {
                if let Some(ref candidates) = completed_ranking {
                    progress(completed_depth, candidates, ctx.nodes);
                }
            }
        }

        completed_ranking.map(|ranked| SearchOutput {
            depth: completed_depth,
            nodes: ctx.nodes,
            ranked,
        })
    }
}

#[derive(Debug)]
struct RootResult {
    uci: String,
    score: i32, // side-to-move perspective at the root
    pv: Vec<String>,
}

struct WorkerState<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    nodes: u64,
    aborted: bool,
}

impl<'a> WorkerState<'a> {
    fn new(deadline: Instant, cancel: &'a AtomicBool) -> Self {
        Self {
            deadline,
            cancel,
            nodes: 0,
            aborted: false,
        }
    }

    /// Worker-side equivalent of SearchContext::tick(). The public context is
    /// coordinated by the caller thread; workers poll the same deadline and
    /// cancellation flag on every visited search node.
    #[inline]
    fn visit(&mut self) -> bool {
        self.nodes = self.nodes.saturating_add(1);
        if self.cancel.load(Ordering::Relaxed) || Instant::now() >= self.deadline {
            self.aborted = true;
            return false;
        }
        true
    }
}

fn run_root_iteration(
    root_positions: &[(String, Board)],
    depth: u32,
    worker_count: usize,
    deadline: Instant,
    cancel: &AtomicBool,
) -> (Vec<RootResult>, u64, bool) {
    let mut buckets: Vec<Vec<(String, Board)>> =
        (0..worker_count).map(|_| Vec::new()).collect();
    for (position, (uci, child)) in root_positions.iter().enumerate() {
        buckets[position % worker_count].push((uci.clone(), child.clone()));
    }

    if worker_count == 1 {
        let (results, nodes, aborted) = search_root_bucket(buckets.pop().unwrap(), depth, deadline, cancel);
        return (results, nodes, aborted);
    }

    // Scoped workers are always joined before this function returns. Each root
    // move gets a full window, so scores do not depend on task scheduling or
    // worker count.
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for bucket in buckets {
            handles.push(scope.spawn(move || {
                search_root_bucket(bucket, depth, deadline, cancel)
            }));
        }

        let mut results = Vec::with_capacity(root_positions.len());
        let mut total_nodes = 0u64;
        let mut any_aborted = false;
        for handle in handles {
            match handle.join() {
                Ok((mut worker_results, nodes, aborted)) => {
                    results.append(&mut worker_results);
                    total_nodes = total_nodes.saturating_add(nodes);
                    any_aborted |= aborted;
                }
                Err(_) => {
                    // A worker panic is an engine fault; mark the iteration
                    // incomplete so no partially valid ranking is returned.
                    any_aborted = true;
                }
            }
        }
        (results, total_nodes, any_aborted)
    })
}

fn search_root_bucket(
    bucket: Vec<(String, Board)>,
    depth: u32,
    deadline: Instant,
    cancel: &AtomicBool,
) -> (Vec<RootResult>, u64, bool) {
    let mut state = WorkerState::new(deadline, cancel);
    let mut results = Vec::with_capacity(bucket.len());

    for (uci, mut child) in bucket {
        if !state.visit() {
            break;
        }
        let (child_score, child_pv) = negamax(
            &mut child,
            depth.saturating_sub(1),
            -INFINITY,
            INFINITY,
            1,
            &mut state,
        );
        if state.aborted {
            break;
        }

        let mut pv = Vec::with_capacity(child_pv.len() + 1);
        pv.push(uci.clone());
        pv.extend(child_pv);
        results.push(RootResult {
            uci,
            score: -child_score,
            pv,
        });
    }

    (results, state.nodes, state.aborted)
}

fn negamax(
    board: &mut Board,
    depth: u32,
    mut alpha: i32,
    beta: i32,
    ply: u32,
    state: &mut WorkerState<'_>,
) -> (i32, Vec<String>) {
    if !state.visit() {
        return (0, Vec::new());
    }
    if board.is_draw() {
        return (0, Vec::new());
    }
    if depth == 0 {
        return quiescence(board, alpha, beta, ply, 0, state);
    }

    let mut moves = board.legal_moves();
    if moves.is_empty() {
        return if board.is_check() {
            (-MATE_SCORE + ply as i32, Vec::new())
        } else {
            (0, Vec::new())
        };
    }
    order_moves(board, &mut moves);

    let mut best_score = -INFINITY;
    let mut best_pv = Vec::new();
    for mv in moves {
        if state.aborted {
            break;
        }
        let mut child = board.clone();
        if child.play(&mv).is_err() {
            continue;
        }
        let (child_score, child_pv) = negamax(
            &mut child,
            depth - 1,
            -beta,
            -alpha,
            ply + 1,
            state,
        );
        if state.aborted {
            break;
        }
        let score = -child_score;
        if score > best_score {
            best_score = score;
            best_pv.clear();
            best_pv.push(mv.uci.clone());
            best_pv.extend(child_pv);
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            break;
        }
    }

    if state.aborted {
        (0, Vec::new())
    } else {
        (best_score, best_pv)
    }
}

fn quiescence(
    board: &mut Board,
    mut alpha: i32,
    beta: i32,
    ply: u32,
    qply: u32,
    state: &mut WorkerState<'_>,
) -> (i32, Vec<String>) {
    if !state.visit() {
        return (0, Vec::new());
    }
    if board.is_draw() {
        return (0, Vec::new());
    }

    let in_check = board.is_check();
    let mut legal = board.legal_moves();
    if legal.is_empty() {
        return if in_check {
            (-MATE_SCORE + ply as i32, Vec::new())
        } else {
            (0, Vec::new())
        };
    }

    let stand_pat = evaluate_side_to_move(board);
    if qply >= MAX_QUIESCENCE_PLY {
        // Bound pathological checking/capture sequences. Legal terminal states
        // have already been handled above, so this remains a safe finite leaf.
        return (stand_pat, Vec::new());
    }

    let mut best_score = if in_check { -INFINITY } else { stand_pat };
    let mut best_pv = Vec::new();

    if !in_check {
        if stand_pat >= beta {
            return (stand_pat, Vec::new());
        }
        if stand_pat > alpha {
            alpha = stand_pat;
        }
        legal.retain(|mv| mv.captured.is_some() || mv.promotion.is_some());
    }
    order_moves(board, &mut legal);

    for mv in legal {
        if state.aborted {
            break;
        }
        let mut child = board.clone();
        if child.play(&mv).is_err() {
            continue;
        }
        let (child_score, child_pv) = quiescence(
            &mut child,
            -beta,
            -alpha,
            ply + 1,
            qply + 1,
            state,
        );
        if state.aborted {
            break;
        }
        let score = -child_score;
        if score > best_score {
            best_score = score;
            best_pv.clear();
            best_pv.push(mv.uci.clone());
            best_pv.extend(child_pv);
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            break;
        }
    }

    if state.aborted {
        (0, Vec::new())
    } else {
        (best_score, best_pv)
    }
}

fn order_moves(board: &Board, moves: &mut [Move]) {
    moves.sort_by(|a, b| {
        move_order_value(board, b)
            .cmp(&move_order_value(board, a))
            .then_with(|| a.uci.cmp(&b.uci))
    });
}

fn move_order_value(board: &Board, mv: &Move) -> i32 {
    let attacker_value = board
        .piece_at(mv.from)
        .map(|(_, kind)| kind.material_value())
        .unwrap_or(0);
    let capture_value = mv
        .captured
        .map(PieceKind::material_value)
        .unwrap_or(0);
    let promotion_value = mv
        .promotion
        .map(PieceKind::material_value)
        .unwrap_or(0);

    // MVV-LVA-style ordering, with promotions ahead of quiet moves.
    (if capture_value > 0 {
        10_000 + capture_value * 16 - attacker_value
    } else {
        0
    }) + promotion_value * 8
}

fn evaluate_side_to_move(board: &Board) -> i32 {
    let white_score = evaluate_white(board);
    match board.turn() {
        Color::White => white_score,
        Color::Black => -white_score,
    }
}

fn evaluate_white(board: &Board) -> i32 {
    let mut score = 0i32;
    for (square, color, kind) in board.pieces_iter() {
        let sign = if color == Color::White { 1 } else { -1 };
        score += sign * kind.material_value();
        score += sign * positional_value(kind, square.file(), square.rank(), color);
    }
    score
}

fn positional_value(kind: PieceKind, file: u8, rank: u8, color: Color) -> i32 {
    let relative_rank = match color {
        Color::White => rank as i32,
        Color::Black => 7 - rank as i32,
    };
    let file_distance = (2 * file as i32 - 7).abs();
    let rank_distance = (2 * rank as i32 - 7).abs();
    let center = 14 - file_distance - rank_distance; // 0..=14

    match kind {
        PieceKind::Pawn => relative_rank * 7 + (7 - file_distance) * 2,
        PieceKind::Knight => center * 5,
        PieceKind::Bishop => center * 3,
        PieceKind::Rook => relative_rank * 2 + if relative_rank == 6 { 12 } else { 0 },
        PieceKind::Queen => center * 2,
        // Keep the king near its home rank in this deliberately simple
        // middlegame-oriented evaluator; material dominates in the endgame.
        PieceKind::King => -relative_rank * 2 - center,
    }
}

fn compare_root_scores(a: i32, b: i32, side: Color) -> CmpOrdering {
    let (a, b) = match side {
        Color::White => (a, b),
        Color::Black => (-a, -b),
    };
    b.cmp(&a)
}

fn score_for_white(root_score: i32, side_to_move: Color) -> Score {
    let white_score = match side_to_move {
        Color::White => root_score,
        Color::Black => -root_score,
    };
    if white_score.abs() >= MATE_THRESHOLD {
        let plies = (MATE_SCORE - white_score.abs()).max(1);
        let mate_moves = ((plies + 1) / 2).max(1);
        Score::Mate(if white_score > 0 {
            mate_moves
        } else {
            -mate_moves
        })
    } else {
        Score::Cp(white_score)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn run_fen(fen: &str, time_ms: u64, max_depth: u32) -> (Board, SearchOutput) {
        let board = Board::from_fen(fen).expect("valid conformance FEN");
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let req = SearchRequest {
            engine_id: "orion",
            fen: fen.to_owned(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 0,
            max_depth,
            time_ms,
            seed: 1,
        };
        let output = create()
            .search(&board, &req, &mut ctx)
            .expect("search should not abort in this test");
        (board, output)
    }

    fn assert_legal_pvs(board: &Board, output: &SearchOutput) {
        let root_legal: Vec<String> = board
            .legal_moves()
            .into_iter()
            .map(|mv| mv.uci)
            .collect();
        assert_eq!(output.ranked.len(), root_legal.len());
        let mut seen = std::collections::HashSet::new();
        for (index, candidate) in output.ranked.iter().enumerate() {
            assert_eq!(candidate.rank, index as u32 + 1);
            assert!(seen.insert(candidate.move_uci.as_str()));
            assert!(root_legal.contains(&candidate.move_uci));
            assert_eq!(candidate.pv.first(), Some(&candidate.move_uci));
            let mut position = board.clone();
            for uci in &candidate.pv {
                let legal: Vec<String> = position
                    .legal_moves()
                    .into_iter()
                    .map(|mv| mv.uci)
                    .collect();
                assert!(legal.contains(uci), "illegal PV move {uci}");
                position.play_uci(uci).expect("PV move must be playable");
            }
        }
    }

    #[test]
    fn finds_white_mate_in_one() {
        let (board, output) = run_fen(
            "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1",
            2_000,
            3,
        );
        assert_eq!(output.ranked[0].move_uci, "e1e8");
        assert!(matches!(&output.ranked[0].score, Score::Mate(1)));
        assert_legal_pvs(&board, &output);
    }

    #[test]
    fn captures_free_queen_for_white() {
        let (board, output) = run_fen(
            "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1",
            2_000,
            3,
        );
        assert_eq!(output.ranked[0].move_uci, "d1d5");
        assert_legal_pvs(&board, &output);
    }

    #[test]
    fn promotes_to_queen() {
        let (board, output) = run_fen(
            "8/P7/8/8/8/8/k6K/8 w - - 0 1",
            2_000,
            3,
        );
        assert_eq!(output.ranked[0].move_uci, "a7a8q");
        assert_legal_pvs(&board, &output);
    }

    #[test]
    fn captures_free_queen_for_black_and_reports_white_perspective() {
        let (board, output) = run_fen(
            "3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1",
            2_000,
            3,
        );
        assert_eq!(output.ranked[0].move_uci, "d8d4");
        assert!(match &output.ranked[0].score {
            Score::Cp(value) | Score::Mate(value) => *value < 0,
        });
        assert_legal_pvs(&board, &output);
    }

    #[test]
    fn finds_black_mate_in_one() {
        let (board, output) = run_fen(
            "4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1",
            2_000,
            3,
        );
        assert_eq!(output.ranked[0].move_uci, "e8e1");
        assert!(matches!(&output.ranked[0].score, Score::Mate(-1)));
        assert_legal_pvs(&board, &output);
    }

    #[test]
    fn returns_empty_ranking_for_stalemate() {
        let (_, output) = run_fen("k7/8/1Q6/8/8/8/8/K7 b - - 0 1", 500, 4);
        assert!(output.ranked.is_empty());
        assert_eq!(output.depth, 0);
    }

    #[test]
    fn drawn_position_with_legal_moves_still_ranks_them() {
        // K vs K is drawn by insufficient material but the side to move
        // has legal moves: the ranking must still be complete (an empty
        // ranking here is an engine fault at validation).
        let (board, output) = run_fen("8/8/4k3/8/8/3K4/8/8 w - - 0 1", 500, 2);
        assert!(!board.legal_moves().is_empty());
        assert_legal_pvs(&board, &output);
    }

    #[test]
    fn completes_at_least_depth_one_with_fifty_millisecond_budget() {
        let (_, output) = run_fen(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            50,
            4,
        );
        assert!(output.depth >= 1);
        assert_eq!(output.ranked.len(), 20);
    }

    #[test]
    fn one_millisecond_budget_returns_promptly() {
        let board = Board::startpos();
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let mut ctx = SearchContext {
            deadline: started + Duration::from_millis(1),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let req = SearchRequest {
            engine_id: "orion",
            fen: board.to_fen(),
            request_id: 2,
            purpose: SearchPurpose::Analysis,
            multipv: 0,
            max_depth: 8,
            time_ms: 1,
            seed: 2,
        };
        let _ = create().search(&board, &req, &mut ctx);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
