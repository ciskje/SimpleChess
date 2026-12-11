//! DeepSeek — an original chess engine written from `ENGINE_SPEC.md`.
//!
//! Assumption: the assignment template reached this session with its three
//! placeholders (`<engine-id>`, `<Author>`, `<Name>`) still unfilled, so the
//! module uses the identity below. The integrator may rename the file and the
//! strings before registration if a different stable id is preferred.
//!
//! Design: iterative-deepening negamax with alpha-beta pruning, quiescence
//! for captures/promotions and check evasions, killer + history move
//! ordering, and an original material / piece-square / pawn-structure
//! evaluation. All search state is local to one `search()` call; the engine
//! keeps no mutable state across games.

use std::sync::atomic::Ordering;

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
};

const INF: i32 = 1_000_000;
const MATE: i32 = 100_000;
const MATE_THRESHOLD: i32 = MATE - 1_000;
const MAX_CP: i32 = 30_000;
const MAX_PLY: usize = 128;
const MAX_QS_PLY: u32 = 6;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "deepseek",
        name: "DeepSeek",
        author: "DeepSeek",
        version: "0.1.0",
        description_key: "engine.deepseek.desc",
        multicore: false,
    }
}

pub struct DeepSeekEngine;

pub fn create() -> DeepSeekEngine {
    DeepSeekEngine
}

impl ChessEngine for DeepSeekEngine {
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
            // Checkmate or stalemate: there is nothing to rank. A 50-move or
            // insufficient-material draw that still has legal moves keeps its
            // complete ranking (the caller adjudicates the draw); returning an
            // empty list there would trip the "empty ranking" engine fault.
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }

        let root_turn = board.turn();

        if legal.len() == 1 {
            // A forced move needs no tree search. A shallow static score is
            // enough for the caller; the move itself is the whole ranking.
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: vec![static_candidate(board, &legal[0], root_turn)],
            });
        }

        let depth_cap = req.max_depth.min(MAX_PLY as u32 - 2);
        if depth_cap == 0 {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: static_ranking(board, legal, root_turn),
            });
        }

        let mut state = SearchState::new();
        let mut ordered = legal;
        let mut last_ranked: Vec<Candidate> = Vec::new();
        let mut last_depth = 0u32;

        for depth in 1..=depth_cap {
            let mut partial: Vec<(Move, i32, Vec<Move>)> = Vec::with_capacity(ordered.len());
            let mut abort: Option<Abort> = None;

            for m in &ordered {
                if let Some(a) = check_abort(ctx) {
                    abort = Some(a);
                    break;
                }

                let mut child = board.clone();
                if !play_move(&mut child, m) {
                    // A move from `legal_moves()` must be playable. Rank it
                    // last instead of dropping it, keeping the ranking complete.
                    partial.push((m.clone(), -INF, Vec::new()));
                    continue;
                }

                state.pv[1].clear();
                match negamax(&child, depth - 1, -INF, INF, 1, &mut state, ctx) {
                    Ok(child_score) => {
                        let root_score = -child_score;
                        partial.push((m.clone(), root_score, state.pv[1].clone()));
                    }
                    Err(a) => {
                        abort = Some(a);
                        break;
                    }
                }
            }

            if let Some(a) = abort {
                match a {
                    Abort::Cancelled => return None,
                    Abort::TimeUp => break,
                }
            }

            // Exact root scores because every root move is searched with a
            // full window. Stable sort: equal scores keep the previous order.
            partial.sort_by(|a, b| b.1.cmp(&a.1));
            let best_is_winning_mate = partial
                .first()
                .map_or(false, |(_, score, _)| *score >= MATE_THRESHOLD);

            let mut ranked = Vec::with_capacity(partial.len());
            for (i, (m, root_score, line)) in partial.iter().enumerate() {
                let mut pv = Vec::with_capacity(line.len() + 1);
                pv.push(m.uci.clone());
                pv.extend(line.iter().map(|mv| mv.uci.clone()));
                ranked.push(Candidate {
                    rank: i as u32 + 1,
                    score: public_score(*root_score, root_turn),
                    depth,
                    move_uci: m.uci.clone(),
                    pv: legalize_pv(board, pv),
                });
            }

            last_ranked = ranked;
            last_depth = depth;
            ordered = partial.into_iter().map(|(m, _, _)| m).collect();

            let progress = ctx.progress;
            if let Some(cb) = progress {
                cb(depth, &last_ranked, ctx.nodes);
            }

            // A winning mate at this depth is already the shortest possible:
            // a faster mate would have been found by a shallower iteration.
            if best_is_winning_mate {
                break;
            }
        }

        if last_depth == 0 {
            // Aborted before even depth 1 completed; nothing valid to return.
            return None;
        }

        Some(SearchOutput {
            depth: last_depth,
            nodes: ctx.nodes,
            ranked: last_ranked,
        })
    }
}

