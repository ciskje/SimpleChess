//! DeepSeek 1214 — independent positional-evaluation engine (multi-core).
//!
//! Design, written from scratch against `ENGINE_SPEC.md`:
//! - Tapered evaluation: material, piece-square tables, pawn structure
//!   (doubled, isolated, passed, connected, space), bishop pair, bad
//!   bishop, rook open/semi-open files and seventh rank, knight
//!   outposts, king pawn shield / open files / attacker pressure, and
//!   mobility measured from the squares each side attacks.
//! - Negamax alpha-beta with quiescence (captures, promotions and check
//!   evasions), MVV-LVA plus killer/history ordering.
//! - Deterministic parallel root split: every legal root move is searched
//!   with a full window by exactly one worker, with per-root search
//!   state, so scores, ranking and PVs are identical for any worker
//!   count. Only a time abort can change a result.
//! - No transposition table (the board adapter exposes no position
//!   hash), no unsafe, no I/O, no randomness.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    to_white_score, Candidate, ChessEngine, EngineInfo, SearchContext, SearchOutput,
    SearchRequest,
};

const MATE: i32 = 100_000;
const MATE_THRESHOLD: i32 = MATE - 1_000;
const INF: i32 = 1_000_000;
const ABORT: i32 = i32::MIN / 2;
const MAX_PLY: usize = 96;
const MAX_QPLY: i32 = 8;
const MAX_WORKERS: usize = 16;
const PHASE_MAX: i32 = 24;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "deepseek1214",
        name: "DeepSeek 1214",
        author: "DeepSeek 1214",
        version: "0.1.0",
        description_key: "engine.deepseek1214.desc",
        multicore: true,
    }
}

pub struct DeepSeek1214Engine {}

pub fn create() -> DeepSeek1214Engine {
    DeepSeek1214Engine {}
}

// ---------------------------------------------------------------------------
// Piece-square tables, written from White's side with index 0 = a8 and
// index 63 = h1 (the usual visual layout). `pst_index` mirrors them.
// ---------------------------------------------------------------------------

const PAWN_MG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    50, 50, 50, 50, 50, 50, 50, 50,
    10, 10, 20, 30, 30, 20, 10, 10,
    5, 5, 10, 25, 25, 10, 5, 5,
    0, 0, 0, 20, 20, 0, 0, 0,
    5, -5, -10, 0, 0, -10, -5, 5,
    5, 10, 10, -20, -20, 10, 10, 5,
    0, 0, 0, 0, 0, 0, 0, 0,
];

const PAWN_EG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    80, 80, 80, 80, 80, 80, 80, 80,
    50, 50, 50, 50, 50, 50, 50, 50,
    30, 30, 30, 30, 30, 30, 30, 30,
    15, 15, 15, 15, 15, 15, 15, 15,
    5, 5, 5, 5, 5, 5, 5, 5,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
];

const KNIGHT_MG: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50,
    -40, -20, 0, 5, 5, 0, -20, -40,
    -30, 5, 10, 15, 15, 10, 5, -30,
    -30, 0, 15, 20, 20, 15, 0, -30,
    -30, 5, 15, 20, 20, 15, 5, -30,
    -30, 0, 10, 15, 15, 10, 0, -30,
    -40, -20, 0, 0, 0, 0, -20, -40,
    -50, -40, -30, -30, -30, -30, -40, -50,
];

const KNIGHT_EG: [i32; 64] = [
    -40, -30, -20, -20, -20, -20, -30, -40,
    -30, -10, 0, 5, 5, 0, -10, -30,
    -20, 0, 10, 15, 15, 10, 0, -20,
    -20, 5, 15, 20, 20, 15, 5, -20,
    -20, 5, 15, 20, 20, 15, 5, -20,
    -20, 0, 10, 15, 15, 10, 0, -20,
    -30, -10, 0, 5, 5, 0, -10, -30,
    -40, -30, -20, -20, -20, -20, -30, -40,
];

const BISHOP_MG: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20,
    -10, 5, 0, 0, 0, 0, 5, -10,
    -10, 10, 10, 10, 10, 10, 10, -10,
    -10, 0, 10, 10, 10, 10, 0, -10,
    -10, 5, 5, 10, 10, 5, 5, -10,
    -10, 0, 5, 10, 10, 5, 0, -10,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -20, -10, -10, -10, -10, -10, -10, -20,
];

const BISHOP_EG: [i32; 64] = [
    -10, -5, -5, -5, -5, -5, -5, -10,
    -5, 5, 0, 0, 0, 0, 5, -5,
    -5, 10, 10, 10, 10, 10, 10, -5,
    -5, 0, 10, 15, 15, 10, 0, -5,
    -5, 5, 10, 15, 15, 10, 5, -5,
    -5, 0, 10, 10, 10, 10, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -10, -5, -5, -5, -5, -5, -5, -10,
];

const ROOK_MG: [i32; 64] = [
    0, 0, 5, 10, 10, 5, 0, 0,
    10, 15, 15, 15, 15, 15, 15, 10,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    0, 0, 5, 10, 10, 5, 0, 0,
];

const ROOK_EG: [i32; 64] = [
    5, 5, 5, 5, 5, 5, 5, 5,
    15, 15, 15, 15, 15, 15, 15, 15,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
];

