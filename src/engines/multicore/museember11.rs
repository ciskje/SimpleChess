//! Independent chess engine written by Muse Ember 1.1.
//!
//! Design: iterative-deepening negamax with alpha-beta pruning, a
//! quiescence search that resolves captures (and every legal evasion
//! when in check), one full-window search per root move with fresh
//! killer/history state, and a tapered hand-crafted evaluation
//! (middlegame/endgame piece-square tables interpolated by game
//! phase, plus mobility, pawn structure, king-safety and rook terms).
//! The multi-core search splits root moves deterministically across
//! scoped worker threads and merges exact per-move scores.

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    to_white_score, Candidate, ChessEngine, EngineInfo, SearchContext, SearchOutput, SearchRequest,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

const MATE: i32 = 100_000;
const INF: i32 = 200_000;
const MAX_PLY: usize = 128;
const PHASE_MAX: i32 = 24;
const MAX_WORKERS: usize = 16;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "museember11",
        name: "Muse Ember 1.1",
        author: "Muse Ember 1.1",
        version: "0.1.1",
        description_key: "engine.museember11.desc",
        multicore: true,
    }
}

pub struct MuseEmber11Engine {}

pub fn create() -> MuseEmber11Engine {
    MuseEmber11Engine {}
}

// ---------------------------------------------------------------------
// Evaluation: tapered hand-crafted terms (middlegame / endgame pairs
// interpolated by the non-pawn material phase, 0 = endgame, 24 = start).
// Tables are written from White's point of view, rank 8 first.
// ---------------------------------------------------------------------

const PAWN_MG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, 50, 50, 50, 50, 50, 50, 50, 50, 10, 10, 20, 30, 30, 20, 10, 10, 5, 5,
    10, 25, 25, 10, 5, 5, 0, 0, 0, 20, 20, 0, 0, 0, 5, -5, -10, 0, 0, -10, -5, 5, 5, 10, 10, -20,
    -20, 10, 10, 5, 0, 0, 0, 0, 0, 0, 0, 0,
];
const PAWN_EG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, 80, 80, 80, 80, 80, 80, 80, 80, 30, 35, 45, 55, 55, 45, 35, 30, 15, 20,
    30, 40, 40, 30, 20, 15, 5, 10, 15, 25, 25, 15, 10, 5, 0, 5, 5, 10, 10, 5, 5, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const KNIGHT_MG: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50, -40, -20, 0, 0, 0, 0, -20, -40, -30, 0, 10, 15, 15, 10,
    0, -30, -30, 5, 15, 20, 20, 15, 5, -30, -30, 0, 15, 20, 20, 15, 0, -30, -30, 5, 10, 15, 15, 10,
    5, -30, -40, -20, 0, 5, 5, 0, -20, -40, -50, -40, -30, -30, -30, -30, -40, -50,
];
const KNIGHT_EG: [i32; 64] = [
    -30, -20, -10, -10, -10, -10, -20, -30, -20, -10, 0, 5, 5, 0, -10, -20, -10, 0, 10, 15, 15, 10,
    0, -10, -10, 5, 15, 20, 20, 15, 5, -10, -10, 5, 15, 20, 20, 15, 5, -10, -10, 0, 10, 15, 15, 10,
    0, -10, -20, -10, 0, 5, 5, 0, -10, -20, -30, -20, -10, -10, -10, -10, -20, -30,
];
const BISHOP_MG: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5, 10, 10, 5, 0,
    -10, -10, 5, 5, 10, 10, 5, 5, -10, -10, 0, 10, 10, 10, 10, 0, -10, -10, 10, 10, 10, 10, 10, 10,
    -10, -10, 5, 0, 0, 0, 0, 5, -10, -20, -10, -10, -10, -10, -10, -10, -20,
];
const BISHOP_EG: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20, -10, 0, 5, 5, 5, 5, 0, -10, -10, 5, 10, 15, 15, 10, 5,
    -10, -10, 5, 15, 20, 20, 15, 5, -10, -10, 5, 15, 20, 20, 15, 5, -10, -10, 0, 10, 15, 15, 10, 0,
    -10, -10, 5, 0, 5, 5, 0, 5, -10, -20, -10, -10, -10, -10, -10, -10, -20,
];
const ROOK_MG: [i32; 64] = [
    0, 0, 0, 5, 5, 0, 0, 0, 5, 10, 10, 10, 10, 10, 10, 5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0,
    0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, 0, 0,
    0, 5, 5, 0, 0, 0,
];
const ROOK_EG: [i32; 64] = [
    0, 5, 5, 10, 10, 5, 5, 0, 10, 15, 15, 20, 20, 15, 15, 10, 0, 5, 5, 10, 10, 5, 5, 0, 0, 5, 5,
    10, 10, 5, 5, 0, 0, 5, 5, 10, 10, 5, 5, 0, 0, 5, 5, 10, 10, 5, 5, 0, 0, 5, 5, 10, 10, 5, 5, 0,
    0, 5, 5, 10, 10, 5, 5, 0,
];
const QUEEN_MG: [i32; 64] = [
    -20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5, 5, 5, 5, 0, -10,
    -5, 0, 5, 5, 5, 5, 0, -5, 0, 0, 5, 5, 5, 5, 0, -5, -10, 5, 5, 5, 5, 5, 0, -10, -10, 0, 5, 0, 0,
    0, 0, -10, -20, -10, -10, -5, -5, -10, -10, -20,
];
const QUEEN_EG: [i32; 64] = [
    -20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 5, 5, 5, 5, 0, -10, -10, 5, 10, 10, 10, 10, 5,
    -10, -5, 5, 10, 15, 15, 10, 5, -5, -5, 5, 15, 20, 20, 15, 5, -5, -10, 5, 10, 10, 10, 10, 5,
    -10, -10, 0, 5, 5, 5, 5, 0, -10, -20, -10, -10, -5, -5, -10, -10, -20,
];
const KING_MG: [i32; 64] = [
    -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40,
    -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -20, -30, -30, -40, -40, -30,
    -30, -20, -10, -20, -20, -20, -20, -20, -20, -10, 20, 20, 0, 0, 0, 0, 20, 20, 20, 30, 10, 0, 0,
    10, 30, 20,
];
const KING_EG: [i32; 64] = [
    -50, -40, -30, -20, -20, -30, -40, -50, -30, -20, -10, 0, 0, -10, -20, -30, -30, -10, 20, 30,
    30, 20, -10, -30, -30, -10, 30, 40, 40, 30, -10, -30, -30, -10, 30, 40, 40, 30, -10, -30, -30,
    -10, 20, 30, 30, 20, -10, -30, -30, -30, 0, 0, 0, 0, -30, -30, -50, -30, -30, -30, -30, -30,
    -30, -50,
];

