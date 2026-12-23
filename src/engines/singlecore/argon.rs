//! Argon chess engine — original independent implementation for SimpleChess.
//!
//! Assumption note (ENGINE_SPEC.md §0): the template placeholders
//! `<engine-id>`, `<Author>`, and `<Name>` were left unfilled in `ENGINE_SPEC.md`,
//! so they are populated from this authoring model's identity (Gemini 4 Argon):
//! `id = "argon"`, `Author = "Argon"`, `Name = Argon` (`ArgonEngine`).
//!
//! Design summary:
//! - Iterative deepening root search with Principal Variation Search (PVS)
//!   and alpha-beta negamax inside each root move's subtree.
//! - Quiescence search over captures and promotions with delta pruning,
//!   plus full legal check-evasion generation at the horizon (`qply == 0`)
//!   and checkmate/stalemate/draw detection to eliminate horizon blindness.
//! - Move ordering via previous-depth root ranking, MVV-LVA for tactical
//!   moves, two killer moves per ply, history heuristic, and PST deltas.
//! - Zero-allocation tapered Middlegame/Endgame evaluation in a single
//!   piece pass: material, MG/EG piece-square tables, bitboard pawn
//!   structure (passed, isolated, doubled, phalanx, defended chains),
//!   bishop pair, rook open/semi-open files and 7th rank, king pawn shield,
//!   endgame king mop-up, and bitboard attack mobility.

use std::sync::atomic::Ordering;

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchPurpose,
    SearchRequest,
};

const MATE_SCORE: i32 = 100_000;
const MATE_THRESHOLD: i32 = 90_000;
const INFINITY: i32 = 120_000;
const MAX_PLY: usize = 64;
const MAX_QPLY: usize = 16;

const FILE_A: u64 = 0x0101_0101_0101_0101;
const FILE_H: u64 = 0x8080_8080_8080_8080;

// Tapered piece values (Middlegame, Endgame).
const MG_VALUE: [i32; 6] = [100, 315, 330, 500, 920, 20_000];
const EG_VALUE: [i32; 6] = [120, 305, 335, 530, 950, 20_000];
const PHASE_WEIGHT: [i32; 6] = [0, 1, 1, 2, 4, 0];
const MAX_PHASE: i32 = 24;

// Piece-square tables indexed in visual board layout (rank 8 = row 0 .. rank 1 = row 7).
// For White: index = (sq.0 ^ 56) as usize. For Black: index = sq.0 as usize.
#[rustfmt::skip]
const PAWN_MG: [i32; 64] = [
      0,   0,   0,   0,   0,   0,   0,   0,
     65,  70,  70,  75,  75,  70,  70,  65,
     22,  26,  32,  42,  42,  32,  26,  22,
     10,  14,  20,  32,  32,  20,  14,  10,
      4,   6,  12,  26,  26,  12,   6,   4,
      2,  -4,  -6,   8,   8,  -6,  -4,   2,
      4,   8,   8, -18, -18,   8,   8,   4,
      0,   0,   0,   0,   0,   0,   0,   0,
];

#[rustfmt::skip]
const PAWN_EG: [i32; 64] = [
      0,   0,   0,   0,   0,   0,   0,   0,
     95, 100, 100, 105, 105, 100, 100,  95,
     55,  60,  60,  65,  65,  60,  60,  55,
     28,  30,  32,  36,  36,  32,  30,  28,
     12,  14,  16,  20,  20,  16,  14,  12,
      4,   4,   6,   8,   8,   6,   4,   4,
      0,   0,   0,   0,   0,   0,   0,   0,
      0,   0,   0,   0,   0,   0,   0,   0,
];

#[rustfmt::skip]
const KNIGHT_MG: [i32; 64] = [
    -45, -35, -25, -20, -20, -25, -35, -45,
    -30, -15,   0,   6,   6,   0, -15, -30,
    -20,   6,  16,  22,  22,  16,   6, -20,
    -15,  10,  22,  28,  28,  22,  10, -15,
    -15,   8,  18,  24,  24,  18,   8, -15,
    -20,   4,  12,  16,  16,  12,   4, -20,
    -30, -18,  -4,   2,   2,  -4, -18, -30,
    -40, -28, -18, -14, -14, -18, -28, -40,
];

#[rustfmt::skip]
const KNIGHT_EG: [i32; 64] = [
    -35, -25, -18, -14, -14, -18, -25, -35,
    -22, -12,  -4,   2,   2,  -4, -12, -22,
    -14,  -2,  10,  16,  16,  10,  -2, -14,
    -10,   4,  16,  22,  22,  16,   4, -10,
    -10,   2,  14,  20,  20,  14,   2, -10,
    -16,  -4,   6,  12,  12,   6,  -4, -16,
    -24, -14,  -8,  -4,  -4,  -8, -14, -24,
    -35, -24, -16, -12, -12, -16, -24, -35,
];

