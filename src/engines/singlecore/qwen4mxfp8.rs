//! Qwen4-MXFP8 — single-core chess engine (registry id `qwen4mxfp8sc`).
//!
//! Independent implementation from `ENGINE_SPEC.md` (blind session:
//! no other engine module, no `src/engine.rs` internals, no PLAN.md
//! §5.3–5.5/§5.9, no git-history recovery were read).
//!
//! Design in five lines:
//! 1. Single-threaded iterative-deepening negamax with alpha-beta,
//!    full-window root search per move, quiescence (captures +
//!    promotions, victim-value ordering, delta pruning).
//! 2. Move ordering: captures/promotions first (victim value), then
//!    killers, then a from–to history bonus; simple late-move
//!    reduction with re-search on surprise.
//! 3. Rich tapered positional evaluation: material + piece-square
//!    tables interpolated by game phase, pawn structure (doubled,
//!    isolated, passed), bishop pair / bad bishop, rook open/semi-open
//!    files and 7th rank, knight outposts, king pawn shelter, mobility
//!    (attacked-square counts), space, pawn threats, tempo.
//! 4. Mate handling: checkmate returns `-(MATE - ply)`; the root
//!    converts to `Score::Mate(n)` preferring faster mates; every root
//!    candidate is White-perspective.
//! 5. Deterministic: no randomness at all (the request seed is
//!    intentionally unused), stable ties broken by UCI order;
//!    `ctx.tick()` polled at every node and between root moves.
//!
//! Assumptions (ENGINE_SPEC.md §0): the spec template names the
//! multi-core folder; this is an explicitly assigned single-core
//! variant, so the file lives in `singlecore/` (owner request
//! 2026-12-18: file name drops the `sc` suffix, registry id keeps
//! it). The public `Score` is built directly from the internal mate
//! encoding instead of `to_white_score`, whose exact mate mapping the
//! spec does not pin down.

use std::sync::atomic::Ordering;

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Mate is encoded as `MATE - ply_from_root` (sign: side to move).
const MATE: i32 = 100_000;
/// Internal scores with |score| >= this are mate scores.
const MATE_THRESHOLD: i32 = 90_000;
const INF: i32 = 1_000_000;
/// Hard cap on search ply (bounds check extensions and killer table).
const MAX_PLY: u32 = 64;
/// Small bonus for the side to move at leaves.
const TEMPO: i32 = 8;
/// Phase units per piece type (pawn/king 0); opening total = 24.
const PHASE_N: i32 = 1;
const PHASE_B: i32 = 1;
const PHASE_R: i32 = 2;
const PHASE_Q: i32 = 4;
const PHASE_MAX: i32 = 24;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "qwen4mxfp8sc",
        name: "Qwen4-MXFP8",
        author: "Qwen4-MXFP8",
        version: "0.1.1",
        description_key: "engine.qwen4mxfp8sc.desc",
        multicore: false,
    }
}

pub struct Qwen4Mxfp8Engine;

pub fn create() -> Qwen4Mxfp8Engine {
    Qwen4Mxfp8Engine
}

// ---------------------------------------------------------------------------
// Piece-square tables
// ---------------------------------------------------------------------------
//
// Layout: 64 values, row 0 = rank 8 … row 7 = rank 1, files a..h —
// read like a chess diagram from White's side. `pst_index` mirrors the
// table for Black. Values are hand-written (no copied engine source).

/// Pawn, middlegame.
static PST_PAWN_MG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, // rank 8
    60, 60, 60, 60, 60, 60, 60, 60, // rank 7 (one step from promotion)
    10, 10, 20, 30, 30, 20, 10, 10, // rank 6
    5, 15, 20, 30, 30, 20, 15, 5, // rank 5
    0, 0, 10, 20, 20, 10, 0, 0, // rank 4
    5, 5, 10, -15, -15, 10, 5, 5, // rank 3
    5, 10, 10, -20, -20, 10, 10, 5, // rank 2
    0, 0, 0, 0, 0, 0, 0, 0, // rank 1
];

/// Pawn, endgame (advances freely).
static PST_PAWN_EG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    80, 80, 80, 80, 80, 80, 80, 80,
    30, 30, 40, 50, 50, 40, 30, 30,
    15, 25, 35, 45, 45, 35, 25, 15,
    5, 15, 25, 35, 35, 25, 15, 5,
    5, 10, 15, 20, 20, 15, 10, 5,
    5, 10, 10, -10, -10, 10, 10, 5,
    0, 0, 0, 0, 0, 0, 0, 0,
];

/// Knight, middlegame.
static PST_KNIGHT_MG: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50,
    -40, -20, 0, 0, 0, 0, -20, -40,
    -30, 0, 10, 15, 15, 10, 0, -30,
    -30, 5, 15, 20, 20, 15, 5, -30,
    -30, 0, 15, 20, 20, 15, 0, -30,
    -30, 5, 10, 15, 15, 10, 5, -30,
    -40, -20, 0, 0, 0, 0, -20, -40,
    -50, -10, -20, -20, -20, -10, -40, -50,
];