// Passed-pawn bonus by relative advancement (index 0 = pawn on its
// starting rank, index 5 = pawn one step from promotion).
const PASSER_MG: [i32; 6] = [5, 10, 20, 35, 60, 100];
const PASSER_EG: [i32; 6] = [10, 20, 40, 70, 120, 200];

fn taper(mg: i32, eg: i32, phase: i32) -> i32 {
    (mg * phase + eg * (PHASE_MAX - phase)) / PHASE_MAX
}

fn piece_value(kind: PieceKind) -> (i32, i32) {
    match kind {
        PieceKind::Pawn => (100, 100),
        PieceKind::Knight => (320, 300),
        PieceKind::Bishop => (330, 350),
        PieceKind::Rook => (500, 520),
        PieceKind::Queen => (900, 950),
        PieceKind::King => (0, 0),
    }
}

fn phase_weight(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::Knight | PieceKind::Bishop => 1,
        PieceKind::Rook => 2,
        PieceKind::Queen => 4,
        _ => 0,
    }
}

fn pst_pair(kind: PieceKind, sq: Square, color: Color) -> (i32, i32) {
    let (file, rank) = (sq.file() as usize, sq.rank() as usize);
    let idx = if color == Color::White {
        (7 - rank) * 8 + file
    } else {
        rank * 8 + file
    };
    let (mg, eg) = match kind {
        PieceKind::Pawn => (&PAWN_MG, &PAWN_EG),
        PieceKind::Knight => (&KNIGHT_MG, &KNIGHT_EG),
        PieceKind::Bishop => (&BISHOP_MG, &BISHOP_EG),
        PieceKind::Rook => (&ROOK_MG, &ROOK_EG),
        PieceKind::Queen => (&QUEEN_MG, &QUEEN_EG),
        PieceKind::King => (&KING_MG, &KING_EG),
    };
    (mg[idx], eg[idx])
}

fn color_index(color: Color) -> usize {
    match color {
        Color::White => 0,
        Color::Black => 1,
    }
}

fn color_sign(color: Color) -> i32 {
    match color {
        Color::White => 1,
        Color::Black => -1,
    }
}

/// True when a pawn of `color` on `pawn_sq` attacks `target`.
fn pawn_attacks(color: Color, pawn_sq: Square, target: Square) -> bool {
    let dir: i32 = match color {
        Color::White => 1,
        Color::Black => -1,
    };
    target.rank() as i32 == pawn_sq.rank() as i32 + dir
        && (target.file() as i32 - pawn_sq.file() as i32).abs() == 1
}

enum MobilityStep {
    Empty,
    Blocked,
}

fn visit_target(
    occ: &[Option<(Color, PieceKind)>; 64],
    tf: i32,
    tr: i32,
    color: Color,
    enemy_king: Option<Square>,
    count: &mut i32,
    in_king_zone: &mut bool,
) -> MobilityStep {
    if !(0..8).contains(&tf) || !(0..8).contains(&tr) {
        return MobilityStep::Blocked;
    }
    if let Some(ksq) = enemy_king {
        let df = (tf - ksq.file() as i32).abs();
        let dr = (tr - ksq.rank() as i32).abs();
        if df <= 1 && dr <= 1 {
            *in_king_zone = true;
        }
    }
    match occ[(tr * 8 + tf) as usize] {
        None => {
            *count += 1;
            MobilityStep::Empty
        }
        Some((occupant_color, _)) if occupant_color == color => MobilityStep::Blocked,
        Some(_) => {
            *count += 1;
            MobilityStep::Blocked
        }
    }
}