#[rustfmt::skip]
const BISHOP_MG: [i32; 64] = [
    -20, -12, -12, -12, -12, -12, -12, -20,
    -10,   4,   2,   4,   4,   2,   4, -10,
    -10,   6,  12,  14,  14,  12,   6, -10,
     -8,   8,  14,  20,  20,  14,   8,  -8,
     -8,   6,  16,  18,  18,  16,   6,  -8,
    -10,  10,  12,  14,  14,  12,  10, -10,
    -10,  12,   4,   6,   6,   4,  12, -10,
    -18, -12, -14, -10, -10, -14, -12, -18,
];

#[rustfmt::skip]
const BISHOP_EG: [i32; 64] = [
    -16, -10,  -8,  -6,  -6,  -8, -10, -16,
    -10,  -2,   4,   6,   6,   4,  -2, -10,
     -6,   4,  10,  12,  12,  10,   4,  -6,
     -4,   6,  12,  16,  16,  12,   6,  -4,
     -4,   6,  12,  16,  16,  12,   6,  -4,
     -6,   4,  10,  12,  12,  10,   4,  -6,
    -10,  -2,   2,   4,   4,   2,  -2, -10,
    -16, -10,  -8,  -6,  -6,  -8, -10, -16,
];

#[rustfmt::skip]
const ROOK_MG: [i32; 64] = [
      4,   6,   8,  10,  10,   8,   6,   4,
     18,  22,  22,  24,  24,  22,  22,  18,
     -4,   0,   2,   4,   4,   2,   0,  -4,
     -6,  -2,   0,   2,   2,   0,  -2,  -6,
     -6,  -2,   0,   2,   2,   0,  -2,  -6,
     -6,  -2,   0,   2,   2,   0,  -2,  -6,
     -6,  -2,   2,   6,   6,   2,  -2,  -6,
      0,   2,   4,  10,  10,   4,   2,   0,
];

#[rustfmt::skip]
const ROOK_EG: [i32; 64] = [
     12,  14,  16,  16,  16,  16,  14,  12,
     16,  18,  20,  20,  20,  20,  18,  16,
      6,   8,   8,  10,  10,   8,   8,   6,
      4,   4,   6,   6,   6,   6,   4,   4,
      0,   2,   4,   4,   4,   4,   2,   0,
     -2,   0,   2,   2,   2,   2,   0,  -2,
     -4,  -2,   0,   0,   0,   0,  -2,  -4,
     -4,  -2,   0,   2,   2,   0,  -2,  -4,
];

#[rustfmt::skip]
const QUEEN_MG: [i32; 64] = [
    -18, -12,  -8,  -4,  -4,  -8, -12, -18,
     -8,   0,   4,   4,   4,   4,   0,  -8,
     -8,   4,   8,  10,  10,   8,   4,  -8,
     -4,   4,  10,  12,  12,  10,   4,  -4,
     -2,   4,  10,  12,  12,  10,   4,  -2,
     -8,   6,   8,  10,  10,   8,   6,  -8,
     -8,   2,   6,   6,   6,   6,   2,  -8,
    -18, -12,  -8,  -4,  -4,  -8, -12, -18,
];

#[rustfmt::skip]
const QUEEN_EG: [i32; 64] = [
    -16, -10,  -8,  -6,  -6,  -8, -10, -16,
    -10,   0,   6,   8,   8,   6,   0, -10,
     -6,   6,  14,  18,  18,  14,   6,  -6,
     -4,   8,  18,  24,  24,  18,   8,  -4,
     -4,   8,  18,  24,  24,  18,   8,  -4,
     -6,   6,  14,  18,  18,  14,   6,  -6,
    -10,   0,   6,   8,   8,   6,   0, -10,
    -16, -10,  -8,  -6,  -6,  -8, -10, -16,
];

#[rustfmt::skip]
const KING_MG: [i32; 64] = [
    -40, -50, -50, -60, -60, -50, -50, -40,
    -40, -50, -50, -60, -60, -50, -50, -40,
    -40, -50, -50, -60, -60, -50, -50, -40,
    -40, -50, -50, -60, -60, -50, -50, -40,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -20, -25, -30, -35, -35, -30, -25, -20,
     12,  14,  -8, -18, -18,  -8,  14,  12,
     18,  30,  16, -12,   0,  -8,  30,  20,
];

#[rustfmt::skip]
const KING_EG: [i32; 64] = [
    -45, -30, -22, -18, -18, -22, -30, -45,
    -28, -12,  -4,   0,   0,  -4, -12, -28,
    -20,  -4,  14,  20,  20,  14,  -4, -20,
    -16,   0,  20,  28,  28,  20,   0, -16,
    -16,   0,  20,  28,  28,  20,   0, -16,
    -20,  -4,  14,  20,  20,  14,  -4, -20,
    -28, -14,  -6,  -2,  -2,  -6, -14, -28,
    -45, -30, -22, -18, -18, -22, -30, -45,
];

const PASSED_PAWN_MG: [i32; 8] = [0, 6, 12, 22, 38, 65, 110, 0];
const PASSED_PAWN_EG: [i32; 8] = [0, 12, 22, 40, 68, 110, 175, 0];

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "argon",
        name: "Argon",
        author: "Argon",
        version: "0.1.1",
        description_key: "engine.argon.desc",
        multicore: false,
    }
}

pub struct ArgonEngine;

pub fn create() -> ArgonEngine {
    ArgonEngine
}