#[derive(Clone, Copy)]
enum Abort {
    Cancelled,
    TimeUp,
}

fn check_abort(ctx: &mut SearchContext<'_>) -> Option<Abort> {
    if ctx.tick() {
        if ctx.cancel.load(Ordering::Relaxed) {
            Some(Abort::Cancelled)
        } else {
            Some(Abort::TimeUp)
        }
    } else {
        None
    }
}

struct SearchState {
    killers: [[Option<(Square, Square)>; 2]; MAX_PLY],
    history: [[i32; 64]; 64],
    pv: Vec<Vec<Move>>,
}

impl SearchState {
    fn new() -> SearchState {
        SearchState {
            killers: [[None; 2]; MAX_PLY],
            history: [[0; 64]; 64],
            pv: vec![Vec::new(); MAX_PLY + 1],
        }
    }
}

fn negamax(
    board: &Board,
    depth: u32,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    state: &mut SearchState,
    ctx: &mut SearchContext<'_>,
) -> Result<i32, Abort> {
    if let Some(a) = check_abort(ctx) {
        return Err(a);
    }
    if ply >= MAX_PLY - 1 {
        return Ok(evaluate(board));
    }

    let mut moves = board.legal_moves();
    if moves.is_empty() {
        return Ok(if board.is_check() {
            -MATE + ply as i32
        } else {
            0
        });
    }
    if depth == 0 {
        return quiescence(board, alpha, beta, ply, 0, state, ctx);
    }
    if board.is_terminal_draw() {
        return Ok(0);
    }

    state.pv[ply].clear();
    order_moves(board, &mut moves, ply, state);

    let mut best = -INF;
    for m in moves {
        let quiet = m.captured.is_none() && m.promotion.is_none();
        let mut child = board.clone();
        if !play_move(&mut child, &m) {
            continue;
        }

        state.pv[ply + 1].clear();
        let child_score = negamax(&child, depth - 1, -beta, -alpha, ply + 1, state, ctx)?;
        let score = -child_score;

        if score > best {
            best = score;
        }
        if score > alpha {
            alpha = score;
            let mut line = Vec::with_capacity(1 + state.pv[ply + 1].len());
            line.push(m.clone());
            line.extend_from_slice(&state.pv[ply + 1]);
            state.pv[ply] = line;
        }
        if alpha >= beta {
            if quiet {
                record_cutoff(state, ply, &m, depth);
            }
            break;
        }
    }

    Ok(best)
}