/// Pseudo-legal reachable squares for a piece (own pieces block,
/// enemy pieces can be captured), plus whether it attacks a square
/// next to the enemy king.
fn mobility(
    occ: &[Option<(Color, PieceKind)>; 64],
    sq: Square,
    color: Color,
    kind: PieceKind,
    enemy_king: Option<Square>,
) -> (i32, bool) {
    let mut count = 0i32;
    let mut in_king_zone = false;
    let (f, r) = (sq.file() as i32, sq.rank() as i32);
    match kind {
        PieceKind::Knight => {
            for (df, dr) in [
                (1, 2),
                (2, 1),
                (2, -1),
                (1, -2),
                (-1, -2),
                (-2, -1),
                (-2, 1),
                (-1, 2),
            ] {
                visit_target(
                    occ,
                    f + df,
                    r + dr,
                    color,
                    enemy_king,
                    &mut count,
                    &mut in_king_zone,
                );
            }
        }
        PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
            let mut dirs: Vec<(i32, i32)> = Vec::new();
            if kind != PieceKind::Rook {
                dirs.extend([(1, 1), (1, -1), (-1, 1), (-1, -1)]);
            }
            if kind != PieceKind::Bishop {
                dirs.extend([(1, 0), (-1, 0), (0, 1), (0, -1)]);
            }
            for (df, dr) in dirs {
                let mut step = 1;
                loop {
                    match visit_target(
                        occ,
                        f + df * step,
                        r + dr * step,
                        color,
                        enemy_king,
                        &mut count,
                        &mut in_king_zone,
                    ) {
                        MobilityStep::Empty => step += 1,
                        MobilityStep::Blocked => break,
                    }
                }
            }
        }
        _ => {}
    }
    (count, in_king_zone)
}

fn mobility_weight(kind: PieceKind) -> (i32, i32, i32) {
    // (per-square middlegame, per-square endgame, square cap)
    match kind {
        PieceKind::Knight => (4, 6, 8),
        PieceKind::Bishop => (3, 5, 13),
        PieceKind::Rook => (2, 4, 14),
        PieceKind::Queen => (1, 2, 21),
        _ => (0, 0, 0),
    }
}

fn king_zone_weight(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::Knight | PieceKind::Bishop => 2,
        PieceKind::Rook => 3,
        PieceKind::Queen => 5,
        _ => 0,
    }
}