#[derive(Clone, Copy)]
struct Aborted;

struct SearchTables {
    killers: [[Option<(Square, Square)>; 2]; MAX_PLY],
    history: [[[i32; 64]; 64]; 2],
}

impl SearchTables {
    fn new() -> Self {
        Self {
            killers: [[None; 2]; MAX_PLY],
            history: [[[0; 64]; 64]; 2],
        }
    }

    fn record_quiet_cutoff(&mut self, color: Color, ply: usize, m: &Move, depth: u32) {
        if ply < MAX_PLY {
            let pair = (m.from, m.to);
            if self.killers[ply][0] != Some(pair) {
                self.killers[ply][1] = self.killers[ply][0];
                self.killers[ply][0] = Some(pair);
            }
        }
        let c_idx = usize::from(color == Color::Black);
        let f_idx = usize::from(m.from.0);
        let t_idx = usize::from(m.to.0);
        let bonus = (depth as i32) * (depth as i32);
        self.history[c_idx][f_idx][t_idx] =
            (self.history[c_idx][f_idx][t_idx] + bonus).min(25_000);
    }
}

#[inline]
fn kind_index(kind: PieceKind) -> usize {
    match kind {
        PieceKind::Pawn => 0,
        PieceKind::Knight => 1,
        PieceKind::Bishop => 2,
        PieceKind::Rook => 3,
        PieceKind::Queen => 4,
        PieceKind::King => 5,
    }
}

#[inline]
fn pst_index(sq: Square, color: Color) -> usize {
    match color {
        Color::White => usize::from(sq.0 ^ 56),
        Color::Black => usize::from(sq.0),
    }
}

#[inline]
fn pst_mg_eg(kind: PieceKind, sq: Square, color: Color) -> (i32, i32) {
    let idx = pst_index(sq, color);
    match kind {
        PieceKind::Pawn => (PAWN_MG[idx], PAWN_EG[idx]),
        PieceKind::Knight => (KNIGHT_MG[idx], KNIGHT_EG[idx]),
        PieceKind::Bishop => (BISHOP_MG[idx], BISHOP_EG[idx]),
        PieceKind::Rook => (ROOK_MG[idx], ROOK_EG[idx]),
        PieceKind::Queen => (QUEEN_MG[idx], QUEEN_EG[idx]),
        PieceKind::King => (KING_MG[idx], KING_EG[idx]),
    }
}

#[inline]
fn file_mask(file: u8) -> u64 {
    FILE_A << file
}

#[inline]
fn adj_files_mask(file: u8) -> u64 {
    let mut mask = 0u64;
    if file > 0 {
        mask |= FILE_A << (file - 1);
    }
    if file < 7 {
        mask |= FILE_A << (file + 1);
    }
    mask
}

#[inline]
fn front_span_mask(file: u8, rank: u8, color: Color) -> u64 {
    let files = file_mask(file) | adj_files_mask(file);
    match color {
        Color::White => {
            if rank >= 7 {
                0
            } else {
                let ranks_ahead = (!0u64) << ((rank + 1) * 8);
                files & ranks_ahead
            }
        }
        Color::Black => {
            if rank == 0 {
                0
            } else {
                let ranks_ahead = (1u64 << (rank * 8)) - 1;
                files & ranks_ahead
            }
        }
    }
}

#[inline]
fn corner_distance(sq: Square) -> i32 {
    let f = i32::from(sq.file());
    let r = i32::from(sq.rank());
    let df = (3 - f).max(f - 4);
    let dr = (3 - r).max(r - 4);
    df + dr
}