const QUEEN_MG: [i32; 64] = [
    -20, -10, -10, -5, -5, -10, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -10, 0, 5, 5, 5, 5, 0, -10,
    -5, 0, 5, 5, 5, 5, 0, -5,
    0, 0, 5, 5, 5, 5, 0, -5,
    -10, 5, 5, 5, 5, 5, 0, -10,
    -10, 0, 5, 0, 0, 0, 0, -10,
    -20, -10, -10, -5, -5, -10, -10, -20,
];

const QUEEN_EG: [i32; 64] = [
    -10, -5, -5, -5, -5, -5, -5, -10,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 5, 5, 5, 5, 0, -5,
    -5, 0, 5, 10, 10, 5, 0, -5,
    -5, 0, 5, 10, 10, 5, 0, -5,
    -5, 0, 5, 5, 5, 5, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -10, -5, -5, -5, -5, -5, -5, -10,
];

const KING_MG: [i32; 64] = [
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -20, -30, -30, -40, -40, -30, -30, -20,
    -10, -20, -20, -20, -20, -20, -20, -10,
    20, 20, 0, 0, 0, 0, 20, 20,
    20, 30, 10, 0, 0, 10, 30, 20,
];

const KING_EG: [i32; 64] = [
    -50, -40, -30, -20, -20, -30, -40, -50,
    -30, -20, -10, 0, 0, -10, -20, -30,
    -30, -10, 20, 30, 30, 20, -10, -30,
    -30, -10, 30, 40, 40, 30, -10, -30,
    -30, -10, 30, 40, 40, 30, -10, -30,
    -30, -10, 20, 30, 30, 20, -10, -30,
    -30, -30, 0, 0, 0, 0, -30, -30,
    -50, -30, -30, -30, -30, -30, -30, -50,
];

const PASSED_MG: [i32; 7] = [5, 10, 20, 35, 60, 100, 150];
const PASSED_EG: [i32; 7] = [10, 20, 35, 60, 100, 150, 200];

// ---------------------------------------------------------------------------
// Small board helpers.
// ---------------------------------------------------------------------------

fn color_index(color: Color) -> usize {
    match color {
        Color::White => 0,
        Color::Black => 1,
    }
}

fn pst_index(color: Color, sq: Square) -> usize {
    match color {
        Color::White => (sq.0 as usize) ^ 56,
        Color::Black => sq.0 as usize,
    }
}

fn piece_pst(kind: PieceKind, color: Color, sq: Square) -> (i32, i32) {
    let idx = pst_index(color, sq);
    let (mg, eg) = match kind {
        PieceKind::Pawn => (PAWN_MG[idx], PAWN_EG[idx]),
        PieceKind::Knight => (KNIGHT_MG[idx], KNIGHT_EG[idx]),
        PieceKind::Bishop => (BISHOP_MG[idx], BISHOP_EG[idx]),
        PieceKind::Rook => (ROOK_MG[idx], ROOK_EG[idx]),
        PieceKind::Queen => (QUEEN_MG[idx], QUEEN_EG[idx]),
        PieceKind::King => (KING_MG[idx], KING_EG[idx]),
    };
    let material = if kind == PieceKind::King {
        0
    } else {
        kind.material_value()
    };
    (material + mg, material + eg)
}

fn file_mask(file: u8) -> u64 {
    0x0101_0101_0101_0101u64 << file
}

fn adjacent_files_mask(file: u8) -> u64 {
    let mut mask = 0u64;
    if file > 0 {
        mask |= file_mask(file - 1);
    }
    if file < 7 {
        mask |= file_mask(file + 1);
    }
    mask
}

fn ranks_above(rank: u8) -> u64 {
    if rank >= 7 {
        0
    } else {
        u64::MAX << ((rank as u32 + 1) * 8)
    }
}

fn ranks_below(rank: u8) -> u64 {
    if rank == 0 {
        0
    } else {
        (1u64 << (rank as u32 * 8)) - 1
    }
}

fn chebyshev(a: Square, b: Square) -> i32 {
    let df = (a.file() as i32 - b.file() as i32).abs();
    let dr = (a.rank() as i32 - b.rank() as i32).abs();
    df.max(dr)
}

fn kind_code(kind: PieceKind) -> u8 {
    match kind {
        PieceKind::Pawn => 1,
        PieceKind::Knight => 2,
        PieceKind::Bishop => 3,
        PieceKind::Rook => 4,
        PieceKind::Queen => 5,
        PieceKind::King => 6,
    }
}

fn code_to_kind(code: u8) -> PieceKind {
    match code {
        1 => PieceKind::Pawn,
        2 => PieceKind::Knight,
        3 => PieceKind::Bishop,
        4 => PieceKind::Rook,
        5 => PieceKind::Queen,
        _ => PieceKind::King,
    }
}

fn encode_move(m: &Move) -> u16 {
    let promotion = match m.promotion {
        None => 0,
        Some(PieceKind::Knight) => 1,
        Some(PieceKind::Bishop) => 2,
        Some(PieceKind::Rook) => 3,
        Some(PieceKind::Queen) => 4,
        Some(PieceKind::King) | Some(PieceKind::Pawn) => 0,
    };
    (m.from.0 as u16) | ((m.to.0 as u16) << 6) | (promotion << 12)
}