/// Static evaluation from White's point of view, in centipawns.
fn evaluate_white(board: &Board) -> i32 {
    let pieces: Vec<(Square, Color, PieceKind)> = board.pieces_iter().collect();
    let mut occ: [Option<(Color, PieceKind)>; 64] = [None; 64];
    let mut kings: [Option<Square>; 2] = [None, None];
    let mut pawn_squares: [Vec<Square>; 2] = [Vec::new(), Vec::new()];
    let mut bishop_count = [0i32; 2];
    let mut phase = 0i32;
    for &(sq, color, kind) in &pieces {
        occ[sq.0 as usize] = Some((color, kind));
        phase += phase_weight(kind);
        match kind {
            PieceKind::King => kings[color_index(color)] = Some(sq),
            PieceKind::Pawn => pawn_squares[color_index(color)].push(sq),
            PieceKind::Bishop => bishop_count[color_index(color)] += 1,
            _ => {}
        }
    }
    let phase = phase.clamp(0, PHASE_MAX);
    let mut score = 0i32;

    // Material (tapered piece values) and piece-square tables.
    for &(sq, color, kind) in &pieces {
        let sign = color_sign(color);
        let (vmg, veg) = piece_value(kind);
        score += sign * taper(vmg, veg, phase);
        let (pmg, peg) = pst_pair(kind, sq, color);
        score += sign * taper(pmg, peg, phase);
    }

    // Bishop pair.
    for idx in 0..2 {
        if bishop_count[idx] >= 2 {
            score += color_sign(if idx == 0 { Color::White } else { Color::Black })
                * taper(30, 50, phase);
        }
    }

    // Mobility, and enemy pieces attacking the king zone.
    let mut king_danger = [0i32; 2];
    for &(sq, color, kind) in &pieces {
        if matches!(kind, PieceKind::Pawn | PieceKind::King) {
            continue;
        }
        let enemy_king = kings[color_index(color.opposite())];
        let (count, in_zone) = mobility(&occ, sq, color, kind, enemy_king);
        let (mgw, egw, cap) = mobility_weight(kind);
        let capped = count.min(cap);
        score += color_sign(color) * taper(mgw * capped, egw * capped, phase);
        if in_zone {
            king_danger[color_index(color.opposite())] += king_zone_weight(kind);
        }
    }
    for idx in 0..2 {
        let sign = color_sign(if idx == 0 { Color::White } else { Color::Black });
        let danger = king_danger[idx].min(12);
        score -= sign * taper(6, 2, phase) * danger;
    }

    // Pawn structure and rook / outpost / bad-bishop terms.
    for idx in 0..2 {
        let color = if idx == 0 { Color::White } else { Color::Black };
        let sign = color_sign(color);
        let my_pawns = &pawn_squares[idx];
        let enemy_pawns = &pawn_squares[1 - idx];

        let mut file_counts = [0i32; 8];
        for sq in my_pawns {
            file_counts[sq.file() as usize] += 1;
        }
        for &count in &file_counts {
            if count > 1 {
                score -= sign * taper(12, 18, phase) * (count - 1);
            }
        }

        for &sq in my_pawns {
            let (file, rank) = (sq.file() as i32, sq.rank() as i32);
            let isolated = !my_pawns.iter().any(|p| (p.file() as i32 - file).abs() == 1);
            if isolated {
                score -= sign * taper(10, 15, phase);
            }
            let passed = !enemy_pawns.iter().any(|p| {
                (p.file() as i32 - file).abs() <= 1
                    && if color == Color::White {
                        p.rank() as i32 > rank
                    } else {
                        (p.rank() as i32) < rank
                    }
            });
            if passed {
                let rel = if color == Color::White {
                    rank
                } else {
                    7 - rank
                };
                let rel_idx = (rel - 1).clamp(0, 5) as usize;
                score += sign * taper(PASSER_MG[rel_idx], PASSER_EG[rel_idx], phase);
                if my_pawns.iter().any(|p| pawn_attacks(color, *p, sq)) {
                    score += sign * taper(10, 20, phase);
                }
            }
            // Pawn supported from behind on an adjacent file.
            let support_rank = if color == Color::White {
                rank - 1
            } else {
                rank + 1
            };
            let supported = my_pawns
                .iter()
                .any(|p| p.rank() as i32 == support_rank && (p.file() as i32 - file).abs() == 1);
            if supported {
                score += sign * taper(5, 5, phase);
            }
            // Pawn blocked head-on by an enemy pawn.
            let ahead_rank = if color == Color::White {
                rank + 1
            } else {
                rank - 1
            };
            let blocked = enemy_pawns
                .iter()
                .any(|p| p.file() as i32 == file && p.rank() as i32 == ahead_rank);
            if blocked {
                score -= sign * taper(8, 12, phase);
            }
        }
    }

    for &(sq, color, kind) in &pieces {
        let sign = color_sign(color);
        let idx = color_index(color);
        if kind == PieceKind::Rook {
            let file = sq.file();
            let any_pawn = pawn_squares[0]
                .iter()
                .chain(pawn_squares[1].iter())
                .any(|p| p.file() == file);
            let own_pawn = pawn_squares[idx].iter().any(|p| p.file() == file);
            if !any_pawn {
                score += sign * taper(18, 12, phase);
            } else if !own_pawn {
                score += sign * taper(9, 6, phase);
            }
            let on_seventh = if color == Color::White {
                sq.rank() == 6
            } else {
                sq.rank() == 1
            };
            if on_seventh {
                score += sign * taper(20, 30, phase);
            }
        }
        if matches!(kind, PieceKind::Knight | PieceKind::Bishop) {
            let advanced = if color == Color::White {
                sq.rank() >= 3
            } else {
                sq.rank() <= 4
            };
            if advanced {
                let defended = pawn_squares[idx]
                    .iter()
                    .any(|p| pawn_attacks(color, *p, sq));
                let enemy_idx = 1 - idx;
                let enemy_color = color.opposite();
                let pawn_attacked = pawn_squares[enemy_idx]
                    .iter()
                    .any(|p| pawn_attacks(enemy_color, *p, sq));
                if defended && !pawn_attacked {
                    let bonus = if kind == PieceKind::Knight {
                        taper(18, 10, phase)
                    } else {
                        taper(12, 8, phase)
                    };
                    score += sign * bonus;
                }
            }
        }
        if kind == PieceKind::Bishop {
            let bishop_parity = (sq.file() + sq.rank()) % 2;
            let same_color_pawns = pawn_squares[idx]
                .iter()
                .filter(|p| (p.file() + p.rank()) % 2 == bishop_parity)
                .count() as i32;
            if same_color_pawns >= 5 {
                score -= sign * taper(15, 10, phase);
            } else if same_color_pawns >= 4 {
                score -= sign * taper(8, 5, phase);
            }
        }
    }

    // King shelter: friendly pawns directly in front of the king, and
    // a penalty for a completely open king file (middlegame only).
    for idx in 0..2 {
        let color = if idx == 0 { Color::White } else { Color::Black };
        let sign = color_sign(color);
        let Some(ksq) = kings[idx] else { continue };
        let dir: i32 = match color {
            Color::White => 1,
            Color::Black => -1,
        };
        let front_rank = ksq.rank() as i32 + dir;
        if (0..8).contains(&front_rank) {
            for df in [-1i32, 0, 1] {
                let nf = ksq.file() as i32 + df;
                if (0..8).contains(&nf) {
                    let target = Square::from_coords(nf as u8, front_rank as u8);
                    if pawn_squares[idx].contains(&target) {
                        score += sign * taper(12, 0, phase);
                    }
                }
            }
        }
        if !pawn_squares[idx].iter().any(|p| p.file() == ksq.file()) {
            score -= sign * taper(10, 0, phase);
        }
    }

    // Tempo: a small bonus for the side to move.
    score += match board.turn() {
        Color::White => 6,
        Color::Black => -6,
    };

    score.clamp(-(MATE - 1000), MATE - 1000)
}

/// Static evaluation from the side-to-move point of view.
fn evaluate_stm(board: &Board) -> i32 {
    let white = evaluate_white(board);
    match board.turn() {
        Color::White => white,
        Color::Black => -white,
    }
}

// ---------------------------------------------------------------------
// Search: negamax alpha-beta + quiescence, move ordering by MVV-LVA,
// promotion, killers and history. No other state survives a call.
// ---------------------------------------------------------------------

trait Ticker {
    fn tick(&mut self) -> bool;
    fn aborted(&self) -> bool;
}

/// Worker-side ticker sharing the coordinator deadline/cancel pair
/// (the shared `SearchContext` itself cannot be ticked concurrently).
struct WorkerTicker<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    nodes: u64,
    aborted: bool,
}