fn quiescence(
    board: &Board,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    qply: u32,
    state: &mut SearchState,
    ctx: &mut SearchContext<'_>,
) -> Result<i32, Abort> {
    if let Some(a) = check_abort(ctx) {
        return Err(a);
    }
    if ply >= MAX_PLY - 1 {
        return Ok(evaluate(board));
    }

    let mut moves = board.legal_moves();
    if moves.is_empty() {
        return Ok(if board.is_check() {
            -MATE + ply as i32
        } else {
            0
        });
    }
    if board.is_terminal_draw() {
        return Ok(0);
    }

    if board.is_check() {
        // In check there is no valid stand-pat. Search every evasion, with a
        // small cap so a long checking sequence cannot recurse forever.
        if qply >= MAX_QS_PLY {
            return Ok(evaluate(board));
        }
        order_moves(board, &mut moves, ply, state);

        let mut best = -INF;
        for m in moves {
            let mut child = board.clone();
            if !play_move(&mut child, &m) {
                continue;
            }
            let score = -quiescence(&child, -beta, -alpha, ply + 1, qply + 1, state, ctx)?;
            if score > best {
                best = score;
            }
            if score >= beta {
                return Ok(score);
            }
            if score > alpha {
                alpha = score;
            }
        }
        return Ok(best);
    }

    let stand = evaluate(board);
    if stand >= beta {
        return Ok(stand);
    }
    if stand > alpha {
        alpha = stand;
    }

    // Only forcing material moves: captures and promotions.
    moves.retain(|m| m.captured.is_some() || m.promotion.is_some());
    moves.sort_by_key(|m| -tactical_score(board, m));

    for m in moves {
        // Delta pruning: a capture cannot lift the score past alpha when the
        // captured material plus a safety margin is still not enough.
        let gain = m.captured.map_or(0, |kind| kind.material_value())
            + m.promotion.map_or(0, |kind| kind.material_value());
        if stand + gain + 200 <= alpha {
            continue;
        }

        let mut child = board.clone();
        if !play_move(&mut child, &m) {
            continue;
        }
        let score = -quiescence(&child, -beta, -alpha, ply + 1, qply + 1, state, ctx)?;
        if score >= beta {
            return Ok(score);
        }
        if score > alpha {
            alpha = score;
        }
    }

    Ok(alpha)
}

fn order_moves(board: &Board, moves: &mut [Move], ply: usize, state: &SearchState) {
    moves.sort_by_key(|m| -move_order_score(board, m, ply, state));
}

fn move_order_score(board: &Board, m: &Move, ply: usize, state: &SearchState) -> i32 {
    let mut score = 0;

    if let Some(victim) = m.captured {
        let attacker = board
            .piece_at(m.from)
            .map_or(0, |(_, kind)| kind.material_value());
        score += 10_000 + victim.material_value() * 10 - attacker;
    }
    if let Some(promotion) = m.promotion {
        score += 20_000 + promotion.material_value() * 10;
    }

    if m.captured.is_none() && m.promotion.is_none() {
        let killers = &state.killers[ply];
        if killers[0] == Some((m.from, m.to)) {
            score += 5_000;
        } else if killers[1] == Some((m.from, m.to)) {
            score += 4_000;
        }
        score += state.history[m.from.0 as usize][m.to.0 as usize].min(2_000);
    }

    score
}

fn tactical_score(board: &Board, m: &Move) -> i32 {
    let victim = m.captured.map_or(0, |kind| kind.material_value());
    let attacker = board
        .piece_at(m.from)
        .map_or(0, |(_, kind)| kind.material_value());
    victim * 10 - attacker + m.promotion.map_or(0, |kind| kind.material_value() * 5)
}

fn record_cutoff(state: &mut SearchState, ply: usize, m: &Move, depth: u32) {
    let key = Some((m.from, m.to));
    let killers = &mut state.killers[ply];
    if killers[0] != key {
        killers[1] = killers[0];
        killers[0] = key;
    }

    let history = &mut state.history[m.from.0 as usize][m.to.0 as usize];
    let bonus = (depth as i32) * (depth as i32);
    *history = (*history + bonus).min(50_000);
}

fn play_move(board: &mut Board, m: &Move) -> bool {
    board.play_trusted(m) || board.play(m).is_ok()
}