/// Static evaluation from the perspective of `board.turn()` in centipawns.
fn evaluate(board: &Board) -> i32 {
    let mut mg_white = 0i32;
    let mut eg_white = 0i32;
    let mut phase = 0i32;

    let mut white_pawns = 0u64;
    let mut black_pawns = 0u64;
    let mut white_bishops = 0u8;
    let mut black_bishops = 0u8;
    let mut white_king = Square(4);
    let mut black_king = Square(60);

    let mut rooks: [(Square, Color); 8] = [(Square(0), Color::White); 8];
    let mut rook_count = 0usize;

    for (sq, color, kind) in board.pieces_iter() {
        let k_idx = kind_index(kind);
        phase += PHASE_WEIGHT[k_idx];
        let (p_mg, p_eg) = pst_mg_eg(kind, sq, color);
        let mg = MG_VALUE[k_idx] + p_mg;
        let eg = EG_VALUE[k_idx] + p_eg;

        match color {
            Color::White => {
                mg_white += mg;
                eg_white += eg;
                match kind {
                    PieceKind::Pawn => white_pawns |= 1u64 << sq.0,
                    PieceKind::Bishop => white_bishops += 1,
                    PieceKind::Rook => {
                        if rook_count < rooks.len() {
                            rooks[rook_count] = (sq, Color::White);
                            rook_count += 1;
                        }
                    }
                    PieceKind::King => white_king = sq,
                    _ => {}
                }
            }
            Color::Black => {
                mg_white -= mg;
                eg_white -= eg;
                match kind {
                    PieceKind::Pawn => black_pawns |= 1u64 << sq.0,
                    PieceKind::Bishop => black_bishops += 1,
                    PieceKind::Rook => {
                        if rook_count < rooks.len() {
                            rooks[rook_count] = (sq, Color::Black);
                            rook_count += 1;
                        }
                    }
                    PieceKind::King => black_king = sq,
                    _ => {}
                }
            }
        }
    }

    // Bishop pair bonus.
    if white_bishops >= 2 {
        mg_white += 30;
        eg_white += 48;
    }
    if black_bishops >= 2 {
        mg_white -= 30;
        eg_white -= 48;
    }

    // Pawn structure: doubled and isolated pawns per file.
    for f in 0..8u8 {
        let f_mask = file_mask(f);
        let adj_mask = adj_files_mask(f);

        let w_on_file = (white_pawns & f_mask).count_ones() as i32;
        if w_on_file > 0 {
            if w_on_file > 1 {
                mg_white -= 12 * (w_on_file - 1);
                eg_white -= 18 * (w_on_file - 1);
            }
            if (white_pawns & adj_mask) == 0 {
                mg_white -= 14 * w_on_file;
                eg_white -= 16 * w_on_file;
            }
        }

        let b_on_file = (black_pawns & f_mask).count_ones() as i32;
        if b_on_file > 0 {
            if b_on_file > 1 {
                mg_white += 12 * (b_on_file - 1);
                eg_white += 18 * (b_on_file - 1);
            }
            if (black_pawns & adj_mask) == 0 {
                mg_white += 14 * b_on_file;
                eg_white += 16 * b_on_file;
            }
        }
    }

    // Passed pawns.
    let mut wp = white_pawns;
    while wp != 0 {
        let sq_idx = wp.trailing_zeros() as u8;
        wp &= wp - 1;
        let sq = Square(sq_idx);
        let span = front_span_mask(sq.file(), sq.rank(), Color::White);
        if (span & black_pawns) == 0 {
            let r = usize::from(sq.rank());
            mg_white += PASSED_PAWN_MG[r];
            eg_white += PASSED_PAWN_EG[r];
        }
    }

    let mut bp = black_pawns;
    while bp != 0 {
        let sq_idx = bp.trailing_zeros() as u8;
        bp &= bp - 1;
        let sq = Square(sq_idx);
        let span = front_span_mask(sq.file(), sq.rank(), Color::Black);
        if (span & white_pawns) == 0 {
            let r = usize::from(7 - sq.rank());
            mg_white -= PASSED_PAWN_MG[r];
            eg_white -= PASSED_PAWN_EG[r];
        }
    }

    // Pawn chains and phalanx.
    let w_defended = ((((white_pawns & !FILE_A) << 7) | ((white_pawns & !FILE_H) << 9))
        & white_pawns)
        .count_ones() as i32;
    let b_defended = ((((black_pawns & !FILE_A) >> 9) | ((black_pawns & !FILE_H) >> 7))
        & black_pawns)
        .count_ones() as i32;
    let w_phalanx = (((white_pawns & !FILE_A) >> 1) & white_pawns).count_ones() as i32;
    let b_phalanx = (((black_pawns & !FILE_A) >> 1) & black_pawns).count_ones() as i32;

    mg_white += 7 * (w_defended - b_defended) + 5 * (w_phalanx - b_phalanx);
    eg_white += 9 * (w_defended - b_defended) + 7 * (w_phalanx - b_phalanx);

    // Rooks on open / semi-open files and 7th rank.
    for &(sq, color) in &rooks[..rook_count] {
        let f_mask = file_mask(sq.file());
        match color {
            Color::White => {
                if (white_pawns & f_mask) == 0 {
                    if (black_pawns & f_mask) == 0 {
                        mg_white += 22;
                        eg_white += 14;
                    } else {
                        mg_white += 11;
                        eg_white += 8;
                    }
                }
                if sq.rank() == 6 && (black_king.rank() == 7 || (black_pawns & 0x00FF_0000_0000_0000) != 0)
                {
                    mg_white += 20;
                    eg_white += 28;
                }
            }
            Color::Black => {
                if (black_pawns & f_mask) == 0 {
                    if (white_pawns & f_mask) == 0 {
                        mg_white -= 22;
                        eg_white -= 14;
                    } else {
                        mg_white -= 11;
                        eg_white -= 8;
                    }
                }
                if sq.rank() == 1 && (white_king.rank() == 0 || (white_pawns & 0x0000_0000_0000_FF00) != 0)
                {
                    mg_white -= 20;
                    eg_white -= 28;
                }
            }
        }
    }

    // Middlegame king pawn shield when castled to a wing.
    if white_king.rank() <= 1 && (white_king.file() <= 2 || white_king.file() >= 5) {
        let shield_files = file_mask(white_king.file()) | adj_files_mask(white_king.file());
        let shield_ranks = 0x0000_0000_00FF_FF00u64;
        let shield = (white_pawns & shield_files & shield_ranks).count_ones() as i32;
        mg_white += 10 * shield;
    }
    if black_king.rank() >= 6 && (black_king.file() <= 2 || black_king.file() >= 5) {
        let shield_files = file_mask(black_king.file()) | adj_files_mask(black_king.file());
        let shield_ranks = 0x00FF_FF00_0000_0000u64;
        let shield = (black_pawns & shield_files & shield_ranks).count_ones() as i32;
        mg_white -= 10 * shield;
    }

    // Endgame mop-up: drive losing king to the edge and bring winning king closer.
    let king_dist = (i32::from(white_king.file()) - i32::from(black_king.file())).abs()
        + (i32::from(white_king.rank()) - i32::from(black_king.rank())).abs();
    if eg_white >= 300 {
        eg_white += 12 * corner_distance(black_king) + 5 * (14 - king_dist);
    } else if eg_white <= -300 {
        eg_white -= 12 * corner_distance(white_king) + 5 * (14 - king_dist);
    }

    // Attack mobility (bitboard union, zero allocation).
    let mobility_diff =
        (board.attacked_count(Color::White) as i32) - (board.attacked_count(Color::Black) as i32);
    mg_white += 3 * mobility_diff;
    eg_white += 2 * mobility_diff;

    let clamped_phase = phase.clamp(0, MAX_PHASE);
    let white_score =
        (mg_white * clamped_phase + eg_white * (MAX_PHASE - clamped_phase)) / MAX_PHASE;

    match board.turn() {
        Color::White => white_score,
        Color::Black => -white_score,
    }
}