impl<'a> WorkerTicker<'a> {
    fn new(deadline: Instant, cancel: &'a AtomicBool) -> Self {
        WorkerTicker {
            deadline,
            cancel,
            nodes: 0,
            aborted: false,
        }
    }
}

impl Ticker for WorkerTicker<'_> {
    fn tick(&mut self) -> bool {
        if self.aborted {
            return true;
        }
        self.nodes += 1;
        if self.nodes % 1024 == 0
            && (Instant::now() >= self.deadline || self.cancel.load(Ordering::Relaxed))
        {
            self.aborted = true;
        }
        self.aborted
    }

    fn aborted(&self) -> bool {
        self.aborted
    }
}

struct Heuristics {
    killers: Vec<[Option<String>; 2]>,
    history: [[[i32; 64]; 64]; 2],
}

impl Heuristics {
    fn new() -> Self {
        Heuristics {
            killers: vec![[None, None]; MAX_PLY],
            history: [[[0; 64]; 64]; 2],
        }
    }
}

fn sq_index(sq: Square) -> usize {
    sq.0 as usize
}

fn score_move(board: &Board, m: &Move, heuristics: &Heuristics, ply: usize) -> i32 {
    let mut score = 0i32;
    if let Some(captured) = m.captured {
        let attacker = board
            .piece_at(m.from)
            .map(|(_, kind)| kind.material_value())
            .unwrap_or(320);
        score += 10_000_000 + captured.material_value() * 10 - attacker / 10;
    }
    if let Some(promotion) = m.promotion {
        score += 9_000_000 + promotion.material_value() * 10;
    }
    if ply < heuristics.killers.len() {
        if let Some(killer) = &heuristics.killers[ply][0] {
            if *killer == m.uci {
                score += 5_000_000;
            }
        }
        if let Some(killer) = &heuristics.killers[ply][1] {
            if *killer == m.uci {
                score += 4_000_000;
            }
        }
    }
    let idx = color_index(board.turn());
    score += heuristics.history[idx][sq_index(m.from)][sq_index(m.to)];
    score
}

fn ordered_moves(
    board: &Board,
    moves: Vec<Move>,
    heuristics: &Heuristics,
    ply: usize,
) -> Vec<Move> {
    let mut scored: Vec<(i32, Move)> = moves
        .into_iter()
        .map(|m| {
            let s = score_move(board, &m, heuristics, ply);
            (s, m)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));
    scored.into_iter().map(|(_, m)| m).collect()
}

fn note_cutoff(heuristics: &mut Heuristics, board: &Board, m: &Move, ply: usize, depth: i32) {
    if ply < heuristics.killers.len()
        && heuristics.killers[ply][0].as_deref() != Some(m.uci.as_str())
    {
        heuristics.killers[ply][1] = heuristics.killers[ply][0].take();
        heuristics.killers[ply][0] = Some(m.uci.clone());
    }
    let idx = color_index(board.turn());
    let cell = &mut heuristics.history[idx][sq_index(m.from)][sq_index(m.to)];
    *cell = (*cell + depth * depth).min(1_000_000);
}

fn play_move(board: &Board, m: &Move) -> Option<Board> {
    let mut child = board.clone();
    if child.play_trusted(m) || child.play(m).is_ok() {
        Some(child)
    } else {
        None
    }
}

fn negamax<T: Ticker>(
    board: &Board,
    mut depth: i32,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    extension_used: bool,
    heuristics: &mut Heuristics,
    ticker: &mut T,
) -> (i32, Vec<String>) {
    if ticker.tick() {
        return (0, Vec::new());
    }
    if ply >= MAX_PLY {
        return (evaluate_stm(board), Vec::new());
    }
    let in_check = board.is_check();
    let mut extension_used = extension_used;
    if in_check && !extension_used {
        // One check extension per line: enough to see a mating reply
        // past the horizon without letting perpetual checks explode.
        depth += 1;
        extension_used = true;
    }
    if depth <= 0 {
        return quiescence(board, alpha, beta, ply, heuristics, ticker);
    }
    let moves = board.legal_moves();
    if moves.is_empty() {
        return (if in_check { -MATE + ply as i32 } else { 0 }, Vec::new());
    }
    if board.is_draw() {
        return (0, Vec::new());
    }
    let moves = ordered_moves(board, moves, heuristics, ply);
    let mut best_score = -INF;
    let mut best_pv: Vec<String> = Vec::new();
    for m in &moves {
        let Some(child) = play_move(board, m) else {
            continue;
        };
        let (child_score, child_pv) = negamax(
            &child,
            depth - 1,
            -beta,
            -alpha,
            ply + 1,
            extension_used,
            heuristics,
            ticker,
        );
        if ticker.aborted() {
            return (0, Vec::new());
        }
        let score = -child_score;
        if score > best_score {
            best_score = score;
            best_pv = vec![m.uci.clone()];
            best_pv.extend(child_pv);
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            if m.captured.is_none() && m.promotion.is_none() {
                let quiet_depth = depth.max(1);
                note_cutoff(heuristics, board, m, ply, quiet_depth);
            }
            break;
        }
    }
    if best_score == -INF {
        return (evaluate_stm(board), Vec::new());
    }
    (best_score, best_pv)
}