fn public_score(score_stm: i32, root_turn: Color) -> Score {
    let abs = score_stm.abs();
    if abs >= MATE_THRESHOLD {
        let plies = (MATE - abs).max(1) as i32;
        let moves = if score_stm > 0 {
            (plies + 1) / 2
        } else {
            plies / 2
        }
        .max(1);
        let root_side_wins = score_stm > 0;
        let white_wins = root_side_wins == (root_turn == Color::White);
        Score::Mate(if white_wins { moves } else { -moves })
    } else {
        let white_cp = if root_turn == Color::White {
            score_stm
        } else {
            -score_stm
        };
        Score::Cp(white_cp.clamp(-MAX_CP, MAX_CP))
    }
}

fn static_candidate(board: &Board, m: &Move, root_turn: Color) -> Candidate {
    let mut child = board.clone();
    let score = if play_move(&mut child, m) {
        static_score_after(&child, root_turn)
    } else {
        Score::Cp(0)
    };
    Candidate {
        rank: 1,
        score,
        depth: 0,
        move_uci: m.uci.clone(),
        pv: vec![m.uci.clone()],
    }
}

fn static_ranking(board: &Board, legal: Vec<Move>, root_turn: Color) -> Vec<Candidate> {
    let mut scored: Vec<(Move, Score, i32)> = legal
        .into_iter()
        .map(|m| {
            let mut child = board.clone();
            let score = if play_move(&mut child, &m) {
                static_score_after(&child, root_turn)
            } else {
                Score::Cp(0)
            };
            let value = score_root_value(&score, root_turn);
            (m, score, value)
        })
        .collect();

    scored.sort_by(|a, b| b.2.cmp(&a.2));

    scored
        .into_iter()
        .enumerate()
        .map(|(i, (m, score, _))| Candidate {
            rank: i as u32 + 1,
            score,
            depth: 0,
            move_uci: m.uci.clone(),
            pv: vec![m.uci],
        })
        .collect()
}

fn static_score_after(child: &Board, root_turn: Color) -> Score {
    let child_moves = child.legal_moves();
    if child_moves.is_empty() {
        if child.is_check() {
            // The root side delivered checkmate with its move.
            return if root_turn == Color::White {
                Score::Mate(1)
            } else {
                Score::Mate(-1)
            };
        }
        return Score::Cp(0);
    }
    if child.is_terminal_draw() {
        return Score::Cp(0);
    }

    let eval_stm = evaluate(child);
    let white_cp = if child.turn() == Color::White {
        eval_stm
    } else {
        -eval_stm
    };
    Score::Cp(white_cp.clamp(-MAX_CP, MAX_CP))
}

fn score_root_value(score: &Score, root_turn: Color) -> i32 {
    let white = match score {
        Score::Cp(cp) => *cp,
        Score::Mate(n) => {
            let value = 100_000 - 100 * n.abs();
            if *n > 0 {
                value
            } else {
                -value
            }
        }
    };
    if root_turn == Color::White {
        white
    } else {
        -white
    }
}

fn legalize_pv(board: &Board, pv: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(pv.len());
    let mut position = board.clone();

    for uci in pv {
        let Some(m) = position
            .legal_moves()
            .into_iter()
            .find(|m| m.uci == uci)
        else {
            break;
        };
        if !play_move(&mut position, &m) {
            break;
        }
        out.push(m.uci);
    }

    out
}

fn color_index(color: Color) -> usize {
    match color {
        Color::White => 0,
        Color::Black => 1,
    }
}

fn piece_square(kind: PieceKind, sq: Square, color: Color, phase: i32) -> i32 {
    let file = sq.file() as usize;
    let rank = sq.rank() as usize;
    let r = if color == Color::White { rank } else { 7 - rank };

    match kind {
        PieceKind::Pawn => PAWN_PST[r][file],
        PieceKind::Knight => KNIGHT_PST[r][file],
        PieceKind::Bishop => BISHOP_PST[r][file],
        PieceKind::Rook => ROOK_PST[r][file],
        PieceKind::Queen => QUEEN_PST[r][file],
        PieceKind::King => {
            let mg = KING_MG_PST[r][file];
            let eg = KING_EG_PST[r][file];
            (mg * phase + eg * (24 - phase) + 12) / 24
        }
    }
}