/// Convert a root side-to-move score into a White-perspective `Score`.
fn to_white_perspective_score(stm_score: i32, root_turn: Color) -> Score {
    if stm_score >= MATE_THRESHOLD {
        let plies = (MATE_SCORE - stm_score).max(1);
        let moves = (plies + 1) / 2;
        match root_turn {
            Color::White => Score::Mate(moves),
            Color::Black => Score::Mate(-moves),
        }
    } else if stm_score <= -MATE_THRESHOLD {
        let plies = (MATE_SCORE + stm_score).max(1);
        let moves = (plies + 1) / 2;
        match root_turn {
            Color::White => Score::Mate(-moves),
            Color::Black => Score::Mate(moves),
        }
    } else {
        let white_cp = match root_turn {
            Color::White => stm_score,
            Color::Black => -stm_score,
        };
        Score::Cp(white_cp)
    }
}

/// Fast move-ordering score for alpha-beta nodes.
fn move_order_score(board: &Board, m: &Move, turn: Color, ply: usize, tables: &SearchTables) -> i32 {
    let mut score = 0i32;

    if let Some(promo) = m.promotion {
        score += 100_000 + promo.material_value() * 10;
    }

    if let Some(victim) = m.captured {
        let attacker_val = board
            .piece_at(m.from)
            .map(|(_, k)| k.material_value())
            .unwrap_or(100);
        score += 50_000 + victim.material_value() * 10 - attacker_val;
    } else if m.promotion.is_none() {
        if ply < MAX_PLY {
            let pair = (m.from, m.to);
            if tables.killers[ply][0] == Some(pair) {
                return 40_000;
            }
            if tables.killers[ply][1] == Some(pair) {
                return 35_000;
            }
        }
        let c_idx = usize::from(turn == Color::Black);
        score += tables.history[c_idx][usize::from(m.from.0)][usize::from(m.to.0)];
        if let Some((_, kind)) = board.piece_at(m.from) {
            let (from_mg, _) = pst_mg_eg(kind, m.from, turn);
            let (to_mg, _) = pst_mg_eg(kind, m.to, turn);
            score += (to_mg - from_mg) * 4;
        }
    }

    score
}

/// Quiescence search over tactical sequences (captures, promotions, and horizon check evasions).
fn quiescence(
    board: &Board,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    qply: usize,
    ctx: &mut SearchContext<'_>,
) -> Result<i32, Aborted> {
    if ctx.tick() {
        return Err(Aborted);
    }

    if board.is_terminal_draw() {
        return Ok(0);
    }

    if ply >= MAX_PLY || qply >= MAX_QPLY {
        return Ok(evaluate(board));
    }

    let in_check = board.is_check();

    // At the transition from main search into quiescence (qply == 0), if the side
    // to move is in check, search all legal evasions so checkmates and forced
    // check-tactics at the horizon are never missed.
    if in_check && qply == 0 {
        let moves = board.legal_moves();
        if moves.is_empty() {
            return Ok(-MATE_SCORE + (ply as i32));
        }

        let mut scored: Vec<(i32, Move)> = moves
            .into_iter()
            .map(|m| {
                let s = m.captured.map(|p| p.material_value() * 10).unwrap_or(0)
                    + m.promotion.map(|p| p.material_value() * 10).unwrap_or(0);
                (s, m)
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));

        let mut best = -INFINITY;
        for (_, m) in scored {
            let mut child = board.clone();
            child.play_trusted(&m);
            let score = -quiescence(&child, -beta, -alpha, ply + 1, qply + 1, ctx)?;
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
                if alpha >= beta {
                    break;
                }
            }
        }
        return Ok(best);
    }

    if in_check {
        if board.is_checkmate() {
            return Ok(-MATE_SCORE + (ply as i32));
        }
    } else if qply == 0 && board.is_stalemate() {
        return Ok(0);
    }

    let stand_pat = evaluate(board);
    if stand_pat >= beta {
        return Ok(stand_pat);
    }
    let mut best = stand_pat;
    if stand_pat > alpha {
        alpha = stand_pat;
    }

    let moves = board.legal_moves();
    let mut tactical: Vec<(i32, Move)> = moves
        .into_iter()
        .filter(|m| m.captured.is_some() || m.promotion.is_some())
        .map(|m| {
            let cap_val = m.captured.map(|p| p.material_value() * 10).unwrap_or(0);
            let promo_val = m.promotion.map(|p| p.material_value() * 10).unwrap_or(0);
            let att_val = board
                .piece_at(m.from)
                .map(|(_, k)| k.material_value())
                .unwrap_or(100);
            (cap_val + promo_val - att_val, m)
        })
        .collect();

    tactical.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));

    for (_, m) in tactical {
        // Delta pruning for non-promoting captures when not in check.
        if !in_check && m.promotion.is_none() {
            let max_gain = m.captured.map(|p| p.material_value()).unwrap_or(0) + 200;
            if stand_pat + max_gain < alpha {
                continue;
            }
        }

        let mut child = board.clone();
        child.play_trusted(&m);
        let score = -quiescence(&child, -beta, -alpha, ply + 1, qply + 1, ctx)?;
        if score > best {
            best = score;
        }
        if score > alpha {
            alpha = score;
            if alpha >= beta {
                break;
            }
        }
    }

    Ok(best)
}