fn quiescence<T: Ticker>(
    board: &Board,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    heuristics: &mut Heuristics,
    ticker: &mut T,
) -> (i32, Vec<String>) {
    if ticker.tick() {
        return (0, Vec::new());
    }
    if ply >= MAX_PLY {
        return (evaluate_stm(board), Vec::new());
    }
    let in_check = board.is_check();
    let moves = board.legal_moves();
    if moves.is_empty() {
        return (if in_check { -MATE + ply as i32 } else { 0 }, Vec::new());
    }
    if board.is_draw() {
        return (0, Vec::new());
    }

    if in_check {
        // Every evasion is searched, so a mating net is scored as mate
        // instead of trusting the static evaluation.
        let moves = ordered_moves(board, moves, heuristics, ply);
        let mut best_score = -INF;
        let mut best_pv: Vec<String> = Vec::new();
        for m in &moves {
            let Some(child) = play_move(board, m) else {
                continue;
            };
            let (child_score, child_pv) =
                quiescence(&child, -beta, -alpha, ply + 1, heuristics, ticker);
            if ticker.aborted() {
                return (0, Vec::new());
            }
            let score = -child_score;
            if score > best_score {
                best_score = score;
                best_pv = vec![m.uci.clone()];
                best_pv.extend(child_pv);
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                break;
            }
        }
        if best_score == -INF {
            return (evaluate_stm(board), Vec::new());
        }
        return (best_score, best_pv);
    }

    let stand_pat = evaluate_stm(board);
    if stand_pat >= beta {
        return (stand_pat, Vec::new());
    }
    let mut best_score = stand_pat;
    if stand_pat > alpha {
        alpha = stand_pat;
    }
    let capture_moves: Vec<Move> = moves
        .into_iter()
        .filter(|m| m.captured.is_some() || m.promotion.is_some())
        .collect();
    let capture_moves = ordered_moves(board, capture_moves, heuristics, ply);
    let mut best_pv: Vec<String> = Vec::new();
    for m in &capture_moves {
        let Some(child) = play_move(board, m) else {
            continue;
        };
        let (child_score, child_pv) =
            quiescence(&child, -beta, -alpha, ply + 1, heuristics, ticker);
        if ticker.aborted() {
            return (0, Vec::new());
        }
        let score = -child_score;
        if score > best_score {
            best_score = score;
            best_pv = vec![m.uci.clone()];
            best_pv.extend(child_pv);
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            break;
        }
    }
    (best_score, best_pv)
}

struct RootResult {
    index: usize,
    score: i32,
    pv: Vec<String>,
}

/// Exact full-window score + PV for one root move, with fresh
/// heuristic state (this is what makes the result independent of
/// which worker computed it and of the worker count).
fn search_root_move<T: Ticker>(
    board: &Board,
    m: &Move,
    depth: u32,
    ticker: &mut T,
) -> (i32, Vec<String>) {
    let Some(child) = play_move(board, m) else {
        return (evaluate_stm(board), vec![m.uci.clone()]);
    };
    let mut heuristics = Heuristics::new();
    let (child_score, child_pv) = if depth == 0 {
        quiescence(&child, -INF, INF, 1, &mut heuristics, ticker)
    } else {
        negamax(
            &child,
            depth as i32 - 1,
            -INF,
            INF,
            1,
            false,
            &mut heuristics,
            ticker,
        )
    };
    let mut pv = vec![m.uci.clone()];
    pv.extend(child_pv);
    (-child_score, pv)
}

fn sequential_root_results<T: Ticker>(
    board: &Board,
    root_moves: &[Move],
    depth: u32,
    ticker: &mut T,
) -> (Vec<RootResult>, bool) {
    let mut results = Vec::with_capacity(root_moves.len());
    for (index, m) in root_moves.iter().enumerate() {
        let (score, pv) = search_root_move(board, m, depth, ticker);
        if ticker.aborted() {
            return (results, true);
        }
        results.push(RootResult { index, score, pv });
    }
    (results, false)
}

/// Depth-0 fallback: static score after each root move. Always a
/// complete, legal ranking (used only when time is already gone).
fn static_root_results(board: &Board, root_moves: &[Move]) -> Vec<RootResult> {
    let stm = board.turn();
    root_moves
        .iter()
        .enumerate()
        .map(|(index, m)| {
            let score = match play_move(board, m) {
                Some(child) => {
                    let white = evaluate_white(&child);
                    match stm {
                        Color::White => white,
                        Color::Black => -white,
                    }
                }
                None => evaluate_stm(board),
            };
            RootResult {
                index,
                score,
                pv: vec![m.uci.clone()],
            }
        })
        .collect()
}

fn build_candidates(
    results: Vec<RootResult>,
    root_moves: &[Move],
    depth: u32,
    stm: Color,
) -> Vec<Candidate> {
    let mut results = results;
    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| root_moves[a.index].uci.cmp(&root_moves[b.index].uci))
    });
    results
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            let move_uci = root_moves[r.index].uci.clone();
            let mut pv = r.pv;
            if pv.first() != Some(&move_uci) {
                pv.insert(0, move_uci.clone());
            }
            Candidate {
                rank: (i + 1) as u32,
                score: to_white_score(r.score, stm),
                depth,
                move_uci,
                pv,
            }
        })
        .collect()
}