fn decode_uci(key: u16) -> String {
    let from = Square((key & 63) as u8);
    let to = Square(((key >> 6) & 63) as u8);
    let mut uci = String::with_capacity(5);
    uci.push((b'a' + from.file()) as char);
    uci.push((b'1' + from.rank()) as char);
    uci.push((b'a' + to.file()) as char);
    uci.push((b'1' + to.rank()) as char);
    match (key >> 12) & 7 {
        1 => uci.push('n'),
        2 => uci.push('b'),
        3 => uci.push('r'),
        4 => uci.push('q'),
        _ => {}
    }
    uci
}

// ---------------------------------------------------------------------------
// Evaluation: `mg`/`eg` are White's perspective, flipped for the side to
// move at the end. Every term is deliberately positional; material is
// only the anchor.
// ---------------------------------------------------------------------------

fn evaluate(board: &Board) -> i32 {
    let mut mg = 0i32;
    let mut eg = 0i32;
    let mut phase = 0i32;
    let mut pawns = [0u64; 2];
    let mut bishops = [0i32; 2];
    let mut king_square = [None; 2];
    let mut pieces: [[(u8, u8); 16]; 2] = [[(0, 0); 16]; 2];
    let mut piece_count = [0usize; 2];

    for (sq, color, kind) in board.pieces_iter() {
        let ci = color_index(color);
        let (piece_mg, piece_eg) = piece_pst(kind, color, sq);
        if color == Color::White {
            mg += piece_mg;
            eg += piece_eg;
        } else {
            mg -= piece_mg;
            eg -= piece_eg;
        }
        match kind {
            PieceKind::King => king_square[ci] = Some(sq),
            PieceKind::Pawn => pawns[ci] |= 1u64 << sq.0,
            PieceKind::Knight | PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
                phase += match kind {
                    PieceKind::Knight | PieceKind::Bishop => 1,
                    PieceKind::Rook => 2,
                    PieceKind::Queen => 4,
                    _ => 0,
                };
                if kind == PieceKind::Bishop {
                    bishops[ci] += 1;
                }
                if piece_count[ci] < 16 {
                    pieces[ci][piece_count[ci]] = (sq.0, kind_code(kind));
                    piece_count[ci] += 1;
                }
            }
        }
    }

    // Pawn structure: doubled, isolated, passed (with king proximity in
    // the endgame), connected, and a small central-space bonus.
    for ci in 0..2 {
        let color = if ci == 0 { Color::White } else { Color::Black };
        let enemy = 1 - ci;
        let sign = if color == Color::White { 1 } else { -1 };
        let mut pawn_mg = 0i32;
        let mut pawn_eg = 0i32;
        let mut bb = pawns[ci];
        while bb != 0 {
            let idx = bb.trailing_zeros() as usize;
            bb &= bb - 1;
            let sq = Square(idx as u8);
            let file = sq.file();
            let rank = sq.rank();
            let relative_rank = if color == Color::White {
                rank as i32
            } else {
                7 - rank as i32
            };
            let file_count = (pawns[ci] & file_mask(file)).count_ones() as i32;
            if file_count > 1 {
                pawn_mg -= 10;
                pawn_eg -= 20;
            }
            if pawns[ci] & adjacent_files_mask(file) == 0 {
                pawn_mg -= 12;
                pawn_eg -= 18;
            }
            let ahead = if color == Color::White {
                ranks_above(rank)
            } else {
                ranks_below(rank)
            };
            let enemy_ahead =
                pawns[enemy] & (file_mask(file) | adjacent_files_mask(file)) & ahead;
            if enemy_ahead == 0 {
                let ri = (relative_rank.clamp(1, 7) - 1) as usize;
                pawn_mg += PASSED_MG[ri];
                pawn_eg += PASSED_EG[ri];
                if let (Some(own_king), Some(enemy_king)) =
                    (king_square[ci], king_square[enemy])
                {
                    let own_distance = chebyshev(own_king, sq);
                    let enemy_distance = chebyshev(enemy_king, sq);
                    pawn_eg += (7 - own_distance) * 3 + enemy_distance * 2;
                }
            }
            let support_rank = if color == Color::White {
                rank as i32 - 1
            } else {
                rank as i32 + 1
            };
            let mut connected = false;
            for df in [-1i32, 1] {
                let nf = file as i32 + df;
                if !(0..8).contains(&nf) {
                    continue;
                }
                for rr in [rank as i32, support_rank] {
                    if !(0..8).contains(&rr) {
                        continue;
                    }
                    let support = Square::from_coords(nf as u8, rr as u8);
                    if pawns[ci] & (1u64 << support.0) != 0 {
                        connected = true;
                    }
                }
            }
            if connected {
                pawn_mg += 6;
                pawn_eg += 10;
            }
            if (1..=3).contains(&relative_rank) && (2..=5).contains(&(file as i32)) {
                pawn_mg += 3;
            }
        }
        mg += sign * pawn_mg;
        eg += sign * pawn_eg;
    }

    // Piece-specific positional terms and king safety.
    for ci in 0..2 {
        let color = if ci == 0 { Color::White } else { Color::Black };
        let enemy = 1 - ci;
        let sign = if color == Color::White { 1 } else { -1 };
        let mut piece_mg = 0i32;
        let mut piece_eg = 0i32;

        if bishops[ci] >= 2 {
            piece_mg += 25;
            piece_eg += 40;
        }

        for i in 0..piece_count[ci] {
            let (idx, code) = pieces[ci][i];
            let sq = Square(idx);
            match code_to_kind(code) {
                PieceKind::Knight => {
                    if is_outpost(sq, color, pawns[ci], pawns[enemy]) {
                        piece_mg += 20;
                        piece_eg += 10;
                    }
                }
                PieceKind::Bishop => {
                    let square_color = (sq.file() + sq.rank()) & 1;
                    let mut own_pawns = 0i32;
                    let mut bb = pawns[ci];
                    while bb != 0 {
                        let pi = bb.trailing_zeros() as usize;
                        bb &= bb - 1;
                        let pawn_sq = Square(pi as u8);
                        if (pawn_sq.file() + pawn_sq.rank()) & 1 == square_color {
                            own_pawns += 1;
                        }
                    }
                    piece_mg -= own_pawns * 3;
                }
                PieceKind::Rook => {
                    let file = sq.file();
                    let friendly_pawns = pawns[ci] & file_mask(file);
                    let all_pawns = (pawns[0] | pawns[1]) & file_mask(file);
                    if all_pawns == 0 {
                        piece_mg += 20;
                        piece_eg += 15;
                    } else if friendly_pawns == 0 {
                        piece_mg += 10;
                        piece_eg += 8;
                    }
                    let relative_rank = if color == Color::White {
                        sq.rank()
                    } else {
                        7 - sq.rank()
                    };
                    if relative_rank == 6 {
                        piece_mg += 15;
                        piece_eg += 20;
                    }
                }
                _ => {}
            }
        }

        if let Some(king) = king_square[ci] {
            piece_mg += king_safety(king, color, pawns[ci], &pieces[enemy], piece_count[enemy]);
        }

        mg += sign * piece_mg;
        eg += sign * piece_eg;
    }

    // Mobility: distinct squares each side attacks. The board adapter
    // computes this as a bitboard union without allocating.
    let mobility = board.attacked_count(Color::White) as i32
        - board.attacked_count(Color::Black) as i32;
    mg += mobility * 2;
    eg += mobility;

    let phase = phase.clamp(0, PHASE_MAX);
    let score = (mg * phase + eg * (PHASE_MAX - phase)) / PHASE_MAX;
    let score = if board.turn() == Color::White {
        score
    } else {
        -score
    };
    score + 10 // tempo for the side to move
}