/// Knight, endgame (center-loving).
static PST_KNIGHT_EG: [i32; 64] = [
    -20, -10, -5, -5, -5, -5, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -5, 0, 15, 10, 10, 15, 0, -5,
    -5, 5, 10, 20, 20, 10, 5, -5,
    -5, 5, 10, 20, 20, 10, 5, -5,
    -5, 0, 15, 10, 10, 15, 0, -5,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -20, -10, -5, -5, -5, -5, -10, -20,
];

/// Bishop, middlegame.
static PST_BISHOP_MG: [i32; 64] = [
    -20, -10, -5, -5, -5, -5, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -5, 5, 10, 10, 10, 10, 5, -5,
    -5, 10, 10, 10, 10, 10, 10, -5,
    -5, 0, 10, 10, 10, 10, 0, -5,
    -5, 0, 5, 15, 15, 5, 0, -5,
    -10, 5, 0, 0, 0, 0, 5, -10,
    -20, -10, -5, -5, -5, -5, -10, -20,
];

/// Bishop, endgame.
static PST_BISHOP_EG: [i32; 64] = [
    -10, -5, -5, -5, -5, -5, -5, -10,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 5, 10, 10, 5, 0, -5,
    -5, 5, 5, 10, 10, 5, 5, -5,
    -5, 0, 10, 10, 10, 10, 0, -5,
    -5, 5, 5, 5, 5, 5, 5, -5,
    -5, 0, 5, 0, 0, 5, 0, -5,
    -10, -5, -5, -5, -5, -5, -5, -10,
];

/// Rook, middlegame.
static PST_ROOK_MG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    5, 10, 10, 10, 10, 10, 10, 5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    0, 0, 5, 10, 10, 5, 0, 0,
];

/// Rook, endgame (active, 7th rank pays).
static PST_ROOK_EG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    10, 15, 15, 15, 15, 15, 15, 10,
    0, 0, 0, 5, 5, 0, 0, 0,
    0, 0, 0, 5, 5, 0, 0, 0,
    0, 0, 0, 5, 5, 0, 0, 0,
    0, 0, 0, 5, 5, 0, 0, 0,
    0, 0, 0, 5, 5, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
];

/// Queen, middlegame (keep her home a little while).
static PST_QUEEN_MG: [i32; 64] = [
    -20, -10, -10, -5, -5, -10, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -10, 0, 5, 5, 5, 5, 0, -10,
    -5, 0, 5, 5, 5, 5, 0, -5,
    0, 0, 5, 5, 5, 5, 0, -5,
    -10, 5, 5, 5, 5, 5, 0, -10,
    -10, 0, 5, 0, 0, 0, 0, -10,
    -20, -10, -10, -5, -5, -10, -10, -20,
];

/// Queen, endgame.
static PST_QUEEN_EG: [i32; 64] = [
    -10, -5, -5, 0, 0, -5, -5, -10,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 5, 5, 5, 5, 0, -5,
    0, 0, 5, 5, 5, 5, 0, -5,
    0, 0, 5, 5, 5, 5, 0, -5,
    -5, 0, 5, 5, 5, 5, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -10, -5, -5, 0, 0, -5, -5, -10,
];

/// King, middlegame (hide behind the pawns, castle early).
static PST_KING_MG: [i32; 64] = [
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -20, -30, -30, -40, -40, -30, -30, -20,
    -10, -20, -20, -20, -20, -20, -20, -10,
    10, 20, 5, 0, 0, 5, 20, 10,
    -4, 4, 8, -8, -8, 8, 4, -4,
];

/// King, endgame (centralize).
static PST_KING_EG: [i32; 64] = [
    -50, -40, -30, -20, -20, -30, -40, -50,
    -30, -20, -10, 0, 0, -10, -20, -30,
    -20, -10, 0, 10, 10, 0, -10, -20,
    -20, -10, 0, 15, 15, 0, -10, -20,
    -20, -10, 0, 15, 15, 0, -10, -20,
    -20, -10, 0, 10, 10, 0, -10, -20,
    -30, -20, -10, 0, 0, -10, -20, -30,
    -50, -40, -30, -20, -20, -30, -40, -50,
];

/// Passed-pawn bonuses by advance (0 = on its home rank … 7 = one step
/// from promotion); indexed by `advance` clamped 0..=7.
static PASSED_MG: [i32; 8] = [0, 5, 10, 18, 35, 60, 100, 0];
static PASSED_EG: [i32; 8] = [0, 8, 14, 25, 45, 80, 130, 0];

/// Map a square to a table index: White reads the diagram as-is,
/// Black mirrors it vertically (rank r <-> 7-r).
#[inline]
fn pst_index(sq: Square, white: bool) -> usize {
    let f = sq.file() as usize;
    let r = sq.rank() as usize; // 0 = rank 1
    if white {
        (7 - r) * 8 + f
    } else {
        r * 8 + f
    }
}