impl ChessEngine for MuseEmber11Engine {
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
        let mut root_moves = board.legal_moves();
        if root_moves.is_empty() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }
        root_moves.sort_by(|a, b| a.uci.cmp(&b.uci));
        let stm = board.turn();

        if root_moves.len() == 1 {
            let depth = req.max_depth.min(1);
            let mut ticker = WorkerTicker::new(ctx.deadline, ctx.cancel);
            let (score, pv) = search_root_move(board, &root_moves[0], depth, &mut ticker);
            ctx.nodes += ticker.nodes;
            let ranked = build_candidates(
                vec![RootResult {
                    index: 0,
                    score,
                    pv,
                }],
                &root_moves,
                depth,
                stm,
            );
            return Some(SearchOutput {
                depth,
                nodes: ctx.nodes,
                ranked,
            });
        }

        if req.max_depth == 0 {
            let mut ticker = WorkerTicker::new(ctx.deadline, ctx.cancel);
            let (results, aborted) = sequential_root_results(board, &root_moves, 0, &mut ticker);
            ctx.nodes += ticker.nodes;
            let results = if aborted || results.len() != root_moves.len() {
                static_root_results(board, &root_moves)
            } else {
                results
            };
            if ctx.cancel.load(Ordering::Relaxed) {
                return None;
            }
            let ranked = build_candidates(results, &root_moves, 0, stm);
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked,
            });
        }

        let mut completed: Option<Vec<Candidate>> = None;
        let mut completed_depth = 0u32;
        for depth in 1..=req.max_depth {
            if depth > 1 && (Instant::now() >= ctx.deadline || ctx.cancel.load(Ordering::Relaxed)) {
                break;
            }
            let workers = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
                .min(root_moves.len())
                .min(MAX_WORKERS)
                .max(1);
            let (results, nodes_this_depth, aborted) = if workers <= 1 {
                let mut ticker = WorkerTicker::new(ctx.deadline, ctx.cancel);
                let (results, aborted) =
                    sequential_root_results(board, &root_moves, depth, &mut ticker);
                (results, ticker.nodes, aborted)
            } else {
                let next_index = AtomicUsize::new(0);
                let deadline = ctx.deadline;
                let cancel = ctx.cancel;
                let moves_ref = &root_moves;
                std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(workers);
                    for _ in 0..workers {
                        handles.push(scope.spawn(|| {
                            let mut ticker = WorkerTicker::new(deadline, cancel);
                            let mut mine = Vec::new();
                            loop {
                                if ticker.aborted() {
                                    break;
                                }
                                let index = next_index.fetch_add(1, Ordering::Relaxed);
                                if index >= moves_ref.len() {
                                    break;
                                }
                                let (score, pv) =
                                    search_root_move(board, &moves_ref[index], depth, &mut ticker);
                                if ticker.aborted() {
                                    break;
                                }
                                mine.push(RootResult { index, score, pv });
                            }
                            (mine, ticker.nodes, ticker.aborted())
                        }));
                    }
                    let mut all = Vec::new();
                    let mut nodes = 0u64;
                    let mut aborted_any = false;
                    for handle in handles {
                        match handle.join() {
                            Ok((mine, worker_nodes, aborted)) => {
                                all.extend(mine);
                                nodes += worker_nodes;
                                aborted_any |= aborted;
                            }
                            Err(_) => aborted_any = true,
                        }
                    }
                    (all, nodes, aborted_any)
                })
            };
            ctx.nodes += nodes_this_depth;
            if aborted || results.len() != root_moves.len() {
                break;
            }
            let best_score = results.iter().map(|r| r.score).max().unwrap_or(0);
            let candidates = build_candidates(results, &root_moves, depth, stm);
            if let Some(progress) = ctx.progress {
                progress(depth, &candidates, ctx.nodes);
            }
            completed_depth = depth;
            completed = Some(candidates);
            if best_score >= MATE - 1 {
                break;
            }
        }

        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }
        match completed {
            Some(ranked) => Some(SearchOutput {
                depth: completed_depth,
                nodes: ctx.nodes,
                ranked,
            }),
            None => {
                let results = static_root_results(board, &root_moves);
                let ranked = build_candidates(results, &root_moves, 0, stm);
                Some(SearchOutput {
                    depth: 0,
                    nodes: ctx.nodes,
                    ranked,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Score, SearchPurpose};
    use std::collections::HashSet;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn run_raw(board: &Board, max_depth: u32, time_ms: u64) -> (Option<SearchOutput>, Duration) {
        let req = SearchRequest {
            engine_id: info().id,
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Match,
            multipv: 0,
            max_depth,
            time_ms,
            seed: 42,
        };
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + Duration::from_millis(time_ms);
        let mut ctx = SearchContext::new(deadline, &cancel);
        let mut engine = create();
        let started = Instant::now();
        let output = engine.search(board, &req, &mut ctx);
        (output, started.elapsed())
    }

    fn run(fen: &str, max_depth: u32, time_ms: u64) -> SearchOutput {
        let board = Board::from_fen(fen).expect("test FEN must parse");
        let (output, _) = run_raw(&board, max_depth, time_ms);
        output.expect("search must return a ranking with a generous budget")
    }

    fn assert_complete_legal_pvs(fen: &str, output: &SearchOutput) {
        let board = Board::from_fen(fen).expect("test FEN must parse");
        let legal: HashSet<String> = board.legal_moves().iter().map(|m| m.uci.clone()).collect();
        assert_eq!(
            output.ranked.len(),
            legal.len(),
            "every legal root move must be ranked exactly once"
        );
        let mut seen = HashSet::new();
        for (i, candidate) in output.ranked.iter().enumerate() {
            assert_eq!(candidate.rank, (i + 1) as u32);
            assert!(
                legal.contains(&candidate.move_uci),
                "illegal move {}",
                candidate.move_uci
            );
            assert!(seen.insert(candidate.move_uci.clone()), "duplicate move");
            assert_eq!(candidate.pv.first(), Some(&candidate.move_uci));
            let mut replay = board.clone();
            for ply in &candidate.pv {
                replay
                    .play_uci(ply)
                    .unwrap_or_else(|e| panic!("PV move {ply} illegal: {e}"));
            }
        }
    }

    #[test]
    fn info_metadata_matches_identity() {
        let info = info();
        assert_eq!(info.id, "museember11");
        assert_eq!(info.name, "Muse Ember 1.1");
        assert_eq!(info.author, "Muse Ember 1.1");
        assert_eq!(info.version, "0.1.1");
        assert_eq!(info.description_key, "engine.museember11.desc");
        assert!(info.multicore);
    }

    #[test]
    fn mate_in_1_for_white() {
        let fen = "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1";
        let output = run(fen, 3, 10_000);
        assert_eq!(output.ranked[0].move_uci, "e1e8");
        assert_eq!(output.ranked[0].score, Score::Mate(1));
        assert_complete_legal_pvs(fen, &output);
    }

    #[test]
    fn free_queen_capture_for_white() {
        let fen = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
        let output = run(fen, 3, 10_000);
        assert_eq!(output.ranked[0].move_uci, "d1d5");
        assert!(output.ranked[0].score > Score::Cp(300));
        assert_complete_legal_pvs(fen, &output);
    }

    #[test]
    fn promotion_to_queen_is_best() {
        let fen = "8/P7/8/8/8/8/k6K/8 w - - 0 1";
        let output = run(fen, 3, 10_000);
        assert_eq!(output.ranked[0].move_uci, "a7a8q");
        assert_complete_legal_pvs(fen, &output);
    }

    #[test]
    fn free_queen_capture_for_black() {
        let fen = "3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1";
        let output = run(fen, 3, 10_000);
        assert_eq!(output.ranked[0].move_uci, "d8d4");
        assert!(output.ranked[0].score.white_value() < -200);
        assert_complete_legal_pvs(fen, &output);
    }

    #[test]
    fn mate_in_1_for_black() {
        let fen = "4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1";
        let output = run(fen, 3, 10_000);
        assert_eq!(output.ranked[0].move_uci, "e8e1");
        assert_eq!(output.ranked[0].score, Score::Mate(-1));
        assert_complete_legal_pvs(fen, &output);
    }

    #[test]
    fn stalemate_has_empty_ranking() {
        let fen = "k7/8/1Q6/8/8/8/8/K7 b - - 0 1";
        let output = run(fen, 3, 10_000);
        assert!(output.ranked.is_empty());
        assert_eq!(output.depth, 0);
    }

    #[test]
    fn startpos_50ms_completes_depth_1() {
        let board = Board::startpos();
        let (output, _) = run_raw(&board, 4, 50);
        let output = output.expect("50 ms from startpos must complete depth 1");
        assert!(output.depth >= 1);
        assert_complete_legal_pvs(&board.to_fen(), &output);
    }

    #[test]
    fn startpos_1ms_returns_promptly() {
        let board = Board::startpos();
        let (_, elapsed) = run_raw(&board, 4, 1);
        assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
    }

    #[test]
    fn same_position_same_seed_is_deterministic() {
        let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
        let first = run(fen, 2, 10_000);
        let second = run(fen, 2, 10_000);
        assert_eq!(first.ranked.len(), second.ranked.len());
        for (a, b) in first.ranked.iter().zip(second.ranked.iter()) {
            assert_eq!(a.move_uci, b.move_uci);
            assert_eq!(a.score, b.score);
            assert_eq!(a.pv, b.pv);
        }
    }

    #[test]
    fn evaluation_rewards_centralization_not_material_alone() {
        let edge = Board::from_fen("4k3/8/8/8/8/8/8/1N2K3 w - - 0 1").expect("FEN");
        let center = Board::from_fen("4k3/8/8/4N3/8/8/8/4K3 w - - 0 1").expect("FEN");
        assert!(
            evaluate_white(&center) > evaluate_white(&edge) + 50,
            "central knight must score clearly better than an edge knight"
        );
    }

    #[test]
    fn evaluation_rewards_pawn_shelter_and_advancement() {
        let sheltered = Board::from_fen("6k1/3q4/8/8/8/8/5PPP/3Q2K1 w - - 0 1").expect("FEN");
        let exposed = Board::from_fen("6k1/3q4/8/8/8/6K1/5PPP/3Q4 w - - 0 1").expect("FEN");
        assert!(
            evaluate_white(&sheltered) > evaluate_white(&exposed),
            "a king behind its pawns must score better than the same king exposed in front of them"
        );
        let passed_far = Board::from_fen("4k3/8/P7/8/8/8/8/4K3 w - - 0 1").expect("FEN");
        let passed_near = Board::from_fen("4k3/8/8/8/8/8/P7/4K3 w - - 0 1").expect("FEN");
        assert!(
            evaluate_white(&passed_far) > evaluate_white(&passed_near),
            "an advanced passed pawn must score better than a backward one"
        );
    }
}