fn is_outpost(sq: Square, color: Color, own_pawns: u64, enemy_pawns: u64) -> bool {
    let file = sq.file() as i32;
    let rank = sq.rank() as i32;
    let support_rank = if color == Color::White { rank - 1 } else { rank + 1 };
    let mut defended = false;
    for df in [-1i32, 1] {
        let nf = file + df;
        if !(0..8).contains(&nf) || !(0..8).contains(&support_rank) {
            continue;
        }
        let support = Square::from_coords(nf as u8, support_rank as u8);
        if own_pawns & (1u64 << support.0) != 0 {
            defended = true;
        }
    }
    if !defended {
        return false;
    }
    for df in [-1i32, 0, 1] {
        let nf = file + df;
        if !(0..8).contains(&nf) {
            continue;
        }
        let mut bb = enemy_pawns & file_mask(nf as u8);
        while bb != 0 {
            let idx = bb.trailing_zeros() as usize;
            bb &= bb - 1;
            let enemy_rank = Square(idx as u8).rank() as i32;
            let can_attack = if color == Color::White {
                enemy_rank == rank + 1 || enemy_rank == rank + 2
            } else {
                enemy_rank == rank - 1 || enemy_rank == rank - 2
            };
            if can_attack {
                return false;
            }
        }
    }
    true
}

fn king_safety(
    king: Square,
    color: Color,
    own_pawns: u64,
    enemy_pieces: &[(u8, u8); 16],
    enemy_count: usize,
) -> i32 {
    let mut penalty = 0i32;
    let king_file = king.file() as i32;
    let king_rank = king.rank() as i32;
    let relative_rank = if color == Color::White {
        king_rank
    } else {
        7 - king_rank
    };

    if relative_rank <= 2 {
        for df in -1i32..=1 {
            let file = king_file + df;
            if !(0..8).contains(&file) {
                continue;
            }
            let mut shield = 0;
            for dr in 1i32..=2 {
                let rank = if color == Color::White {
                    king_rank + dr
                } else {
                    king_rank - dr
                };
                if !(0..8).contains(&rank) {
                    continue;
                }
                let sq = Square::from_coords(file as u8, rank as u8);
                if own_pawns & (1u64 << sq.0) != 0 {
                    shield += if dr == 1 { 10 } else { 5 };
                }
            }
            if shield == 0 {
                penalty -= 12;
            } else {
                penalty += shield;
            }
        }
        for df in -1i32..=1 {
            let file = king_file + df;
            if !(0..8).contains(&file) {
                continue;
            }
            if own_pawns & file_mask(file as u8) == 0 {
                penalty -= 10;
            }
        }
    }

    let mut danger = 0;
    for i in 0..enemy_count {
        let (idx, code) = enemy_pieces[i];
        let sq = Square(idx);
        if chebyshev(sq, king) <= 2 {
            danger += match code_to_kind(code) {
                PieceKind::Knight => 8,
                PieceKind::Bishop => 6,
                PieceKind::Rook => 10,
                PieceKind::Queen => 16,
                _ => 0,
            };
        }
    }
    penalty - danger
}