fn evaluate(board: &Board) -> i32 {
    let mut phase = 0;
    let mut bishops = [0i32; 2];
    let mut pawn_files = [[0i32; 8]; 2];
    let mut pawn_bb = [0u64; 2];
    let mut kings: [Option<Square>; 2] = [None; 2];
    // A chess position has at most 32 pieces; this avoids a heap allocation
    // in the evaluation hot path.
    let mut pieces = [(Square(0), Color::White, PieceKind::Pawn); 32];
    let mut count = 0usize;

    for (sq, color, kind) in board.pieces_iter() {
        let idx = color_index(color);
        pieces[count] = (sq, color, kind);
        count += 1;

        match kind {
            PieceKind::King => kings[idx] = Some(sq),
            PieceKind::Pawn => {
                pawn_files[idx][sq.file() as usize] += 1;
                pawn_bb[idx] |= 1u64 << sq.0;
            }
            PieceKind::Knight => phase += 1,
            PieceKind::Bishop => {
                phase += 1;
                bishops[idx] += 1;
            }
            PieceKind::Rook => phase += 2,
            PieceKind::Queen => phase += 4,
        }
    }
    let phase = phase.min(24);

    let mut white = 0;
    for &(sq, color, kind) in &pieces[..count] {
        let sign = if color == Color::White { 1 } else { -1 };
        if kind != PieceKind::King {
            white += sign * kind.material_value();
        }
        white += sign * piece_square(kind, sq, color, phase);
    }

    for color in [Color::White, Color::Black] {
        let idx = color_index(color);
        let sign = if color == Color::White { 1 } else { -1 };

        if bishops[idx] >= 2 {
            white += sign * 30;
        }

        for file in 0..8 {
            let count = pawn_files[idx][file];
            if count > 1 {
                white -= sign * 12 * (count - 1);
            }
            if count > 0 {
                let left = if file > 0 {
                    pawn_files[idx][file - 1]
                } else {
                    0
                };
                let right = if file < 7 {
                    pawn_files[idx][file + 1]
                } else {
                    0
                };
                if left == 0 && right == 0 {
                    white -= sign * 14 * count;
                }
            }
        }
    }

    for &(sq, color, kind) in &pieces[..count] {
        let idx = color_index(color);
        let sign = if color == Color::White { 1 } else { -1 };

        if kind == PieceKind::Pawn {
            if pawn_bb[1 - idx] & PASS_MASKS[idx][sq.0 as usize] == 0 {
                let relative_rank = if color == Color::White {
                    sq.rank() as usize
                } else {
                    7 - sq.rank() as usize
                };
                white += sign * PASSED_BONUS[relative_rank.min(7)];
            }
        } else if kind == PieceKind::Rook {
            let file = sq.file() as usize;
            let own_pawns = pawn_files[idx][file];
            let enemy_pawns = pawn_files[1 - idx][file];
            let bonus = if own_pawns == 0 && enemy_pawns == 0 {
                20
            } else if own_pawns == 0 {
                10
            } else {
                0
            };
            white += sign * bonus;
        }
    }

    // Small pawn-shield term while the king is still on its home side.
    for color in [Color::White, Color::Black] {
        let Some(king) = kings[color_index(color)] else {
            continue;
        };
        let sign = if color == Color::White { 1 } else { -1 };
        let on_home_side = if color == Color::White {
            king.rank() <= 1
        } else {
            king.rank() >= 6
        };
        if !on_home_side {
            continue;
        }

        let idx = color_index(color);
        let shield =
            (pawn_bb[idx] & SHIELD_MASKS[idx][king.0 as usize]).count_ones() as i32;
        white += sign * shield * 8;
    }

    let stm = board.turn();
    let mut value = if stm == Color::White { white } else { -white };
    value += 8; // the side to move has the initiative
    value.clamp(-MAX_CP, MAX_CP)
}