/// Negamax alpha-beta search with Principal Variation Search (PVS) for `depth >= 1`.
fn negamax(
    board: &Board,
    depth: u32,
    mut alpha: i32,
    beta: i32,
    ply: usize,
    pv: &mut Vec<String>,
    tables: &mut SearchTables,
    ctx: &mut SearchContext<'_>,
) -> Result<i32, Aborted> {
    pv.clear();

    if depth == 0 || ply >= MAX_PLY {
        return quiescence(board, alpha, beta, ply, 0, ctx);
    }

    if ctx.tick() {
        return Err(Aborted);
    }

    if board.is_terminal_draw() {
        return Ok(0);
    }

    let moves = board.legal_moves();
    if moves.is_empty() {
        if board.is_check() {
            return Ok(-MATE_SCORE + (ply as i32));
        }
        return Ok(0);
    }

    let turn = board.turn();
    let mut ordered: Vec<(i32, Move)> = moves
        .into_iter()
        .map(|m| {
            let s = move_order_score(board, &m, turn, ply, tables);
            (s, m)
        })
        .collect();
    ordered.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));

    let mut best_score = -INFINITY;
    let mut child_pv = Vec::new();

    for (idx, (_, m)) in ordered.into_iter().enumerate() {
        let mut child = board.clone();
        child.play_trusted(&m);
        child_pv.clear();

        let score = if depth == 1 {
            -quiescence(&child, -beta, -alpha, ply + 1, 0, ctx)?
        } else if idx == 0 || depth <= 2 || beta >= INFINITY - 1 {
            -negamax(
                &child,
                depth - 1,
                -beta,
                -alpha,
                ply + 1,
                &mut child_pv,
                tables,
                ctx,
            )?
        } else {
            let null_score = -negamax(
                &child,
                depth - 1,
                -alpha - 1,
                -alpha,
                ply + 1,
                &mut child_pv,
                tables,
                ctx,
            )?;
            if null_score > alpha && null_score < beta {
                child_pv.clear();
                -negamax(
                    &child,
                    depth - 1,
                    -beta,
                    -alpha,
                    ply + 1,
                    &mut child_pv,
                    tables,
                    ctx,
                )?
            } else {
                null_score
            }
        };

        if score > best_score {
            best_score = score;
            if pv.is_empty() {
                pv.push(m.uci.clone());
                pv.extend(child_pv.iter().cloned());
            }
        }

        if score > alpha {
            alpha = score;
            pv.clear();
            pv.push(m.uci.clone());
            pv.extend(child_pv.iter().cloned());

            if alpha >= beta {
                if m.captured.is_none() && m.promotion.is_none() {
                    tables.record_quiet_cutoff(turn, ply, &m, depth);
                }
                break;
            }
        }
    }

    Ok(best_score)
}

/// Ensure the PV starts with `first_uci` and never leaves the legal move tree.
fn sanitize_pv(root_board: &Board, first_uci: &str, raw_pv: Vec<String>) -> Vec<String> {
    let mut b = root_board.clone();
    let mut clean = Vec::with_capacity(raw_pv.len().max(1));
    if b.play_uci(first_uci).is_err() {
        return vec![first_uci.to_string()];
    }
    clean.push(first_uci.to_string());

    for uci in raw_pv.into_iter().skip(1) {
        if b.play_uci(&uci).is_ok() {
            clean.push(uci);
        } else {
            break;
        }
    }
    clean
}