/// Direct square index (rank*8+file) for history/attack masks.
#[inline]
fn sq_index(sq: Square) -> usize {
    sq.rank() as usize * 8 + sq.file() as usize
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

/// Taper a middlegame/endgame pair by game phase (24 = full opening).
#[inline]
fn taper(mg: i32, eg: i32, phase: i32) -> i32 {
    (mg * phase + eg * (PHASE_MAX - phase)) / PHASE_MAX
}

/// Per-color snapshot used by the evaluation.
struct SideData {
    pawn_files: [i32; 8],
    pawns: Vec<(u8, u8)>, // (file, rank)
    king: Option<Square>,
    bishops: Vec<Square>,
    knights: Vec<Square>,
    rooks: Vec<Square>,
}

fn side_data(board: &Board, color: Color) -> SideData {
    let mut d = SideData {
        pawn_files: [0; 8],
        pawns: Vec::new(),
        king: None,
        bishops: Vec::new(),
        knights: Vec::new(),
        rooks: Vec::new(),
    };
    for (sq, c, kind) in board.pieces_iter() {
        if c != color {
            continue;
        }
        match kind {
            PieceKind::Pawn => {
                d.pawn_files[sq.file() as usize] += 1;
                d.pawns.push((sq.file(), sq.rank()));
            }
            PieceKind::King => d.king = Some(sq),
            PieceKind::Bishop => d.bishops.push(sq),
            PieceKind::Knight => d.knights.push(sq),
            PieceKind::Rook => d.rooks.push(sq),
            PieceKind::Queen => {}
        }
    }
    d
}

/// Squares attacked by `color`'s pawns only (cheap [bool; 64] mask).
fn pawn_attack_mask(board: &Board, color: Color) -> [bool; 64] {
    let mut mask = [false; 64];
    let dr: i32 = if color == Color::White { 1 } else { -1 };
    for (sq, c, kind) in board.pieces_iter() {
        if c != color || kind != PieceKind::Pawn {
            continue;
        }
        let f = sq.file() as i32;
        let r = sq.rank() as i32;
        for df in [-1, 1] {
            let nf = f + df;
            let nr = r + dr;
            if (0..8).contains(&nf) && (0..8).contains(&nr) {
                mask[(nr as u8 * 8 + nf as u8) as usize] = true;
            }
        }
    }
    mask
}

/// Static evaluation, WHITE perspective, centipawns.
fn evaluate(board: &Board) -> i32 {
    let pieces = board.pieces_iter().collect::<Vec<_>>();

    // Game phase from remaining material (capped like classic tapering).
    let mut phase = 0;
    for (_, _, kind) in &pieces {
        phase += match kind {
            PieceKind::Pawn | PieceKind::King => 0,
            PieceKind::Knight => PHASE_N,
            PieceKind::Bishop => PHASE_B,
            PieceKind::Rook => PHASE_R,
            PieceKind::Queen => PHASE_Q,
        };
    }
    let phase = phase.clamp(0, PHASE_MAX);

    let wd = side_data(board, Color::White);
    let bd = side_data(board, Color::Black);

    let w_pawn_mask = pawn_attack_mask(board, Color::White);
    let b_pawn_mask = pawn_attack_mask(board, Color::Black);

    // Mobility proxy: squares attacked by each side (sliders also count
    // squares through occupied ones — fine as a differential term).
    let mobility_w = board.attacked_count(Color::White) as i32;
    let mobility_b = board.attacked_count(Color::Black) as i32;

    let mut score = 0;

    // Material + phase-weighted piece-square tables.
    for (sq, color, kind) in &pieces {
        let white = *color == Color::White;
        let sign = if white { 1 } else { -1 };
        let idx = pst_index(*sq, white);
        let (mg, eg) = match kind {
            PieceKind::Pawn => (PST_PAWN_MG[idx], PST_PAWN_EG[idx]),
            PieceKind::Knight => (PST_KNIGHT_MG[idx], PST_KNIGHT_EG[idx]),
            PieceKind::Bishop => (PST_BISHOP_MG[idx], PST_BISHOP_EG[idx]),
            PieceKind::Rook => (PST_ROOK_MG[idx], PST_ROOK_EG[idx]),
            PieceKind::Queen => (PST_QUEEN_MG[idx], PST_QUEEN_EG[idx]),
            PieceKind::King => (PST_KING_MG[idx], PST_KING_EG[idx]),
        };
        score += sign * (kind.material_value() + taper(mg, eg, phase));
    }

    for (color, d, enemy_d) in [(Color::White, &wd, &bd), (Color::Black, &bd, &wd)] {
        let white = color == Color::White;
        let sign = if white { 1 } else { -1 };
        let enemy_pawn_mask = if white { &b_pawn_mask } else { &w_pawn_mask };

        // --- Pawn structure --------------------------------------------------
        for &(f, r) in &d.pawns {
            // Doubled: penalty per pawn beyond the first on its file.
            let doubled = d.pawn_files[f as usize].saturating_sub(1);
            if doubled > 0 {
                score += sign * taper(-8 * doubled, -18 * doubled, phase);
            }
            // Isolated: no friendly pawn on adjacent files.
            let left = if f > 0 { d.pawn_files[(f - 1) as usize] } else { 0 };
            let right = if f < 7 { d.pawn_files[(f + 1) as usize] } else { 0 };
            if left == 0 && right == 0 {
                score += sign * taper(-12, -18, phase);
            }
            // Passed: no enemy pawn that can capture or block ahead.
            let mut passed = true;
            for &(ef, er) in &enemy_d.pawns {
                if ef >= f.saturating_sub(1)
                    && ef <= f + 1
                    && (if white { er > r } else { er < r })
                {
                    passed = false;
                    break;
                }
            }
            if passed {
                // Advance: White counts from rank 2 up, Black from
                // rank 7 down.
                let advance = if white { r } else { 7 - r };
                let advance = advance.clamp(0, 7) as usize;
                score += sign * taper(PASSED_MG[advance], PASSED_EG[advance], phase);
                // Bonus for a free path to promotion (enemy king far).
                if let Some(ek) = enemy_d.king {
                    let dist = (ek.file().abs_diff(f) + ek.rank().abs_diff(r)) as i32;
                    if dist >= 4 {
                        score += sign * taper(10, 15, phase);
                    }
                }
            }
        }

        // --- Bishop pair / bad bishop -----------------------------------------
        if d.bishops.len() >= 2 {
            score += sign * taper(32, 55, phase);
        }
        for &bsq in &d.bishops {
            let complex = (bsq.file() + bsq.rank()) % 2;
            let same_color_pawns =
                d.pawns.iter().filter(|(f, r)| (*f + *r) % 2 == complex).count();
            if same_color_pawns >= 3 {
                score += sign * taper(-15, -10, phase);
            }
        }

        // --- Rooks: files and 7th rank -----------------------------------------
        for &rsq in &d.rooks {
            let f = rsq.file() as usize;
            let own_pawns_on_file = d.pawn_files[f];
            let enemy_pawns_on_file = enemy_d.pawn_files[f];
            if own_pawns_on_file == 0 {
                if enemy_pawns_on_file == 0 {
                    score += sign * taper(18, 12, phase); // open file
                } else {
                    score += sign * taper(8, 5, phase); // semi-open
                }
            }
            // Rook on the 7th with enemy pawns still there to attack.
            let seventh = if white { rsq.rank() == 6 } else { rsq.rank() == 1 };
            if seventh && enemy_pawns_on_file > 0 {
                score += sign * taper(18, 10, phase);
            }
        }

        // --- Knight outposts -----------------------------------------------------
        for &nsq in &d.knights {
            let f = nsq.file();
            let r = nsq.rank();
            // Outposts live in enemy territory: White rank >= 5, Black rank <= 4.
            let in_enemy_territory = if white { r >= 4 } else { r <= 3 };
            if !in_enemy_territory {
                continue;
            }
            // Enemy pawns can never attack the square.
            if enemy_pawn_mask[sq_index(nsq)] {
                continue;
            }
            // Supported by a friendly pawn on the diagonal behind it.
            let support_rank = if white { r + 1 } else { r.wrapping_sub(1) };
            let supported = [(f.wrapping_sub(1), support_rank), (f + 1, support_rank)]
                .iter()
                .any(|(pf, pr)| *pf < 8 && *pr < 8 && d.pawns.contains(&(*pf, *pr)));
            if supported {
                score += sign * taper(15, 10, phase);
            }
        }

        // --- Pawn threats on our pieces --------------------------------------------
        for (sq, c, kind) in &pieces {
            if *c != color {
                continue;
            }
            if enemy_pawn_mask[sq_index(*sq)] {
                let penalty = match kind {
                    PieceKind::Knight => 40,
                    PieceKind::Bishop => 30,
                    PieceKind::Rook => 15,
                    PieceKind::Queen => 8,
                    _ => 0,
                };
                if penalty > 0 {
                    score -= sign * taper(penalty, penalty / 2, phase);
                }
            }
        }

        // --- King shelter -------------------------------------------------------------
        if let Some(ksq) = d.king {
            let kf = ksq.file() as i32;
            let kr = ksq.rank() as i32;
            let mut shelter = 0;
            for df in [-1, 0, 1] {
                let f = kf + df;
                if !(0..8).contains(&f) {
                    continue;
                }
                // A friendly pawn on this file, not far behind the king.
                let has = d.pawns.iter().any(|(pf, pr)| {
                    *pf as i32 == f
                        && (if white {
                            *pr as i32 >= kr - 1 && *pr as i32 <= kr + 2
                        } else {
                            *pr as i32 <= kr + 1 && *pr as i32 >= kr - 2
                        })
                });
                if has {
                    shelter += 1;
                }
            }
            score += sign * taper(shelter * 8, 0, phase);
        }

        // --- Space ----------------------------------------------------------------------
        let mut space = 0;
        for &(f, r) in &d.pawns {
            let central_file = (2..=5).contains(&f);
            let advanced = if white { (1..=4).contains(&r) } else { (3..=6).contains(&r) };
            if central_file && advanced {
                space += 1;
            }
        }
        score += sign * space * 3;
    }

    // Mobility differential (small weight; it is a proxy).
    let mob = (mobility_w - mobility_b) * 2;
    score += taper(mob, mob, phase);

    score
}

/// Evaluation from the side-to-move perspective, plus tempo.
fn stm_eval(board: &Board) -> i32 {
    let e = evaluate(board);
    let stm = if board.turn() == Color::White { e } else { -e };
    stm + TEMPO
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// Per-search mutable state (created and dropped inside `search()`).
struct State {
    killers: Vec<[Option<Move>; 2]>,
    history: [[i32; 64]; 64],
}

impl State {
    fn new() -> State {
        State {
            killers: (0..MAX_PLY as usize + 2).map(|_| [None, None]).collect(),
            history: [[0; 64]; 64],
        }
    }
}

/// Ordering key: captures/promotions first (victim value), then
/// promotions, killers, history. The `Move` struct does not expose the
/// attacker kind, so captures are ordered by victim value alone.
fn order_key(m: &Move, ply: u32, st: &State) -> i32 {
    if let Some(v) = &m.captured {
        return 100_000 + v.material_value();
    }
    if let Some(p) = &m.promotion {
        return 90_000 + p.material_value();
    }
    if (ply as usize) < st.killers.len() {
        if st.killers[ply as usize][0]
            .as_ref()
            .map_or(false, |k| k.uci == m.uci)
        {
            return 80_000;
        }
        if st.killers[ply as usize][1]
            .as_ref()
            .map_or(false, |k| k.uci == m.uci)
        {
            return 79_999;
        }
    }
    st.history[sq_index(m.from)][sq_index(m.to)]
}

impl Qwen4Mxfp8Engine {
    /// Store a quiet move that caused a beta cutoff.
    fn note_cutoff(&self, m: &Move, depth: u32, ply: u32, st: &mut State) {
        if (ply as usize) < st.killers.len() {
            let slot = &mut st.killers[ply as usize];
            if slot[0]
                .as_ref()
                .map_or(true, |k| k.uci != m.uci)
            {
                slot[1] = slot[0].take();
                slot[0] = Some(m.clone());
            }
        }
        let bonus = (depth * depth) as i32;
        let cell = &mut st.history[sq_index(m.from)][sq_index(m.to)];
        *cell = (*cell + bonus).clamp(-4096, 4096);
    }

    /// Quiescence: captures and promotions only, delta-pruned.
    fn quiescence(
        &self,
        board: &mut Board,
        alpha_in: i32,
        beta: i32,
        ply: u32,
        ctx: &mut SearchContext<'_>,
    ) -> Option<(i32, Vec<Move>)> {
        if ctx.tick() {
            return None;
        }
        // Safety valve: forcing lines cannot exceed this many plies.
        if ply >= MAX_PLY + 16 {
            return Some((stm_eval(board), Vec::new()));
        }
        let moves = board.legal_moves();
        if moves.is_empty() {
            if board.is_check() {
                return Some((-(MATE - ply as i32), Vec::new()));
            }
            return Some((0, Vec::new()));
        }
        if board.is_draw() {
            return Some((0, Vec::new()));
        }
        let stand = stm_eval(board);
        if stand >= beta {
            return Some((stand, Vec::new()));
        }
        let mut alpha = alpha_in.max(stand);

        let mut caps: Vec<Move> = moves
            .into_iter()
            .filter(|m| m.captured.is_some() || m.promotion.is_some())
            .collect();
        // Victim-value ordering (best captures first).
        caps.sort_by(|a, b| {
            let va = a.captured.map_or(0, |k| k.material_value());
            let vb = b.captured.map_or(0, |k| k.material_value());
            vb.cmp(&va)
        });

        let mut best = stand;
        let mut best_pv: Vec<Move> = Vec::new();
        for m in &caps {
            // Delta prune: even winning the victim cannot reach alpha.
            if let Some(v) = &m.captured {
                if m.promotion.is_none() && stand + v.material_value() + 200 < alpha {
                    continue;
                }
            }
            let mut child = board.clone();
            if child.play(m).is_err() {
                continue;
            }
            let (sc, cpv) = self.quiescence(&mut child, -beta, -alpha, ply + 1, ctx)?;
            let sc = -sc;
            let mut pv = Vec::with_capacity(cpv.len() + 1);
            pv.push(m.clone());
            pv.extend(cpv);
            if sc > best {
                best = sc;
                best_pv = pv;
            }
            if sc > alpha {
                alpha = sc;
                if sc >= beta {
                    return Some((sc, best_pv));
                }
            }
        }
        Some((best, best_pv))
    }

    /// Negamax with alpha-beta, check extension, LMR with re-search.
    fn negamax(
        &self,
        board: &mut Board,
        depth_in: u32,
        alpha_in: i32,
        beta: i32,
        ply: u32,
        ctx: &mut SearchContext<'_>,
        st: &mut State,
    ) -> Option<(i32, Vec<Move>)> {
        if ctx.tick() {
            return None;
        }
        let moves = board.legal_moves();
        if moves.is_empty() {
            if board.is_check() {
                return Some((-(MATE - ply as i32), Vec::new()));
            }
            return Some((0, Vec::new()));
        }
        if board.is_draw() {
            return Some((0, Vec::new()));
        }

        // Check extension (bounded so it cannot explode).
        let mut depth = depth_in;
        if board.is_check() && ply < MAX_PLY {
            depth += 1;
        }
        if depth == 0 {
            return self.quiescence(board, alpha_in, beta, ply, ctx);
        }

        let mut moves = moves;
        moves.sort_by(|a, b| order_key(b, ply, st).cmp(&order_key(a, ply, st)));

        let mut best = -INF;
        let mut alpha = alpha_in;
        let mut best_pv: Vec<Move> = Vec::new();
        for (idx, m) in moves.iter().enumerate() {
            let quiet = m.captured.is_none() && m.promotion.is_none();

            // Late-move reduction: deep enough, late in the order, quiet.
            let reduce = depth >= 3 && ply >= 1 && idx >= 4 && quiet;
            let nd = if reduce { depth - 2 } else { depth - 1 };
            let move_alpha = alpha;

            let mut child = board.clone();
            if child.play(m).is_err() {
                continue;
            }
            let (child_sc, mut cpv) =
                self.negamax(&mut child, nd, -beta, -alpha, ply + 1, ctx, st)?;
            // Negamax: the child score is from the child's perspective.
            let mut sc = -child_sc;

            // Re-search a reduced move that beat alpha at reduced depth.
            if reduce && sc > move_alpha && sc < beta {
                let mut child2 = board.clone();
                if child2.play(m).is_ok() {
                    if let Some((sc2, cpv2)) =
                        self.negamax(&mut child2, depth - 1, -beta, -alpha, ply + 1, ctx, st)
                    {
                        sc = -sc2;
                        cpv = cpv2;
                    }
                }
            }

            if sc > best {
                best = sc;
                alpha = alpha.max(sc);
                let mut pv = Vec::with_capacity(cpv.len() + 1);
                pv.push(m.clone());
                pv.extend(cpv);
                best_pv = pv;
                if sc >= beta {
                    if quiet {
                        self.note_cutoff(m, depth, ply, st);
                    }
                    return Some((sc, best_pv));
                }
            }
        }
        Some((best, best_pv))
    }
}

// ---------------------------------------------------------------------------
// Score conversion (White perspective, public types)
// ---------------------------------------------------------------------------

/// Convert an internal root score (side-to-move perspective, mate near
/// ±MATE) into the public White-perspective `Score`. Mate number:
/// `v = ±(MATE - ply)` with odd `ply`; mate in n = (ply + 1) / 2, so
/// faster mates / slower losses keep their order.
fn to_public_score(internal: i32, white_to_move: bool) -> Score {
    let v = if white_to_move { internal } else { -internal };
    if v.abs() >= MATE_THRESHOLD {
        let ply = (MATE - v.abs()).max(1);
        let n = (ply + 1) / 2;
        if v > 0 {
            Score::Mate(n)
        } else {
            Score::Mate(-n)
        }
    } else {
        Score::Cp(v)
    }
}

// ---------------------------------------------------------------------------
// ChessEngine
// ---------------------------------------------------------------------------

impl ChessEngine for Qwen4Mxfp8Engine {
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
        let white_to_move = board.turn() == Color::White;
        let root_moves = board.legal_moves();

        // Terminal position: no legal moves at all (§3.4).
        if root_moves.is_empty() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }

        // Forced single move: no search needed (§3.4).
        if root_moves.len() == 1 {
            let m = &root_moves[0];
            let score = to_public_score(evaluate(board), white_to_move);
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: vec![Candidate {
                    rank: 1,
                    score,
                    depth: 0,
                    move_uci: m.uci.clone(),
                    pv: vec![m.uci.clone()],
                }],
            });
        }

        // Never return `None` without an abort: always run at least one
        // iteration (a degenerate max_depth of 0 still searches depth 1).
        let max_depth = req.max_depth.max(1);

        let mut st = State::new();
        // Root move order for the next iteration (best first).
        let mut order: Vec<Move> = root_moves.clone();
        // Results of the last *completed* depth.
        let mut last: Option<Vec<(Move, i32, Vec<Move>)>> = None;
        let mut completed: u32 = 0;

        for depth in 1..=max_depth {
            let mut results: Vec<(Move, i32, Vec<Move>)> = Vec::with_capacity(order.len());
            let mut aborted = false;
            for m in &order {
                if ctx.tick() {
                    aborted = true;
                    break;
                }
                let mut child = board.clone();
                if child.play(m).is_err() {
                    continue;
                }
                match self.negamax(&mut child, depth - 1, -INF, INF, 1, ctx, &mut st) {
                    // Child score is from the opponent's perspective:
                    // negate it into the root (White-side) frame.
                    Some((sc, cpv)) => {
                        // The child PV starts after our move: prepend it.
                        let mut pv = Vec::with_capacity(cpv.len() + 1);
                        pv.push(m.clone());
                        pv.extend(cpv);
                        results.push((m.clone(), -sc, pv));
                    }
                    None => {
                        aborted = true;
                        break;
                    }
                }
            }
            if aborted {
                // §3.4: time ran out mid-iteration → last completed depth,
                // else the complete deterministic static depth-0 ranking.
                return match last {
                    Some(results) => {
                        if ctx.cancel.load(Ordering::Relaxed) {
                            return None;
                        }
                        Some(build_output(&results, completed, white_to_move, ctx))
                    }
                    None => {
                        if ctx.cancel.load(Ordering::Relaxed) {
                            return None;
                        }
                        Some(SearchOutput {
                            depth: 0,
                            nodes: ctx.nodes,
                            ranked: static_ranking(board, &root_moves, white_to_move),
                        })
                    }
                };
            }

            // Deterministic ranking: score desc, UCI asc for ties.
            results.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.uci.cmp(&b.0.uci)));
            order = results.iter().map(|(m, _, _)| m.clone()).collect();
            last = Some(results.clone());
            completed = depth;

            if let Some(progress) = ctx.progress {
                let cands = candidates_from(&results, depth, white_to_move);
                progress(depth, &cands, ctx.nodes);
            }
        }

        match last {
            Some(results) => {
                if ctx.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                Some(build_output(&results, completed, white_to_move, ctx))
            }
            None => {
                if ctx.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                Some(SearchOutput {
                    depth: 0,
                    nodes: ctx.nodes,
                    ranked: static_ranking(board, &root_moves, white_to_move),
                })
            }
        }
    }
}