/// Score of the position after one root move, from the root side's
/// perspective. Used for the depth-0 ranking and the single-legal-move
/// shortcut (no search needed there).
fn evaluate_after_move(board: &Board, m: &Move) -> i32 {
    let mut child = board.clone();
    if !child.play_trusted(m) {
        return 0;
    }
    if child.is_checkmate() {
        return MATE - 1;
    }
    if child.is_stalemate() || child.is_terminal_draw() {
        return 0;
    }
    -evaluate(&child)
}

// ---------------------------------------------------------------------------
// Search: negamax alpha-beta plus quiescence.
// ---------------------------------------------------------------------------

struct SearchState<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    nodes: u64,
    aborted: bool,
    killers: [[u16; 2]; MAX_PLY],
    history: [[i32; 64]; 64],
    pv: [[u16; MAX_PLY]; MAX_PLY],
    pv_len: [u16; MAX_PLY],
}

impl<'a> SearchState<'a> {
    fn new(deadline: Instant, cancel: &'a AtomicBool) -> Self {
        SearchState {
            deadline,
            cancel,
            nodes: 0,
            aborted: false,
            killers: [[0; 2]; MAX_PLY],
            history: [[0; 64]; 64],
            pv: [[0; MAX_PLY]; MAX_PLY],
            pv_len: [0; MAX_PLY],
        }
    }

    /// Every root move is searched with fresh ordering tables: the
    /// result of a root move then depends only on the position, the
    /// move and the depth, never on the worker that picked it up.
    fn reset_for_root(&mut self) {
        self.aborted = false;
        self.killers = [[0; 2]; MAX_PLY];
        self.history = [[0; 64]; 64];
        self.pv_len = [0; MAX_PLY];
    }

    fn expired(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || Instant::now() >= self.deadline
    }

    fn enter_node(&mut self) -> bool {
        self.nodes += 1;
        if self.nodes % 1024 == 0 && self.expired() {
            self.aborted = true;
        }
        self.aborted
    }