impl ChessEngine for ArgonEngine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        let _ = (req.engine_id, &req.fen, req.request_id, req.multipv, req.seed);
        let _ = match req.purpose {
            SearchPurpose::Opponent { level: _ }
            | SearchPurpose::Analysis
            | SearchPurpose::Match => (),
        };
        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }

        let root_moves = board.legal_moves();
        if root_moves.is_empty() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }

        let root_turn = board.turn();

        // Single legal move shortcut (spec §3.4): evaluate 1 ply without deep search.
        if root_moves.len() == 1 {
            let m = &root_moves[0];
            let mut child = board.clone();
            child.play_trusted(m);
            let stm_score = if child.is_checkmate() {
                MATE_SCORE - 1
            } else if child.is_draw() {
                0
            } else {
                -evaluate(&child)
            };
            let candidate = Candidate {
                rank: 1,
                score: to_white_perspective_score(stm_score, root_turn),
                depth: 1,
                move_uci: m.uci.clone(),
                pv: vec![m.uci.clone()],
            };
            let ranked = vec![candidate];
            if let Some(cb) = ctx.progress {
                cb(1, &ranked, ctx.nodes);
            }
            return Some(SearchOutput {
                depth: 1,
                nodes: ctx.nodes,
                ranked,
            });
        }

        let max_depth = req.max_depth.max(1);
        let mut tables = SearchTables::new();

        // Initial root move order for depth 1.
        let mut ordered_root: Vec<(i32, Move)> = root_moves
            .iter()
            .map(|m| {
                let s = move_order_score(board, m, root_turn, 0, &tables);
                (s, m.clone())
            })
            .collect();
        ordered_root.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));

        let mut last_completed: Option<SearchOutput> = None;

        for depth in 1..=max_depth {
            let mut iteration_results: Vec<(i32, i32, Move, Vec<String>)> =
                Vec::with_capacity(ordered_root.len());
            let mut aborted = false;
            let mut best_stm_so_far = -INFINITY;

            for (idx, (order_bias, m)) in ordered_root.iter().enumerate() {
                let mut child = board.clone();
                child.play_trusted(m);
                let mut child_pv = Vec::new();

                let child_beta = if depth == 1 || idx == 0 || best_stm_so_far <= -MATE_THRESHOLD {
                    INFINITY
                } else if best_stm_so_far >= MATE_THRESHOLD {
                    -best_stm_so_far + 1
                } else {
                    let floor = (best_stm_so_far - 150).max(-MATE_THRESHOLD + 100);
                    -floor
                };

                let child_res = if depth == 1 {
                    quiescence(&child, -INFINITY, INFINITY, 1, 0, ctx)
                } else {
                    negamax(
                        &child,
                        depth - 1,
                        -INFINITY,
                        child_beta,
                        1,
                        &mut child_pv,
                        &mut tables,
                        ctx,
                    )
                };

                match child_res {
                    Ok(child_score) => {
                        let stm_score = -child_score;
                        if stm_score > best_stm_so_far {
                            best_stm_so_far = stm_score;
                        }
                        let mut full_pv = Vec::with_capacity(1 + child_pv.len());
                        full_pv.push(m.uci.clone());
                        full_pv.extend(child_pv);
                        let clean_pv = sanitize_pv(board, &m.uci, full_pv);
                        iteration_results.push((stm_score, *order_bias, m.clone(), clean_pv));
                    }
                    Err(Aborted) => {
                        aborted = true;
                        break;
                    }
                }
            }

            if aborted {
                if ctx.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                if let Some(mut prev) = last_completed {
                    prev.nodes = ctx.nodes;
                    return Some(prev);
                }
                return Some(SearchOutput {
                    depth: 0,
                    nodes: ctx.nodes,
                    ranked: static_ranking(board, &root_moves, root_turn),
                });
            }

            // Sort best-first for the side to move (higher `stm_score` is better for `root_turn`),
            // breaking ties deterministically by initial move-order heuristic and UCI string.
            iteration_results.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.2.uci.cmp(&b.2.uci))
            });

            // Feed the new ranking order into the next iterative deepening pass.
            let total = iteration_results.len() as i32;
            ordered_root = iteration_results
                .iter()
                .enumerate()
                .map(|(i, (_, _, m, _))| (total - (i as i32), m.clone()))
                .collect();

            let ranked: Vec<Candidate> = iteration_results
                .into_iter()
                .enumerate()
                .map(|(i, (stm_score, _, m, pv))| Candidate {
                    rank: (i as u32) + 1,
                    score: to_white_perspective_score(stm_score, root_turn),
                    depth,
                    move_uci: m.uci,
                    pv,
                })
                .collect();

            if let Some(cb) = ctx.progress {
                cb(depth, &ranked, ctx.nodes);
            }

            last_completed = Some(SearchOutput {
                depth,
                nodes: ctx.nodes,
                ranked,
            });
        }

        last_completed
    }
}