const fn pass_mask(color: Color, sq: u8) -> u64 {
    let file = (sq % 8) as i32;
    let rank = (sq / 8) as i32;
    let white = match color {
        Color::White => true,
        Color::Black => false,
    };
    let mut mask = 0u64;
    let mut df = -1i32;

    while df <= 1 {
        let f = file + df;
        if f >= 0 && f < 8 {
            let mut r = if white { rank + 1 } else { rank - 1 };
            while r >= 0 && r < 8 {
                mask |= 1u64 << (r * 8 + f);
                if white {
                    r += 1;
                } else {
                    r -= 1;
                }
            }
        }
        df += 1;
    }
    mask
}

const fn build_pass_masks(color: Color) -> [u64; 64] {
    let mut masks = [0u64; 64];
    let mut sq = 0usize;
    while sq < 64 {
        masks[sq] = pass_mask(color, sq as u8);
        sq += 1;
    }
    masks
}

const PASS_MASKS: [[u64; 64]; 2] = [
    build_pass_masks(Color::White),
    build_pass_masks(Color::Black),
];

const fn shield_mask(color: Color, sq: u8) -> u64 {
    let file = (sq % 8) as i32;
    let rank = (sq / 8) as i32;
    let target_rank = match color {
        Color::White => rank + 1,
        Color::Black => rank - 1,
    };
    if target_rank < 0 || target_rank >= 8 {
        return 0;
    }

    let mut mask = 0u64;
    let mut df = -1i32;
    while df <= 1 {
        let f = file + df;
        if f >= 0 && f < 8 {
            mask |= 1u64 << (target_rank * 8 + f);
        }
        df += 1;
    }
    mask
}

const fn build_shield_masks(color: Color) -> [u64; 64] {
    let mut masks = [0u64; 64];
    let mut sq = 0usize;
    while sq < 64 {
        masks[sq] = shield_mask(color, sq as u8);
        sq += 1;
    }
    masks
}

const SHIELD_MASKS: [[u64; 64]; 2] = [
    build_shield_masks(Color::White),
    build_shield_masks(Color::Black),
];

const PASSED_BONUS: [i32; 8] = [0, 5, 12, 25, 45, 70, 110, 0];

const PAWN_PST: [[i32; 8]; 8] = [
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0],
    [5, 10, 10, 20, 20, 10, 10, 5],
    [10, 10, 20, 30, 30, 20, 10, 10],
    [20, 20, 30, 40, 40, 30, 20, 20],
    [50, 50, 50, 50, 50, 50, 50, 50],
    [80, 80, 80, 80, 80, 80, 80, 80],
    [0, 0, 0, 0, 0, 0, 0, 0],
];

const KNIGHT_PST: [[i32; 8]; 8] = [
    [-50, -40, -30, -30, -30, -30, -40, -50],
    [-40, -20, 0, 0, 0, 0, -20, -40],
    [-30, 0, 10, 15, 15, 10, 0, -30],
    [-30, 5, 15, 20, 20, 15, 5, -30],
    [-30, 0, 15, 20, 20, 15, 0, -30],
    [-30, 5, 10, 15, 15, 10, 5, -30],
    [-40, -20, 0, 5, 5, 0, -20, -40],
    [-50, -40, -30, -30, -30, -30, -40, -50],
];

const BISHOP_PST: [[i32; 8]; 8] = [
    [-20, -10, -10, -10, -10, -10, -10, -20],
    [-10, 0, 0, 0, 0, 0, 0, -10],
    [-10, 0, 5, 10, 10, 5, 0, -10],
    [-10, 5, 5, 10, 10, 5, 5, -10],
    [-10, 0, 10, 10, 10, 10, 0, -10],
    [-10, 10, 10, 10, 10, 10, 10, -10],
    [-10, 5, 0, 0, 0, 0, 5, -10],
    [-20, -10, -10, -10, -10, -10, -10, -20],
];