    fn negamax(
        &mut self,
        board: &Board,
        depth: i32,
        ply: usize,
        mut alpha: i32,
        beta: i32,
    ) -> i32 {
        if self.enter_node() {
            return ABORT;
        }
        if ply >= MAX_PLY {
            return evaluate(board);
        }
        self.pv_len[ply] = 0;
        if depth <= 0 {
            return self.qsearch(board, ply, 0, alpha, beta);
        }
        if ply >= MAX_PLY - 1 {
            return evaluate(board);
        }
        if board.is_terminal_draw() {
            return 0;
        }

        let mut moves = board.legal_moves();
        if moves.is_empty() {
            return if board.is_check() {
                -MATE + ply as i32
            } else {
                0
            };
        }
        self.order_moves(board, &mut moves, ply);

        let mut best = -INF;
        for m in &moves {
            let mut child = board.clone();
            if !child.play_trusted(m) {
                continue;
            }
            let score = -self.negamax(&child, depth - 1, ply + 1, -beta, -alpha);
            if self.aborted {
                return ABORT;
            }
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
                self.set_pv(ply, m, ply + 1);
            }
            if alpha >= beta {
                if m.captured.is_none() && m.promotion.is_none() {
                    self.record_cutoff(m, ply, depth);
                }
                break;
            }
        }
        best
    }

    fn qsearch(
        &mut self,
        board: &Board,
        ply: usize,
        qply: i32,
        mut alpha: i32,
        beta: i32,
    ) -> i32 {
        if self.enter_node() {
            return ABORT;
        }
        if ply >= MAX_PLY {
            return evaluate(board);
        }
        self.pv_len[ply] = 0;
        if ply >= MAX_PLY - 1 {
            return evaluate(board);
        }
        if board.is_terminal_draw() {
            return 0;
        }

        let in_check = board.is_check();
        let mut moves = board.legal_moves();
        if moves.is_empty() {
            return if in_check {
                -MATE + ply as i32
            } else {
                0
            };
        }

        if in_check {
            if qply >= MAX_QPLY + 2 {
                return evaluate(board);
            }
        } else {
            let stand_pat = evaluate(board);
            if stand_pat >= beta {
                return stand_pat;
            }
            if stand_pat > alpha {
                alpha = stand_pat;
            }
            if qply >= MAX_QPLY {
                return alpha;
            }
            moves.retain(|m| m.captured.is_some() || m.promotion.is_some());
            if moves.is_empty() {
                return alpha;
            }
        }

        self.order_moves(board, &mut moves, ply);
        let mut best = if in_check { -INF } else { alpha };
        for m in &moves {
            let mut child = board.clone();
            if !child.play_trusted(m) {
                continue;
            }
            let score = -self.qsearch(&child, ply + 1, qply + 1, -beta, -alpha);
            if self.aborted {
                return ABORT;
            }
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
                self.set_pv(ply, m, ply + 1);
            }
            if alpha >= beta {
                break;
            }
        }
        best
    }

    fn set_pv(&mut self, ply: usize, m: &Move, child_ply: usize) {
        self.pv[ply][0] = encode_move(m);
        let child_len = (self.pv_len[child_ply] as usize).min(MAX_PLY - 1);
        for i in 0..child_len {
            self.pv[ply][i + 1] = self.pv[child_ply][i];
        }
        self.pv_len[ply] = (child_len + 1) as u16;
    }

    fn record_cutoff(&mut self, m: &Move, ply: usize, depth: i32) {
        let key = encode_move(m);
        if self.killers[ply][0] != key {
            self.killers[ply][1] = self.killers[ply][0];
            self.killers[ply][0] = key;
        }
        let slot = &mut self.history[m.from.0 as usize][m.to.0 as usize];
        *slot = (*slot + depth * depth).min(200_000);
    }

    fn move_order_score(&self, board: &Board, m: &Move, ply: usize) -> i32 {
        let mut score = 0;
        if let Some(promotion) = m.promotion {
            score += 1_000_000 + promotion.material_value();
        }
        if let Some(victim) = m.captured {
            let attacker = board
                .piece_at(m.from)
                .map(|(_, kind)| kind)
                .unwrap_or(PieceKind::Pawn);
            score += 500_000 + victim.material_value() * 16 - attacker.material_value();
        }
        if score == 0 {
            let key = encode_move(m);
            if self.killers[ply][0] == key {
                score += 400_000;
            } else if self.killers[ply][1] == key {
                score += 300_000;
            } else {
                score += self.history[m.from.0 as usize][m.to.0 as usize].min(200_000);
            }
        }
        score
    }

    fn order_moves(&self, board: &Board, moves: &mut [Move], ply: usize) {
        moves.sort_by(|a, b| {
            let sa = self.move_order_score(board, a, ply);
            let sb = self.move_order_score(board, b, ply);
            sb.cmp(&sa)
                .then_with(|| encode_move(a).cmp(&encode_move(b)))
        });
    }

    fn search_root_move(
        &mut self,
        board: &Board,
        m: &Move,
        depth: u32,
    ) -> Option<RootResult> {
        let mut child = board.clone();
        if !child.play_trusted(m) {
            self.aborted = true;
            return None;
        }
        let score = -self.negamax(&child, depth as i32 - 1, 1, -INF, INF);
        if self.aborted {
            return None;
        }
        let mut pv = Vec::with_capacity(self.pv_len[1] as usize + 1);
        pv.push(encode_move(m));
        pv.extend_from_slice(&self.pv[1][..self.pv_len[1] as usize]);
        Some(RootResult { score, pv })
    }
}

// ---------------------------------------------------------------------------
// Root search: deterministic full-window split across the available cores.
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
struct RootResult {
    score: i32,
    pv: Vec<u16>,
}

struct DepthOutcome {
    moves: Vec<RootResult>,
    nodes: u64,
    aborted: bool,
}

fn worker_count(root_moves: usize) -> usize {
    let cores = thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1);
    cores.min(root_moves).min(MAX_WORKERS).max(1)
}

fn search_depth_parallel(
    board: &Board,
    root_moves: &[Move],
    depth: u32,
    deadline: Instant,
    cancel: &AtomicBool,
) -> DepthOutcome {
    let workers = worker_count(root_moves.len());
    search_depth_with_workers(board, root_moves, depth, deadline, cancel, workers)
}

fn search_depth_with_workers(
    board: &Board,
    root_moves: &[Move],
    depth: u32,
    deadline: Instant,
    cancel: &AtomicBool,
    workers: usize,
) -> DepthOutcome {
    let workers = workers.min(root_moves.len()).max(1);
    if workers <= 1 {
        let mut state = SearchState::new(deadline, cancel);
        let mut results = Vec::with_capacity(root_moves.len());
        for m in root_moves {
            state.reset_for_root();
            if state.expired() {
                return DepthOutcome {
                    moves: Vec::new(),
                    nodes: state.nodes,
                    aborted: true,
                };
            }
            match state.search_root_move(board, m, depth) {
                Some(result) => results.push(result),
                None => {
                    return DepthOutcome {
                        moves: Vec::new(),
                        nodes: state.nodes,
                        aborted: true,
                    };
                }
            }
        }
        return DepthOutcome {
            moves: results,
            nodes: state.nodes,
            aborted: false,
        };
    }

    let parts: Vec<(Vec<(usize, RootResult)>, u64, bool)> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            handles.push(scope.spawn(move || {
                let mut state = SearchState::new(deadline, cancel);
                let mut results = Vec::new();
                for index in (worker..root_moves.len()).step_by(workers) {
                    state.reset_for_root();
                    if state.expired() {
                        return (results, state.nodes, true);
                    }
                    match state.search_root_move(board, &root_moves[index], depth) {
                        Some(result) => results.push((index, result)),
                        None => return (results, state.nodes, true),
                    }
                }
                (results, state.nodes, false)
            }));
        }
        handles
            .into_iter()
            .map(|handle| match handle.join() {
                Ok(part) => part,
                Err(_) => (Vec::new(), 0u64, true),
            })
            .collect()
    });

    let mut slots: Vec<Option<RootResult>> =
        (0..root_moves.len()).map(|_| None).collect();
    let mut nodes = 0u64;
    let mut aborted = false;
    for (part, part_nodes, part_aborted) in parts {
        nodes += part_nodes;
        aborted |= part_aborted;
        for (index, result) in part {
            if index < slots.len() {
                slots[index] = Some(result);
            }
        }
    }
    if aborted || slots.iter().any(|slot| slot.is_none()) {
        return DepthOutcome {
            moves: Vec::new(),
            nodes,
            aborted: true,
        };
    }
    let moves = slots.into_iter().map(|slot| slot.unwrap()).collect();
    DepthOutcome {
        moves,
        nodes,
        aborted: false,
    }
}