/// Complete deterministic depth-0 static ranking of every legal root move,
/// used when a deadline abort happens before any depth completes.
fn static_ranking(board: &Board, root_moves: &[Move], root_turn: Color) -> Vec<Candidate> {
    let mut rows: Vec<(i32, Move, Vec<String>)> = root_moves
        .iter()
        .map(|m| {
            let mut child = board.clone();
            let _ = child.play_trusted(m);
            let stm_score = if child.is_checkmate() {
                MATE_SCORE - 1
            } else if child.is_draw() {
                0
            } else {
                -evaluate(&child)
            };
            (stm_score, m.clone(), vec![m.uci.clone()])
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));
    rows.into_iter()
        .enumerate()
        .map(|(i, (stm_score, m, pv))| Candidate {
            rank: (i + 1) as u32,
            score: to_white_perspective_score(stm_score, root_turn),
            depth: 0,
            move_uci: m.uci,
            pv,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn make_req(fen: &str, max_depth: u32, time_ms: u64) -> SearchRequest {
        SearchRequest {
            engine_id: "argon",
            fen: fen.to_string(),
            request_id: 1,
            purpose: SearchPurpose::Match,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 42,
        }
    }

    fn verify_ranked_legality_and_pvs(board: &Board, out: &SearchOutput) {
        let legal: HashSet<String> = board.legal_moves().into_iter().map(|m| m.uci).collect();
        assert_eq!(
            out.ranked.len(),
            legal.len(),
            "ranked count must equal legal move count"
        );

        let mut seen = HashSet::new();
        for (idx, cand) in out.ranked.iter().enumerate() {
            assert_eq!(cand.rank, (idx as u32) + 1, "ranks must be 1..=n");
            assert!(
                legal.contains(&cand.move_uci),
                "illegal root move returned: {}",
                cand.move_uci
            );
            assert!(
                seen.insert(cand.move_uci.clone()),
                "duplicate root move returned: {}",
                cand.move_uci
            );
            assert!(
                !cand.pv.is_empty() && cand.pv[0] == cand.move_uci,
                "PV must start with move_uci"
            );
            let mut b = board.clone();
            for uci in &cand.pv {
                assert!(
                    b.play_uci(uci).is_ok(),
                    "PV move '{}' leaves the legal tree from {}",
                    uci,
                    board.to_fen()
                );
            }
        }
    }

    #[test]
    fn conformance_mate_in_one() {
        let fen = "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let req = make_req(fen, 3, 2_000);
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let mut engine = create();
        let out = engine.search(&board, &req, &mut ctx).expect("must complete");
        verify_ranked_legality_and_pvs(&board, &out);
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert_eq!(out.ranked[0].score, Score::Mate(1));
    }

    #[test]
    fn conformance_free_queen() {
        let fen = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let req = make_req(fen, 3, 2_000);
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let mut engine = create();
        let out = engine.search(&board, &req, &mut ctx).expect("must complete");
        verify_ranked_legality_and_pvs(&board, &out);
        assert_eq!(out.ranked[0].move_uci, "d1d5");
    }

    #[test]
    fn conformance_promote_to_queen() {
        let fen = "8/P7/8/8/8/8/k6K/8 w - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let req = make_req(fen, 3, 2_000);
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let mut engine = create();
        let out = engine.search(&board, &req, &mut ctx).expect("must complete");
        verify_ranked_legality_and_pvs(&board, &out);
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
    }

    #[test]
    fn conformance_stalemate_empty_ranked() {
        let fen = "k7/8/1Q6/8/8/8/8/K7 b - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let req = make_req(fen, 3, 2_000);
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let mut engine = create();
        let out = engine.search(&board, &req, &mut ctx).expect("must return Some");
        assert!(out.ranked.is_empty());
        assert_eq!(out.depth, 0);
    }

    #[test]
    fn conformance_startpos_50ms_completes_depth_1() {
        let board = Board::startpos();
        let fen = board.to_fen();
        let req = make_req(&fen, 4, 50);
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let mut engine = create();
        let out = engine
            .search(&board, &req, &mut ctx)
            .expect("50ms from startpos must complete at least depth 1");
        assert!(out.depth >= 1);
        verify_ranked_legality_and_pvs(&board, &out);
    }

    #[test]
    fn conformance_startpos_1ms_returns_promptly() {
        let board = Board::startpos();
        let fen = board.to_fen();
        let req = make_req(&fen, 6, 1);
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let mut ctx = SearchContext {
            deadline: started + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let mut engine = create();
        let res = engine.search(&board, &req, &mut ctx);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "1ms budget took too long: {:?}",
            started.elapsed()
        );
        if let Some(out) = res {
            verify_ranked_legality_and_pvs(&board, &out);
        }
    }

    #[test]
    fn determinism_and_black_perspective_ranking() {
        let fen = "4r1k1/5ppp/8/8/8/8/5PPP/6K1 b - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        let req = make_req(fen, 3, 2_000);
        let cancel = AtomicBool::new(false);

        let mut ctx1 = SearchContext {
            deadline: Instant::now() + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let mut ctx2 = SearchContext {
            deadline: Instant::now() + Duration::from_millis(req.time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };

        let mut engine = create();
        let out1 = engine.search(&board, &req, &mut ctx1).unwrap();
        let out2 = engine.search(&board, &req, &mut ctx2).unwrap();

        verify_ranked_legality_and_pvs(&board, &out1);
        assert_eq!(out1.ranked[0].move_uci, "e8e1");
        assert_eq!(out1.ranked[0].score, Score::Mate(-1));
        assert_eq!(out1.ranked[0].move_uci, out2.ranked[0].move_uci);
        assert_eq!(out1.ranked[0].score, out2.ranked[0].score);
    }
}