const ROOK_PST: [[i32; 8]; 8] = [
    [0, 0, 0, 0, 0, 0, 0, 0],
    [5, 10, 10, 10, 10, 10, 10, 5],
    [-5, 0, 0, 0, 0, 0, 0, -5],
    [-5, 0, 0, 0, 0, 0, 0, -5],
    [-5, 0, 0, 0, 0, 0, 0, -5],
    [-5, 0, 0, 0, 0, 0, 0, -5],
    [-5, 0, 0, 0, 0, 0, 0, -5],
    [0, 0, 0, 5, 5, 0, 0, 0],
];

const QUEEN_PST: [[i32; 8]; 8] = [
    [-20, -10, -10, -5, -5, -10, -10, -20],
    [-10, 0, 0, 0, 0, 0, 0, -10],
    [-10, 0, 5, 5, 5, 5, 0, -10],
    [-5, 0, 5, 5, 5, 5, 0, -5],
    [0, 0, 5, 5, 5, 5, 0, -5],
    [-10, 5, 5, 5, 5, 5, 0, -10],
    [-10, 0, 5, 0, 0, 0, 0, -10],
    [-20, -10, -10, -5, -5, -10, -10, -20],
];

const KING_MG_PST: [[i32; 8]; 8] = [
    [20, 30, 10, 0, 0, 10, 30, 20],
    [20, 20, 0, 0, 0, 0, 20, 20],
    [-10, -20, -20, -20, -20, -20, -20, -10],
    [-20, -30, -30, -40, -40, -30, -30, -20],
    [-30, -40, -40, -50, -50, -40, -40, -30],
    [-30, -40, -40, -50, -50, -40, -40, -30],
    [-30, -40, -40, -50, -50, -40, -40, -30],
    [-30, -40, -40, -50, -50, -40, -40, -30],
];