fn static_ranking(board: &Board, root_moves: &[Move]) -> Vec<RootResult> {
    root_moves
        .iter()
        .map(|m| RootResult {
            score: evaluate_after_move(board, m),
            pv: vec![encode_move(m)],
        })
        .collect()
}

fn build_candidates(
    side_to_move: Color,
    root_moves: &[Move],
    results: &[RootResult],
    depth: u32,
) -> Vec<Candidate> {
    let mut order: Vec<usize> = (0..results.len()).collect();
    order.sort_by(|&a, &b| {
        results[b]
            .score
            .cmp(&results[a].score)
            .then_with(|| root_moves[a].uci.cmp(&root_moves[b].uci))
    });
    order
        .into_iter()
        .enumerate()
        .map(|(rank, index)| {
            let result = &results[index];
            let mut pv = Vec::with_capacity(result.pv.len());
            for (i, key) in result.pv.iter().enumerate() {
                if i == 0 {
                    pv.push(root_moves[index].uci.clone());
                } else {
                    pv.push(decode_uci(*key));
                }
            }
            Candidate {
                rank: rank as u32 + 1,
                score: to_white_score(result.score, side_to_move),
                depth,
                move_uci: root_moves[index].uci.clone(),
                pv,
            }
        })
        .collect()
}