/// Complete deterministic depth-0 fallback ranking of every legal root move.
fn static_ranking(board: &Board, root_moves: &[Move], white_to_move: bool) -> Vec<Candidate> {
    let mut results: Vec<(Move, i32, Vec<Move>)> = root_moves
        .iter()
        .map(|m| {
            let mut child = board.clone();
            if child.play(m).is_err() {
                return (m.clone(), 0, vec![m.clone()]);
            }
            let child_moves = child.legal_moves();
            let child_score = if child_moves.is_empty() {
                if child.is_check() {
                    -(MATE - 1)
                } else {
                    0
                }
            } else if child.is_draw() {
                0
            } else {
                stm_eval(&child)
            };
            (m.clone(), -child_score, vec![m.clone()])
        })
        .collect();
    results.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.uci.cmp(&b.0.uci)));
    candidates_from(&results, 0, white_to_move)
}

fn build_output(
    results: &[(Move, i32, Vec<Move>)],
    depth: u32,
    white_to_move: bool,
    ctx: &SearchContext<'_>,
) -> SearchOutput {
    SearchOutput {
        depth,
        nodes: ctx.nodes,
        ranked: candidates_from(results, depth, white_to_move),
    }
}

fn candidates_from(
    results: &[(Move, i32, Vec<Move>)],
    depth: u32,
    white_to_move: bool,
) -> Vec<Candidate> {
    results
        .iter()
        .enumerate()
        .map(|(i, (m, sc, pv))| Candidate {
            rank: (i + 1) as u32,
            score: to_public_score(*sc, white_to_move),
            depth,
            move_uci: m.uci.clone(),
            pv: pv.iter().map(|x| x.uci.clone()).collect(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Conformance tests (ENGINE_SPEC.md §4)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn run(fen: &str, max_depth: u32, time_ms: u64) -> Option<SearchOutput> {
        let board = Board::from_fen(fen).expect("valid test FEN");
        let req = SearchRequest {
            engine_id: "qwen4mxfp8sc",
            fen: fen.to_string(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 20,
            max_depth,
            time_ms,
            seed: 1,
        };
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(time_ms.max(1)),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        create().search(&board, &req, &mut ctx)
    }

    /// Every ranked move is legal and unique; every PV starts with its
    /// move and stays inside the legal tree; the ranking is complete.
    fn assert_legal_ranking(fen: &str, out: &SearchOutput) {
        let board = Board::from_fen(fen).expect("valid test FEN");
        let legal: std::collections::HashSet<String> =
            board.legal_moves().into_iter().map(|m| m.uci).collect();
        assert!(
            !out.ranked.is_empty() || legal.is_empty(),
            "ranking empty but legal moves exist"
        );
        let mut seen = std::collections::HashSet::new();
        for (i, c) in out.ranked.iter().enumerate() {
            assert_eq!(c.rank as usize, i + 1, "ranks must be 1..=n in order");
            assert!(
                legal.contains(&c.move_uci),
                "illegal ranked move {}",
                c.move_uci
            );
            assert!(seen.insert(c.move_uci.clone()), "duplicate move {}", c.move_uci);
            assert_eq!(
                c.pv.first().map(String::as_str),
                Some(c.move_uci.as_str()),
                "PV of {} must start with its move",
                c.move_uci
            );
            // Walk the PV from the root position: every ply legal.
            let mut walker = board.clone();
            for uci in &c.pv {
                walker.play_uci(uci).unwrap_or_else(|e| {
                    panic!("PV move {uci} of {} illegal: {e}", c.move_uci)
                });
            }
        }
        assert_eq!(
            out.ranked.len(),
            legal.len(),
            "ranking must contain every legal move"
        );
    }

    #[test]
    fn mate_in_one_white() {
        let fen = "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1";
        let out = run(fen, 4, 5_000).expect("search returned None");
        assert_legal_ranking(fen, &out);
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert_eq!(out.ranked[0].score.white_value(), 99_900, "Mate(1)");
    }

    #[test]
    fn free_queen_white() {
        let fen = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
        let out = run(fen, 4, 5_000).expect("search returned None");
        assert_legal_ranking(fen, &out);
        assert_eq!(out.ranked[0].move_uci, "d1d5");
        assert!(
            out.ranked[0].score.white_value() > 500,
            "free queen must score big: {}",
            out.ranked[0].score.format()
        );
    }

    #[test]
    fn promotion_to_queen() {
        let fen = "8/P7/8/8/8/8/k6K/8 w - - 0 1";
        let out = run(fen, 4, 5_000).expect("search returned None");
        assert_legal_ranking(fen, &out);
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
    }

    #[test]
    fn free_queen_black() {
        let fen = "3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1";
        let out = run(fen, 4, 5_000).expect("search returned None");
        assert_legal_ranking(fen, &out);
        assert_eq!(out.ranked[0].move_uci, "d8d4");
        assert!(
            out.ranked[0].score.white_value() < -500,
            "clearly for Black: {}",
            out.ranked[0].score.format()
        );
    }

    #[test]
    fn mate_in_one_black() {
        let fen = "4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1";
        let out = run(fen, 4, 5_000).expect("search returned None");
        assert_legal_ranking(fen, &out);
        assert_eq!(out.ranked[0].move_uci, "e8e1");
        assert_eq!(out.ranked[0].score.white_value(), -99_900, "Mate(-1)");
    }

    #[test]
    fn stalemate_empty_ranking() {
        let fen = "k7/8/1Q6/8/8/8/8/K7 b - - 0 1";
        let out = run(fen, 4, 5_000).expect("search returned None");
        assert!(out.ranked.is_empty(), "stalemate must rank nothing");
        assert_eq!(out.depth, 0);
    }

    #[test]
    fn startpos_50ms_completes_depth_one() {
        let fen = Board::startpos().to_fen();
        let out = run(&fen, 4, 50).expect("search returned None");
        assert!(out.depth >= 1, "50 ms must complete at least depth 1");
        assert_legal_ranking(&fen, &out);
    }

    #[test]
    fn startpos_1ms_returns_promptly() {
        let fen = Board::startpos().to_fen();
        let start = Instant::now();
        let out = run(&fen, 4, 1);
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "1 ms budget must return within 2 s"
        );
        if let Some(out) = out {
            assert_legal_ranking(&fen, &out);
        }
    }

    #[test]
    fn determinism_same_request_same_ranking() {
        let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
        let a = run(fen, 3, 5_000).expect("search");
        let b = run(fen, 3, 5_000).expect("search");
        assert_eq!(a.ranked.len(), b.ranked.len());
        for (x, y) in a.ranked.iter().zip(&b.ranked) {
            assert_eq!(x.move_uci, y.move_uci);
            assert_eq!(x.score.white_value(), y.score.white_value());
            assert_eq!(x.pv, y.pv);
        }
    }

    #[test]
    fn single_legal_move_returns_without_search() {
        // Black king a1 has exactly one legal move (a1b1): a2/b2 are
        // covered by Kb3, b1 is not covered by Qh2.
        let fen = "8/8/8/8/8/1K6/7Q/k7 b - - 0 1";
        let board = Board::from_fen(fen).unwrap();
        assert_eq!(board.legal_moves().len(), 1, "test position must force one move");
        let out = run(fen, 4, 5_000).expect("search returned None");
        assert_eq!(out.ranked.len(), 1);
        assert_eq!(out.ranked[0].move_uci, "a1b1");
        assert_eq!(out.ranked[0].rank, 1);
        assert_eq!(out.ranked[0].pv, vec!["a1b1".to_string()]);
    }
}