const KING_EG_PST: [[i32; 8]; 8] = [
    [-50, -30, -30, -30, -30, -30, -30, -50],
    [-30, -10, 0, 0, 0, 0, -10, -30],
    [-30, 0, 20, 30, 30, 20, 0, -30],
    [-30, 0, 30, 40, 40, 30, 0, -30],
    [-30, 0, 30, 40, 40, 30, 0, -30],
    [-30, 0, 20, 30, 30, 20, 0, -30],
    [-30, -10, 0, 0, 0, 0, -10, -30],
    [-50, -30, -30, -30, -30, -30, -30, -50],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::collections::HashSet;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const MATE_IN_ONE: &str = "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1";
    const FREE_QUEEN: &str = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
    const PROMOTION: &str = "8/P7/8/8/8/8/k6K/8 w - - 0 1";
    const STALEMATE: &str = "k7/8/1Q6/8/8/8/8/K7 b - - 0 1";

    fn run_at(fen: &str, max_depth: u32, time_ms: u64) -> Option<SearchOutput> {
        let board = Board::from_fen(fen).expect("test FEN must parse");
        let mut engine = create();
        let request = SearchRequest {
            engine_id: "deepseek",
            fen: fen.to_string(),
            request_id: 7,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 42,
        };

        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + Duration::from_millis(time_ms);
        let mut ctx = SearchContext {
            deadline,
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        engine.search(&board, &request, &mut ctx)
    }

    fn score_key(score: &Score) -> String {
        match score {
            Score::Cp(cp) => format!("cp:{cp}"),
            Score::Mate(n) => format!("mate:{n}"),
        }
    }

    fn assert_legal_ranking(fen: &str, out: &SearchOutput) {
        let board = Board::from_fen(fen).expect("test FEN must parse");
        let legal = board.legal_moves();
        assert_eq!(
            out.ranked.len(),
            legal.len(),
            "ranking must contain every legal move"
        );

        let mut seen = HashSet::new();
        for (i, candidate) in out.ranked.iter().enumerate() {
            assert_eq!(candidate.rank, i as u32 + 1, "ranks must be 1..=n");
            assert!(
                seen.insert(candidate.move_uci.clone()),
                "duplicate move {}",
                candidate.move_uci
            );
            assert!(
                legal.iter().any(|m| m.uci == candidate.move_uci),
                "illegal ranked move {}",
                candidate.move_uci
            );
            assert_eq!(
                candidate.pv.first().map(String::as_str),
                Some(candidate.move_uci.as_str()),
                "PV must start with the candidate move"
            );

            let mut position = board.clone();
            for uci in &candidate.pv {
                let m = position
                    .legal_moves()
                    .into_iter()
                    .find(|m| m.uci == *uci)
                    .unwrap_or_else(|| panic!("illegal PV move {uci} from {}", position.to_fen()));
                assert!(play_move(&mut position, &m), "PV move must be playable");
            }
        }
    }

    #[test]
    fn finds_mate_in_one_with_white_perspective() {
        let out = run_at(MATE_IN_ONE, 4, 2_000).expect("search must finish");
        assert_legal_ranking(MATE_IN_ONE, &out);
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert!(
            matches!(&out.ranked[0].score, Score::Mate(1)),
            "expected Mate(1), got {}",
            score_key(&out.ranked[0].score)
        );
    }

    #[test]
    fn captures_the_free_queen() {
        let out = run_at(FREE_QUEEN, 4, 2_000).expect("search must finish");
        assert_legal_ranking(FREE_QUEEN, &out);
        assert_eq!(out.ranked[0].move_uci, "d1d5");
    }

    #[test]
    fn promotes_to_queen() {
        let out = run_at(PROMOTION, 4, 2_000).expect("search must finish");
        assert_legal_ranking(PROMOTION, &out);
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
    }

    #[test]
    fn stalemate_returns_empty_ranking() {
        let out = run_at(STALEMATE, 4, 2_000).expect("search must finish");
        assert_eq!(out.depth, 0);
        assert!(out.ranked.is_empty());
    }

    #[test]
    fn fifty_ms_startpos_completes_at_least_depth_one() {
        let out = run_at(START, 4, 50).expect("50 ms must be enough for depth 1");
        assert!(out.depth >= 1, "depth was {}", out.depth);
        assert_legal_ranking(START, &out);
    }

    #[test]
    fn one_ms_startpos_returns_quickly() {
        let started = Instant::now();
        let _ = run_at(START, 4, 1);
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(2),
            "1 ms search took {elapsed:?}"
        );
    }

    #[test]
    fn black_mate_is_reported_with_the_correct_sign() {
        let fen = "8/8/8/8/8/1q6/2k5/K7 b - - 0 1";
        let out = run_at(fen, 4, 2_000).expect("search must finish");
        assert_legal_ranking(fen, &out);
        assert!(
            matches!(&out.ranked[0].score, Score::Mate(-1)),
            "expected Mate(-1), got {}",
            score_key(&out.ranked[0].score)
        );
    }

    #[test]
    fn same_inputs_produce_identical_outputs() {
        let first = run_at(START, 3, 10_000).expect("search must finish");
        let second = run_at(START, 3, 10_000).expect("search must finish");

        let signature = |out: &SearchOutput| {
            out.ranked
                .iter()
                .map(|c| {
                    (
                        c.rank,
                        score_key(&c.score),
                        c.depth,
                        c.move_uci.clone(),
                        c.pv.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(signature(&first), signature(&second));
    }

    #[test]
    fn depth_zero_still_returns_every_legal_move() {
        let out = run_at(START, 0, 1_000).expect("static ranking must finish");
        assert_eq!(out.depth, 0);
        assert_legal_ranking(START, &out);
    }

    #[test]
    fn already_cancelled_search_returns_none() {
        let board = Board::startpos();
        let mut engine = create();
        let request = SearchRequest {
            engine_id: "deepseek",
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth: 3,
            time_ms: 1_000,
            seed: 1,
        };
        let cancel = AtomicBool::new(true);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_secs(1),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        assert!(engine.search(&board, &request, &mut ctx).is_none());
    }
}