impl ChessEngine for DeepSeek1214Engine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        let root_moves = board.legal_moves();
        if root_moves.is_empty() || board.is_draw() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }
        if root_moves.len() == 1 {
            let m = &root_moves[0];
            let score = evaluate_after_move(board, m);
            let candidate = Candidate {
                rank: 1,
                score: to_white_score(score, board.turn()),
                depth: 0,
                move_uci: m.uci.clone(),
                pv: vec![m.uci.clone()],
            };
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: vec![candidate],
            });
        }

        let max_depth = req.max_depth.min(MAX_PLY as u32 - 2);
        if max_depth == 0 {
            let results = static_ranking(board, &root_moves);
            let ranked = build_candidates(board.turn(), &root_moves, &results, 0);
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked,
            });
        }

        let cancel = ctx.cancel;
        let deadline = ctx.deadline;
        let mut last: Option<Vec<RootResult>> = None;
        let mut completed = 0u32;
        let mut total_nodes = 0u64;

        for depth in 1..=max_depth {
            if Instant::now() >= deadline || cancel.load(Ordering::Relaxed) {
                break;
            }
            let outcome =
                search_depth_parallel(board, &root_moves, depth, deadline, cancel);
            total_nodes += outcome.nodes;
            if outcome.aborted {
                break;
            }
            last = Some(outcome.moves);
            completed = depth;
            let ranked = build_candidates(
                board.turn(),
                &root_moves,
                last.as_ref().unwrap(),
                completed,
            );
            if let Some(progress) = ctx.progress {
                progress(completed, &ranked, total_nodes);
            }
            let best = last
                .as_ref()
                .unwrap()
                .iter()
                .map(|result| result.score)
                .max()
                .unwrap_or(-INF);
            if best >= MATE_THRESHOLD {
                break;
            }
        }

        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let results = last?;
        let ranked = build_candidates(board.turn(), &root_moves, &results, completed);
        ctx.nodes = total_nodes;
        Some(SearchOutput {
            depth: completed,
            nodes: total_nodes,
            ranked,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Score, SearchContext, SearchPurpose, SearchRequest};
    use std::collections::HashSet;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn run(fen: &str, max_depth: u32, time_ms: u64) -> Option<SearchOutput> {
        let board = Board::from_fen(fen).expect("valid FEN");
        let mut engine = create();
        let cancel = AtomicBool::new(false);
        let req = SearchRequest {
            engine_id: info().id,
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 1,
        };
        let mut ctx = SearchContext::new(
            Instant::now() + Duration::from_millis(time_ms.max(1)),
            &cancel,
        );
        engine.search(&board, &req, &mut ctx)
    }

    fn assert_ranking_consistent(fen: &str, out: &SearchOutput) {
        let board = Board::from_fen(fen).expect("valid FEN");
        let legal: Vec<String> = board.legal_moves().into_iter().map(|m| m.uci).collect();
        assert_eq!(out.ranked.len(), legal.len(), "every legal move once: {fen}");
        let mut seen = HashSet::new();
        for (i, cand) in out.ranked.iter().enumerate() {
            assert_eq!(cand.rank, i as u32 + 1);
            assert!(legal.contains(&cand.move_uci), "illegal {}", cand.move_uci);
            assert!(
                seen.insert(cand.move_uci.clone()),
                "duplicate {}",
                cand.move_uci
            );
            assert_eq!(
                cand.pv.first(),
                Some(&cand.move_uci),
                "PV must start with its move"
            );
            let mut b = board.clone();
            for uci in &cand.pv {
                assert!(
                    b.legal_moves().iter().any(|m| m.uci == *uci),
                    "PV move {uci} illegal in {fen}"
                );
                b.play_uci(uci).expect("PV move plays");
            }
        }
    }

    #[test]
    fn mate_in_one() {
        let fen = "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1";
        let out = run(fen, 3, 10_000).expect("answer");
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert_eq!(out.ranked[0].score, Score::Mate(1));
        assert_ranking_consistent(fen, &out);
    }

    #[test]
    fn free_queen_is_captured() {
        let fen = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
        let out = run(fen, 3, 10_000).expect("answer");
        assert_eq!(out.ranked[0].move_uci, "d1d5");
        assert!(out.ranked[0].score.white_value() > 300);
        assert_ranking_consistent(fen, &out);
    }

    #[test]
    fn promotion_picks_queen() {
        let fen = "8/P7/8/8/8/8/k6K/8 w - - 0 1";
        let out = run(fen, 3, 10_000).expect("answer");
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
        assert_ranking_consistent(fen, &out);
    }

    #[test]
    fn black_to_move_wins_free_queen() {
        let fen = "3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1";
        let out = run(fen, 3, 10_000).expect("answer");
        assert_eq!(out.ranked[0].move_uci, "d8d4");
        assert!(out.ranked[0].score.white_value() < -300);
        assert_ranking_consistent(fen, &out);
    }

    #[test]
    fn black_to_move_delivers_mate_in_one() {
        let fen = "4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1";
        let out = run(fen, 3, 10_000).expect("answer");
        assert_eq!(out.ranked[0].move_uci, "e8e1");
        assert_eq!(out.ranked[0].score, Score::Mate(-1));
        assert_ranking_consistent(fen, &out);
    }

    #[test]
    fn stalemate_returns_empty_ranking() {
        let fen = "k7/8/1Q6/8/8/8/8/K7 b - - 0 1";
        let out = run(fen, 3, 10_000).expect("answer");
        assert!(out.ranked.is_empty());
        assert_eq!(out.depth, 0);
    }

    #[test]
    fn start_position_budget_returns_completed_depth() {
        let out = run("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 4, 50)
            .expect("answer");
        assert!(out.depth >= 1, "depth 1 must complete within 50 ms");
    }

    #[test]
    fn tiny_budget_returns_promptly() {
        let started = Instant::now();
        let _ = run("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 4, 1);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "search ignored its deadline"
        );
    }

    #[test]
    fn ranked_moves_and_pvs_are_legal() {
        let positions = [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1",
            "3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1",
        ];
        for fen in positions {
            let out = run(fen, 3, 10_000).expect("answer");
            assert_ranking_consistent(fen, &out);
        }
    }

    #[test]
    fn tmp_eval_debug() {
        let b = Board::startpos();
        eprintln!("start eval stm={}", evaluate(&b));
        for u in ["b1c3", "g1f3", "e2e4", "d2d4", "e2e3", "b1a3"] {
            let mut c = Board::startpos();
            c.play_uci(u).unwrap();
            eprintln!("after {u}: raw stm={} white={}", evaluate(&c), -evaluate(&c));
            let out = run(&c.to_fen(), 1, 1000).expect("out");
            eprintln!("  black best d1: {} {} pv={:?}", out.ranked[0].move_uci, out.ranked[0].score.format(), out.ranked[0].pv);
            let mut d = c.clone();
            d.play_uci(&out.ranked[0].move_uci).unwrap();
            eprintln!("    after reply white-persp stm={}", if d.turn()==Color::White {evaluate(&d)} else {-evaluate(&d)});
        }
        for (u, d) in [("b1c3",2u32),("e2e4",2),("d2d4",2),("e2e3",2)] {
            let mut c = Board::startpos();
            c.play_uci(u).unwrap();
            let out = run(&c.to_fen(), d, 2000).expect("out");
            eprintln!("root {u} d{d}:", );
            for cand in out.ranked.iter().take(5) {
                eprintln!("   {} {} pv={:?}", cand.move_uci, cand.score.format(), cand.pv);
            }
        }
    }

    #[test]
    fn ranking_is_identical_for_any_worker_count() {
        let board = Board::startpos();
        let root_moves = board.legal_moves();
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut reference: Option<Vec<RootResult>> = None;
        for workers in 1..=root_moves.len().min(8) {
            let outcome =
                search_depth_with_workers(&board, &root_moves, 2, deadline, &cancel, workers);
            assert!(!outcome.aborted, "worker count {workers}");
            assert_eq!(outcome.moves.len(), root_moves.len());
            if reference.is_none() {
                reference = Some(outcome.moves);
            } else {
                assert_eq!(
                    &outcome.moves,
                    reference.as_ref().unwrap(),
                    "worker count {workers}"
                );
            }
        }
    }
}
