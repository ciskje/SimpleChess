//! Engine framework and the shared alpha-beta baseline (PLAN.md §4.2bis, §5).
//!
//! Engines rank moves; the *policy* that picks a move out of a ranking
//! (difficulty levels for humans, always-best for matches/analysis)
//! lives here in `choose_candidate`, outside every engine.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::board::{Board, Color, Move};
#[cfg(test)]
use crate::board::{PieceKind, Square};
use crate::engines;
use crate::r#match::{GameRecord, MatchRequest};

pub const MATE: i32 = 100_000;
#[cfg(test)]
const INF: i32 = 1_000_000;

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Score {
    Cp(i32),
    Mate(i32),
}

impl Score {
    /// White-perspective centipawn value (mate mapped far away).
    pub fn white_value(self) -> i32 {
        match self {
            Score::Cp(cp) => cp,
            Score::Mate(n) => {
                let mag = MATE - 100 * n.abs();
                if n >= 0 { mag } else { -mag }
            }
        }
    }

    pub fn format(self) -> String {
        match self {
            Score::Cp(cp) => {
                if cp == 0 {
                    "0.00".to_string()
                } else {
                    format!("{:+.2}", cp as f64 / 100.0)
                }
            }
            Score::Mate(n) => {
                if n > 0 {
                    format!("M{n}")
                } else {
                    format!("-M{}", n.abs())
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub rank: u32,
    pub score: Score,
    pub depth: u32,
    pub move_uci: String,
    pub pv: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPurpose {
    Opponent { level: u8 },
    Analysis,
    Match,
}

pub type EngineId = &'static str;

#[derive(Clone, Debug)]
pub struct SearchRequest {
    pub engine_id: EngineId,
    pub fen: String,
    pub request_id: u64,
    pub purpose: SearchPurpose,
    pub multipv: u32,
    pub max_depth: u32,
    pub time_ms: u64,
    pub seed: u64,
}

pub enum EngineCmd {
    /// A search request paired with its own write-once cancel token
    /// (created cleared by the UI, set to true to cancel).
    Search(SearchRequest, Arc<AtomicBool>),
    /// A match run paired with its own write-once cancel token.
    StartMatch(MatchRequest, Arc<AtomicBool>),
    Quit,
}

pub enum EngineEvent {
    Info { request_id: u64, depth: u32, nodes: u64, candidates: Vec<Candidate> },
    Done { request_id: u64, depth: u32, nodes: u64, candidates: Vec<Candidate>, chosen_uci: String },
    MatchGameStarted { match_id: u64, game_index: u32, white: EngineId, black: EngineId, fen: String },
    MatchMove { match_id: u64, game_index: u32, ply: u32, uci: String, engine_id: EngineId, nodes: u64, score: Score, book: bool },
    MatchMoveEvaluated { match_id: u64, game_index: u32, ply: u32, score: Score },
    MatchSearchProgress { match_id: u64, engine_id: EngineId, depth: u32, nodes: u64, candidates: Vec<Candidate> },
    MatchGameEnded { match_id: u64, record: GameRecord },
    MatchEnded { match_id: u64, games: Vec<GameRecord> },
    /// The engine produced unusable output (illegal/duplicate/absent
    /// move, broken PV, or a panic): in a human game the engine loses
    /// by forfeit. `move_uci` is the offending move when there is one;
    /// `request_id` identifies the search so stale faults are ignored.
    EngineFault { request_id: u64, engine_id: EngineId, move_uci: String, reason: String, purpose: SearchPurpose },
    /// A search request could not run (invalid FEN or an unknown engine
    /// id). `request_id` lets the UI ignore failures of superseded or
    /// cancelled searches.
    SearchFailed { request_id: u64, message: String },
    /// The engine thread panicked during a match. `match_id` lets the
    /// UI ignore a runner that was already stopped/cancelled.
    MatchFailed { match_id: u64, message: String },
}

#[derive(Clone, Copy, Debug)]
pub struct EngineInfo {
    pub id: EngineId,
    pub name: &'static str,
    pub author: &'static str,
    pub version: &'static str,
    pub description_key: &'static str,
    /// True when the engine searches in parallel across CPU cores
    /// (ENGINE_SPEC §3.11). Display names carry a ⚡ marker.
    pub multicore: bool,
}

pub struct SearchContext<'a> {
    pub deadline: Instant,
    pub cancel: &'a AtomicBool,
    pub nodes: u64,
    pub progress: Option<&'a dyn Fn(u32, &[Candidate], u64)>,
}

impl<'a> SearchContext<'a> {
    pub fn new(deadline: Instant, cancel: &'a AtomicBool) -> Self {
        SearchContext { deadline, cancel, nodes: 0, progress: None }
    }

    pub fn with_progress(
        deadline: Instant,
        cancel: &'a AtomicBool,
        progress: &'a dyn Fn(u32, &[Candidate], u64),
    ) -> Self {
        SearchContext { deadline, cancel, nodes: 0, progress: Some(progress) }
    }

    /// Count one visited node; true when the search must abort.
    pub fn tick(&mut self) -> bool {
        self.nodes += 1;
        self.nodes % 2048 == 0
            && (Instant::now() >= self.deadline
                || self.cancel.load(Ordering::Relaxed))
    }

    pub fn timed_out_or_cancelled(&self) -> bool {
        Instant::now() >= self.deadline || self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug)]
pub struct SearchOutput {
    pub depth: u32,
    pub nodes: u64,
    pub ranked: Vec<Candidate>,
}

pub trait ChessEngine: Send {
    fn info(&self) -> EngineInfo;
    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput>;
}

/// Convert an internal side-to-move score to White's perspective (§5.6).
pub fn to_white_score(internal: i32, side_to_move: Color) -> Score {
    let white_cp = if side_to_move == Color::White { internal } else { -internal };
    if white_cp > MATE - 1000 {
        let ply = MATE - white_cp;
        Score::Mate(((ply + 1) / 2) as i32)
    } else if white_cp < -(MATE - 1000) {
        let ply = MATE + white_cp;
        Score::Mate(-(((ply + 1) / 2) as i32))
    } else {
        Score::Cp(white_cp)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct XorShift64Star(pub u64);

impl XorShift64Star {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// Validate a ranked output against the board it was searched on.
/// Err((offending_uci, reason)) on: empty ranking with legal moves
/// available, an illegal or duplicate ranked move, a PV that does not
/// start with its move or leaves the legal tree. Callers treat any
/// error as an engine fault: in matches the game is lost by forfeit.
pub fn validate_ranked(board: &Board, ranked: &[Candidate]) -> Result<(), (String, String)> {
    let legal: Vec<Move> = board.legal_moves();
    if legal.is_empty() {
        return Ok(());
    }
    if ranked.is_empty() {
        return Err((String::new(), "engine returned no moves".into()));
    }
    let legal_ucis: std::collections::HashSet<&str> =
        legal.iter().map(|m| m.uci.as_str()).collect();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for (i, cand) in ranked.iter().enumerate() {
        if cand.rank != (i + 1) as u32 {
            return Err((
                cand.move_uci.clone(),
                format!("rank {} out of sequence at position {}", cand.rank, i + 1),
            ));
        }
        let score_ok = match cand.score {
            Score::Cp(cp) => cp.abs() < 90_000,
            Score::Mate(n) => n != 0 && n.abs() <= 1000,
        };
        if !score_ok {
            return Err((
                cand.move_uci.clone(),
                format!("score out of range for '{}'", cand.move_uci),
            ));
        }
        if !legal_ucis.contains(cand.move_uci.as_str()) {
            return Err((
                cand.move_uci.clone(),
                format!("illegal ranked move '{}'", cand.move_uci),
            ));
        }
        if !seen.insert(cand.move_uci.as_str()) {
            return Err((
                cand.move_uci.clone(),
                format!("duplicate ranked move '{}'", cand.move_uci),
            ));
        }
        if cand.pv.first().map(|s| s.as_str()) != Some(cand.move_uci.as_str()) {
            return Err((
                cand.move_uci.clone(),
                format!("PV of '{}' does not start with the move", cand.move_uci),
            ));
        }
        let mut replay = board.clone();
        for step in &cand.pv {
            if replay.play_uci(step).is_err() {
                return Err((
                    cand.move_uci.clone(),
                    format!("illegal PV move '{step}' after '{}'", cand.move_uci),
                ));
            }
        }
    }
    if ranked.len() != legal.len() {
        return Err((
            String::new(),
            format!(
                "engine returned {} of {} legal moves",
                ranked.len(),
                legal.len()
            ),
        ));
    }
    Ok(())
}

/// Number of leading candidates tied at the best score (the rank-1
/// score; scores are White-perspective, the ranking itself is already
/// best-first for the side to move, so the tied set is a prefix).
pub fn equal_best_count(ranked: &[Candidate]) -> usize {
    match ranked.first() {
        None => 0,
        Some(best) => ranked
            .iter()
            .take_while(|c| c.score.white_value() == best.score.white_value())
            .count(),
    }
}

/// Shared move-selection policy (§5.7): returns an index into `ranked`.
///
/// Match play (PLAN §6.6) breaks exact score ties by the per-ply match
/// seed instead of always taking rank 1: deterministic engines would
/// otherwise replay the identical move whenever a position recurs and
/// end most depth-budget games in repetition draws. The pick stays
/// reproducible per seed (the match PGN records it). A unique best
/// score always wins, and every other purpose is unchanged.
pub fn choose_candidate(ranked: &[Candidate], purpose: &SearchPurpose, seed: u64) -> usize {
    let level = match purpose {
        SearchPurpose::Opponent { level } => *level,
        SearchPurpose::Match => {
            let pool = equal_best_count(ranked);
            if pool <= 1 {
                return 0;
            }
            let mut rng = XorShift64Star::new(seed);
            return (rng.next_u64() % pool as u64) as usize;
        }
        _ => return 0,
    };
    let n = ranked.len();
    if n == 0 {
        return 0;
    }
    let pool = match level {
        1 => n.min(8),
        2 => n.min(5),
        3 => n.min(3),
        _ => 1,
    };
    if pool <= 1 {
        0
    } else {
        let mut rng = XorShift64Star::new(seed);
        (rng.next_u64() % pool as u64) as usize
    }
}

/// Parameters distinguishing one baseline configuration from another (§5.9).
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub struct EngineConfig {
    pub mobility: i32,
    pub bishop_pair: i32,
    pub quiescence: bool,
}

#[cfg(test)]
impl EngineConfig {
    /// The exact historical baseline weights.
    pub const fn baseline() -> EngineConfig {
        EngineConfig { mobility: 2, bishop_pair: 30, quiescence: true }
    }
}

// Middlegame piece-square tables, White perspective, rank 8 first (§5.5).
#[cfg(test)]
const PST_PAWN: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    50, 50, 50, 50, 50, 50, 50, 50,
    10, 10, 20, 30, 30, 20, 10, 10,
    5, 5, 10, 25, 25, 10, 5, 5,
    0, 0, 0, 20, 20, 0, 0, 0,
    5, -5, -10, 0, 0, -10, -5, 5,
    5, 10, 10, -20, -20, 10, 10, 5,
    0, 0, 0, 0, 0, 0, 0, 0,
];
#[cfg(test)]
const PST_KNIGHT: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50,
    -40, -20, 0, 0, 0, 0, -20, -40,
    -30, 0, 10, 15, 15, 10, 0, -30,
    -30, 5, 15, 20, 20, 15, 5, -30,
    -30, 0, 15, 20, 20, 15, 0, -30,
    -30, 5, 10, 15, 15, 10, 5, -30,
    -40, -20, 0, 5, 5, 0, -20, -40,
    -50, -40, -30, -30, -30, -30, -40, -50,
];
#[cfg(test)]
const PST_BISHOP: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -10, 0, 5, 10, 10, 5, 0, -10,
    -10, 5, 5, 10, 10, 5, 5, -10,
    -10, 0, 10, 10, 10, 10, 0, -10,
    -10, 10, 10, 10, 10, 10, 10, -10,
    -10, 5, 0, 0, 0, 0, 5, -10,
    -20, -10, -10, -10, -10, -10, -10, -20,
];
#[cfg(test)]
const PST_ROOK: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    5, 10, 10, 10, 10, 10, 10, 5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    0, 0, 0, 5, 5, 0, 0, 0,
];
#[cfg(test)]
const PST_QUEEN: [i32; 64] = [
    -20, -10, -10, -5, -5, -10, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -10, 0, 5, 5, 5, 5, 0, -10,
    -5, 0, 5, 5, 5, 5, 0, -5,
    0, 0, 5, 5, 5, 5, 0, -5,
    -10, 5, 5, 5, 5, 5, 0, -10,
    -10, 0, 5, 0, 0, 0, 0, -10,
    -20, -10, -10, -5, -5, -10, -10, -20,
];
#[cfg(test)]
const PST_KING_MG: [i32; 64] = [
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -30, -40, -40, -50, -50, -40, -40, -30,
    -20, -30, -30, -40, -40, -30, -30, -20,
    -10, -20, -20, -20, -20, -20, -20, -10,
    20, 20, 0, 0, 0, 0, 20, 20,
    20, 30, 10, 0, 0, 10, 30, 20,
];
#[cfg(test)]
fn pst_value(table: &[i32; 64], color: Color, sq: Square) -> i32 {
    let file = sq.file() as usize;
    let white_idx = (7 - sq.rank() as usize) * 8 + file; // table: rank 8 first
    match color {
        Color::White => table[white_idx],
        Color::Black => table[sq.rank() as usize * 8 + file], // vertically mirrored
    }
}

#[cfg(test)]
fn pst_for(kind: PieceKind) -> &'static [i32; 64] {
    match kind {
        PieceKind::Pawn => &PST_PAWN,
        PieceKind::Knight => &PST_KNIGHT,
        PieceKind::Bishop => &PST_BISHOP,
        PieceKind::Rook => &PST_ROOK,
        PieceKind::Queen => &PST_QUEEN,
        PieceKind::King => &PST_KING_MG,
    }
}

/// The shared alpha-beta baseline (§5.3–§5.5), parameterised by `EngineConfig`.
#[cfg(test)]
pub struct AlphaBetaEngine {
    pub cfg: EngineConfig,
    info: EngineInfo,
}

#[cfg(test)]
impl AlphaBetaEngine {
    pub fn new(cfg: EngineConfig, info: EngineInfo) -> Self {
        AlphaBetaEngine { cfg, info }
    }

    /// Static evaluation from the side-to-move perspective (§5.5).
    pub fn evaluate(&self, board: &Board) -> i32 {
        let mut white = 0i32;
        let mut bishops = [0i32; 2];
        for (sq, color, kind) in board.pieces_iter() {
            let v = kind.material_value() + pst_value(pst_for(kind), color, sq);
            match color {
                Color::White => white += v,
                Color::Black => white -= v,
            }
            if kind == PieceKind::Bishop {
                bishops[color_index(color)] += 1;
            }
        }
        for (i, color) in [Color::White, Color::Black].into_iter().enumerate() {
            if bishops[i] >= 2 {
                match color {
                    Color::White => white += self.cfg.bishop_pair,
                    Color::Black => white -= self.cfg.bishop_pair,
                }
            }
        }
        let mobility = board.attacked_count(Color::White) as i32
            - board.attacked_count(Color::Black) as i32;
        white += self.cfg.mobility * mobility;

        match board.turn() {
            Color::White => white,
            Color::Black => -white,
        }
    }

    fn order_moves(&self, board: &Board, moves: &mut [Move], prev_best: Option<&str>) {
        let score_of = |m: &Move| -> i64 {
            let mut s: i64 = 0;
            if let Some(p) = m.promotion {
                s += 1_000_000 + 1000 * p.material_value() as i64;
            }
            if let Some(victim) = m.captured {
                let attacker = board
                    .piece_at(m.from)
                    .map(|(_, k)| k.material_value())
                    .unwrap_or(100);
                s += 10 * victim.material_value() as i64 - (attacker / 100) as i64;
            }
            if prev_best == Some(m.uci.as_str()) {
                s += 10_000_000;
            }
            s
        };
        moves.sort_by_key(|m| std::cmp::Reverse(score_of(m)));
    }

    fn negamax(
        &self,
        board: &Board,
        ctx: &mut SearchContext<'_>,
        depth: u32,
        ply: u32,
        alpha: i32,
        beta: i32,
    ) -> Option<(i32, Vec<String>)> {
        if ctx.tick() {
            return None;
        }
        // One move generation per node: derive mate/stalemate from it.
        let mut moves = board.legal_moves();
        if moves.is_empty() {
            return Some((
                if board.is_check() { -MATE + ply as i32 } else { 0 },
                Vec::new(),
            ));
        }
        if board.is_terminal_draw() {
            return Some((0, Vec::new()));
        }
        if depth == 0 {
            return if self.cfg.quiescence {
                self.quiescence(board, ctx, ply, alpha, beta, moves)
            } else {
                Some((self.evaluate(board), Vec::new()))
            };
        }
        self.order_moves(board, &mut moves, None);
        let mut best = -INF;
        let mut best_pv: Vec<String> = Vec::new();
        let mut alpha = alpha;
        for mv in &moves {
            let mut child = board.clone();
            if !child.play_trusted(mv) {
                continue;
            }
            let (score_child, pv_child) =
                self.negamax(&child, ctx, depth - 1, ply + 1, -beta, -alpha)?;
            let score = -score_child;
            if score > best {
                best = score;
                best_pv = std::iter::once(mv.uci.clone()).chain(pv_child).collect();
            }
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta {
                break;
            }
        }
        Some((best, best_pv))
    }

    fn quiescence(
        &self,
        board: &Board,
        ctx: &mut SearchContext<'_>,
        ply: u32,
        alpha: i32,
        beta: i32,
        legal: Vec<Move>,
    ) -> Option<(i32, Vec<String>)> {
        if ctx.tick() {
            return None;
        }
        if ply > 32 {
            return Some((self.evaluate(board), Vec::new()));
        }
        let mut alpha = alpha;
        if board.is_check() {
            if board.is_checkmate() {
                return Some((-MATE + ply as i32, Vec::new()));
            }
            let mut moves = legal;
            self.order_moves(board, &mut moves, None);
            let mut best = -INF;
            let mut best_pv = Vec::new();
            for mv in &moves {
                let mut child = board.clone();
                if !child.play_trusted(mv) {
                    continue;
                }
                let child_moves = child.legal_moves();
                let (s_child, pv_child) =
                    self.quiescence(&child, ctx, ply + 1, -beta, -alpha, child_moves)?;
                let s = -s_child;
                if s > best {
                    best = s;
                    best_pv = std::iter::once(mv.uci.clone()).chain(pv_child).collect();
                }
                if best > alpha {
                    alpha = best;
                }
                if alpha >= beta {
                    break;
                }
            }
            return Some((best, best_pv));
        }
        let stand_pat = self.evaluate(board);
        let mut best = stand_pat;
        if stand_pat > alpha {
            alpha = stand_pat;
        }
        if alpha >= beta {
            return Some((best, Vec::new()));
        }
        let mut captures: Vec<Move> = legal
            .into_iter()
            .filter(|m| m.captured.is_some())
            .collect();
        self.order_moves(board, &mut captures, None);
        let mut best_pv = Vec::new();
        for mv in &captures {
            let mut child = board.clone();
            if !child.play_trusted(mv) {
                continue;
            }
            let child_moves = child.legal_moves();
            let (s_child, pv_child) =
                self.quiescence(&child, ctx, ply + 1, -beta, -alpha, child_moves)?;
            let s = -s_child;
            if s > best {
                best = s;
                best_pv = std::iter::once(mv.uci.clone()).chain(pv_child).collect();
            }
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta {
                break;
            }
        }
        Some((best, best_pv))
    }
}

#[cfg(test)]
fn color_index(c: Color) -> usize {
    match c {
        Color::White => 0,
        Color::Black => 1,
    }
}

#[cfg(test)]
impl ChessEngine for AlphaBetaEngine {
    fn info(&self) -> EngineInfo {
        self.info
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
        let moves = board.legal_moves();
        if moves.is_empty() {
            return Some(SearchOutput { depth: 0, nodes: ctx.nodes, ranked: Vec::new() });
        }
        if moves.len() == 1 {
            let mv = &moves[0];
            let mut child = board.clone();
            child.play(mv).ok()?;
            let internal = -self.evaluate(&child);
            let cand = Candidate {
                rank: 1,
                score: to_white_score(internal, board.turn()),
                depth: 0,
                move_uci: mv.uci.clone(),
                pv: vec![mv.uci.clone()],
            };
            return Some(SearchOutput { depth: 0, nodes: ctx.nodes, ranked: vec![cand] });
        }

        let max_depth = req.max_depth.max(1);
        let full_window = req.multipv > 1;
        let mut ordered = moves;
        self.order_moves(board, &mut ordered, None);
        let mut last: Option<SearchOutput> = None;
        let mut prev_scores: Vec<(String, i32)> = Vec::new();

        for depth in 1..=max_depth {
            if depth > 1 {
                ordered.sort_by_key(|m| {
                    std::cmp::Reverse(
                        prev_scores
                            .iter()
                            .find(|(u, _)| *u == m.uci)
                            .map(|(_, s)| *s)
                            .unwrap_or(-INF),
                    )
                });
            }
            let mut results: Vec<(i32, Move, Vec<String>)> = Vec::new();
            let mut root_alpha = -INF;
            let mut aborted = false;
            for mv in &ordered {
                let mut child = board.clone();
                if !child.play_trusted(mv) {
                    continue;
                }
                let window = if full_window {
                    (-INF, INF)
                } else {
                    (-INF, -root_alpha)
                };
                let got = self.negamax(&child, ctx, depth - 1, 1, window.0, window.1);
                let (s_child, pv_child) = match got {
                    Some(v) => v,
                    None => {
                        aborted = true;
                        break;
                    }
                };
                let internal = -s_child;
                if !full_window && internal > root_alpha {
                    root_alpha = internal;
                }
                let mut pv = vec![mv.uci.clone()];
                pv.extend(pv_child);
                results.push((internal, mv.clone(), pv));
            }
            if aborted {
                break;
            }
            results.sort_by(|a, b| b.0.cmp(&a.0));
            prev_scores = results.iter().map(|(s, m, _)| (m.uci.clone(), *s)).collect();
            let side = board.turn();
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
            last = Some(SearchOutput { depth, nodes: ctx.nodes, ranked: ranked.clone() });
            if let Some(progress) = ctx.progress {
                let top: Vec<Candidate> = ranked.iter().take(req.multipv.max(1) as usize).cloned().collect();
                progress(depth, &top, ctx.nodes);
            }
            if best_internal >= MATE - 100 {
                break;
            }
            if ctx.timed_out_or_cancelled() {
                break;
            }
        }
        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }
        match last {
            Some(out) => Some(out),
            None => Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: self.static_ranking(board, &ordered),
            }),
        }
    }
}

#[cfg(test)]
impl AlphaBetaEngine {
    /// Complete deterministic depth-0 static ranking used when a deadline
    /// abort happens before depth 1 completes (never None on deadline).
    fn static_ranking(&self, board: &Board, root_moves: &[Move]) -> Vec<Candidate> {
        let side = board.turn();
        let mut rows: Vec<(i32, Move, Vec<String>)> = root_moves
            .iter()
            .map(|m| {
                let mut child = board.clone();
                let internal = if child.play_trusted(m) {
                    -self.evaluate(&child)
                } else {
                    0
                };
                (internal, m.clone(), vec![m.uci.clone()])
            })
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.uci.cmp(&b.1.uci)));
        rows.into_iter()
            .enumerate()
            .map(|(i, (internal, m, pv))| Candidate {
                rank: (i + 1) as u32,
                score: to_white_score(internal, side),
                depth: 0,
                move_uci: m.uci,
                pv,
            })
            .collect()
    }
}

/// Engine thread loop (§5.1/§5.8): owns one engine factory per search,
/// streams `Info` from the baseline via the progress callback. Each
/// `Search`/`StartMatch` command carries its own write-once cancel
/// token, so the thread never resets another request's cancellation.
pub fn run_engine_thread(
    cmd_rx: Receiver<EngineCmd>,
    event_tx: Sender<EngineEvent>,
    latest_analysis: std::sync::Arc<AtomicU64>,
    latest_opponent: std::sync::Arc<AtomicU64>,
) {
    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            EngineCmd::Quit => break,
            EngineCmd::Search(req, req_cancel) => {
                // Skip superseded or already cancelled queued searches:
                // more than one request of the same kind means only the
                // newest one is worth running.
                let latest = match req.purpose {
                    SearchPurpose::Opponent { .. } => &latest_opponent,
                    _ => &latest_analysis,
                };
                if req_cancel.load(Ordering::Relaxed)
                    || req.request_id != latest.load(Ordering::Relaxed)
                {
                    continue;
                }
                let board = match Board::from_fen(&req.fen) {
                    Ok(b) => b,
                    Err(e) => {
                        // Only report a failure for the still-current,
                        // uncancelled request: a stale bad request must
                        // never pop a dialog on a newer position.
                        if !req_cancel.load(Ordering::Relaxed)
                            && req.request_id == latest.load(Ordering::Relaxed)
                        {
                            let _ = event_tx.send(EngineEvent::SearchFailed {
                                request_id: req.request_id,
                                message: e,
                            });
                        }
                        continue;
                    }
                };
                let mut engine = match engines::create_engine(req.engine_id) {
                    Some(e) => e,
                    None => {
                        if !req_cancel.load(Ordering::Relaxed)
                            && req.request_id == latest.load(Ordering::Relaxed)
                        {
                            let _ = event_tx.send(EngineEvent::SearchFailed {
                                request_id: req.request_id,
                                message: format!("unknown engine id '{}'", req.engine_id),
                            });
                        }
                        continue;
                    }
                };
                let deadline = Instant::now() + Duration::from_millis(req.time_ms.max(1));
                let tx = event_tx.clone();
                let rid = req.request_id;
                let eid = req.engine_id;
                let progress = move |depth: u32, cands: &[Candidate], nodes: u64| {
                    let _ = tx.send(EngineEvent::Info {
                        request_id: rid,
                        depth,
                        nodes,
                        candidates: cands.to_vec(),
                    });
                };
                let mut ctx =
                    SearchContext::with_progress(deadline, req_cancel.as_ref(), &progress);
                let searched = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine.search(&board, &req, &mut ctx)
                }));
                // A cancelled or superseded search must never emit a
                // fault or a partial Done, not even after a panic.
                if req_cancel.load(Ordering::Relaxed)
                    || req.request_id != latest.load(Ordering::Relaxed)
                {
                    continue;
                }
                let out = match searched {
                    Ok(Some(out)) => out,
                    Ok(None) => {
                        let _ = event_tx.send(EngineEvent::EngineFault {
                            request_id: rid,
                            engine_id: eid,
                            move_uci: String::new(),
                            reason: "engine returned no output".into(),
                            purpose: req.purpose,
                        });
                        continue;
                    }
                    Err(_) => {
                        let _ = event_tx.send(EngineEvent::EngineFault {
                            request_id: rid,
                            engine_id: eid,
                            move_uci: String::new(),
                            reason: "engine panicked during search".into(),
                            purpose: req.purpose,
                        });
                        continue;
                    }
                };
                if let Err((bad_uci, why)) = validate_ranked(&board, &out.ranked) {
                    let _ = event_tx.send(EngineEvent::EngineFault {
                        request_id: rid,
                        engine_id: eid,
                        move_uci: bad_uci,
                        reason: why,
                        purpose: req.purpose,
                    });
                    continue;
                }
                let idx = choose_candidate(&out.ranked, &req.purpose, req.seed);
                let chosen_uci = out
                    .ranked
                    .get(idx)
                    .map(|c| c.move_uci.clone())
                    .unwrap_or_default();
                let top: Vec<Candidate> =
                    out.ranked.iter().take(req.multipv.max(1) as usize).cloned().collect();
                if !req_cancel.load(Ordering::Relaxed) {
                    let _ = event_tx.send(EngineEvent::Done {
                        request_id: req.request_id,
                        depth: out.depth,
                        nodes: out.nodes,
                        candidates: top,
                        chosen_uci,
                    });
                }
            }
            EngineCmd::StartMatch(mreq, match_cancel) => {
                if match_cancel.load(Ordering::Relaxed) {
                    continue;
                }
                let match_id = mreq.match_id;
                let tx = event_tx.clone();
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::r#match::run_match(&mreq, match_cancel.as_ref(), |p| {
                    use crate::r#match::MatchProgress::*;
                    let ev = match p {
                        GameStarted { game_index, white, black, fen } => {
                            Some(EngineEvent::MatchGameStarted { match_id, game_index, white, black, fen })
                        }
                        MovePlayed { game_index, ply, uci, engine_id, nodes, score, book } => {
                            Some(EngineEvent::MatchMove { match_id, game_index, ply, uci, engine_id, nodes, score, book })
                        }
                        MoveEvaluated { game_index, ply, score } => {
                            Some(EngineEvent::MatchMoveEvaluated { match_id, game_index, ply, score })
                        }
                        SearchProgress { engine_id, depth, nodes, candidates } => {
                            Some(EngineEvent::MatchSearchProgress { match_id, engine_id, depth, nodes, candidates })
                        }
                        GameEnded { record } => Some(EngineEvent::MatchGameEnded {
                            match_id,
                            record,
                        }),
                    };
                    if let Some(ev) = ev {
                        let _ = tx.send(ev);
                    }
                    })
                }));
                match ran {
                    Ok(games) => {
                        let _ = event_tx.send(EngineEvent::MatchEnded { match_id, games });
                    }
                    Err(_) => {
                        crate::log::add("engine thread panicked during match");
                        // A match cancelled via Stop must not emit a
                        // crash event/dialog.
                        if !match_cancel.load(Ordering::Relaxed) {
                            let _ = event_tx.send(EngineEvent::MatchFailed {
                                match_id,
                                message: "engine thread panicked during match".into(),
                            });
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(board: &Board, depth: u32) -> SearchOutput {
        let mut engine = AlphaBetaEngine::new(
            EngineConfig::baseline(),
            EngineInfo { id: "baseline", name: "Baseline", author: "test", version: "0", description_key: "engine.baseline.desc", multicore: false },
        );
        let cancel = AtomicBool::new(false);
        let req = SearchRequest {
            engine_id: "baseline",
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth: depth,
            time_ms: 10_000,
            seed: 1,
        };
        let mut ctx = SearchContext::new(Instant::now() + Duration::from_secs(10), &cancel);
        engine.search(board, &req, &mut ctx).expect("search must complete")
    }

    fn baseline() -> AlphaBetaEngine {
        AlphaBetaEngine::new(
            EngineConfig::baseline(),
            EngineInfo { id: "baseline", name: "Baseline", author: "test", version: "0", description_key: "engine.baseline.desc", multicore: false },
        )
    }

    #[test]
    fn evaluate_startpos_is_zero() {
        assert_eq!(baseline().evaluate(&Board::startpos()), 0);
    }

    #[test]
    fn pst_orientation_pawn_and_knight() {
        let e = baseline();
        let pawn_low = Board::from_fen("7k/8/8/8/8/8/4P3/7K w - - 0 1").unwrap();
        let pawn_high = Board::from_fen("7k/4P3/8/8/8/8/8/7K w - - 0 1").unwrap();
        assert!(e.evaluate(&pawn_high) > e.evaluate(&pawn_low));
        let knight_corner = Board::from_fen("7k/8/8/8/8/8/8/N6K w - - 0 1").unwrap();
        let knight_center = Board::from_fen("7k/8/8/8/3N4/8/8/7K w - - 0 1").unwrap();
        assert!(e.evaluate(&knight_center) > e.evaluate(&knight_corner));
    }

    #[test]
    fn pst_mirror_symmetry() {
        let e = baseline();
        let white = Board::from_fen("k7/4P3/8/8/8/8/8/7K w - - 0 1").unwrap();
        let black_mirror = Board::from_fen("7K/8/8/8/8/8/4p3/k7 b - - 0 1").unwrap();
        assert_eq!(e.evaluate(&white), e.evaluate(&black_mirror));
    }

    #[test]
    fn config_variants_diverge_on_mobility() {
        let board = Board::from_fen("4k3/8/8/4P3/8/8/5PPP/6K1 w - - 0 1").unwrap();
        let baseline_score = baseline().evaluate(&board);
        let custom = AlphaBetaEngine::new(
            EngineConfig { mobility: 9, bishop_pair: 20, quiescence: true },
            EngineInfo { id: "baseline", name: "Baseline", author: "test", version: "0", description_key: "engine.baseline.desc", multicore: false },
        );
        assert_ne!(baseline_score, custom.evaluate(&board));
    }

    #[test]
    fn validate_ranked_rejects_illegal_outputs() {
        let board = Board::startpos();
        let cand = |uci: &str, pv: Vec<String>| Candidate {
            rank: 1,
            score: Score::Cp(0),
            depth: 1,
            move_uci: uci.into(),
            pv,
        };
        // A complete, correct ranking validates (built from the legal list itself).
        let full: Vec<Candidate> = board
            .legal_moves()
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let mut c = cand(&m.uci, vec![m.uci.clone()]);
                c.rank = (i + 1) as u32;
                c
            })
            .collect();
        assert!(validate_ranked(&board, &full).is_ok());
        // A lone legal move is incomplete: the contract is ALL root moves.
        assert!(validate_ranked(&board, &[cand("e2e4", vec!["e2e4".into()])]).is_err());
        assert_eq!(
            validate_ranked(&board, &[cand("a1a1", vec!["a1a1".into()])]).unwrap_err().0,
            "a1a1"
        );
        assert!(validate_ranked(&board, &[]).is_err(), "empty ranking with legal moves");
        assert!(
            validate_ranked(
                &board,
                &[cand("e2e4", vec!["e2e4".into()]), cand("e2e4", vec!["e2e4".into()])]
            )
            .is_err(),
            "duplicate ranked move"
        );
        assert!(
            validate_ranked(&board, &[cand("e2e4", vec!["e2e4".into(), "e7e9".into()])]).is_err(),
            "illegal PV step"
        );
        assert!(
            validate_ranked(&board, &[cand("e2e4", vec!["d2d4".into()])]).is_err(),
            "PV must start with its move"
        );
    }

    #[test]
    fn finds_mate_in_one() {
        let board = Board::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
        let out = search(&board, 3);
        assert_eq!(out.ranked[0].move_uci, "e1e8");
        assert_eq!(out.ranked[0].score, Score::Mate(1));
    }

    #[test]
    fn captures_free_queen() {
        let board = Board::from_fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1").unwrap();
        let out = search(&board, 3);
        assert_eq!(out.ranked[0].move_uci, "d1d5");
    }

    #[test]
    fn promotes_to_queen() {
        let board = Board::from_fen("8/P7/8/8/8/8/k6K/8 w - - 0 1").unwrap();
        let out = search(&board, 2);
        assert_eq!(out.ranked[0].move_uci, "a7a8q");
    }

    #[test]
    fn stalemate_has_no_ranked_moves() {
        let board = Board::from_fen("k7/8/1Q6/8/8/8/8/K7 b - - 0 1").unwrap();
        let out = search(&board, 2);
        assert!(out.ranked.is_empty());
    }

    #[test]
    fn white_score_conversion_signs() {
        assert_eq!(to_white_score(-50, Color::Black), Score::Cp(50));
        assert_eq!(to_white_score(50, Color::White), Score::Cp(50));
        assert_eq!(to_white_score(MATE - 1, Color::White), Score::Mate(1));
        assert_eq!(to_white_score(MATE - 1, Color::Black), Score::Mate(-1));
        assert_eq!(to_white_score(-(MATE - 3), Color::White), Score::Mate(-2));
    }

    #[test]
    fn choose_candidate_policy() {
        let ranked: Vec<Candidate> = (0..10i32)
            .map(|i| Candidate {
                rank: (i + 1) as u32,
                score: Score::Cp(100 - 10 * i),
                depth: 3,
                move_uci: format!("m{i}"),
                pv: vec![format!("m{i}")],
            })
            .collect();
        assert_eq!(choose_candidate(&ranked, &SearchPurpose::Match, 42), 0);
        assert_eq!(choose_candidate(&ranked, &SearchPurpose::Opponent { level: 5 }, 42), 0);
        let l1: std::collections::HashSet<usize> = (1..40u64)
            .map(|s| choose_candidate(&ranked, &SearchPurpose::Opponent { level: 1 }, s))
            .collect();
        assert!(l1.iter().all(|i| *i < 8));
        assert!(l1.len() > 1, "level 1 must actually vary by seed");
        let l3: std::collections::HashSet<usize> = (1..40u64)
            .map(|s| choose_candidate(&ranked, &SearchPurpose::Opponent { level: 3 }, s))
            .collect();
        assert!(l3.iter().all(|i| *i < 3));
    }

    #[test]
    fn choose_candidate_match_breaks_ties_by_seed() {
        let ranked: Vec<Candidate> = (0..6i32)
            .map(|i| Candidate {
                rank: (i + 1) as u32,
                score: Score::Cp(if i < 3 { 50 } else { 50 - 10 * (i - 2) }),
                depth: 3,
                move_uci: format!("m{i}"),
                pv: vec![format!("m{i}")],
            })
            .collect();
        assert_eq!(equal_best_count(&ranked), 3);
        let picks: std::collections::HashSet<usize> = (0..40u64)
            .map(|s| choose_candidate(&ranked, &SearchPurpose::Match, s))
            .collect();
        assert!(
            picks.iter().all(|i| *i < 3),
            "match pick must stay in the equal-best pool: {picks:?}"
        );
        assert!(picks.len() > 1, "match tie-break must vary by seed");
        // Same seed, same pick (matches stay reproducible per seed).
        assert_eq!(
            choose_candidate(&ranked, &SearchPurpose::Match, 42),
            choose_candidate(&ranked, &SearchPurpose::Match, 42)
        );
        // A unique best score cannot be moved by the seed.
        let unique: Vec<Candidate> = (0..4i32)
            .map(|i| Candidate {
                rank: (i + 1) as u32,
                score: Score::Cp(100 - 10 * i),
                depth: 3,
                move_uci: format!("m{i}"),
                pv: vec![format!("m{i}")],
            })
            .collect();
        assert!((0..40u64).all(|s| choose_candidate(&unique, &SearchPurpose::Match, s) == 0));
    }

    #[test]
    fn tiny_budget_still_returns_depth_one() {
        let mut engine = baseline();
        let cancel = AtomicBool::new(false);
        let req = SearchRequest {
            engine_id: "baseline",
            fen: Board::startpos().to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth: 4,
            time_ms: 50,
            seed: 1,
        };
        let mut ctx = SearchContext::new(Instant::now() + Duration::from_millis(50), &cancel);
        let out = engine
            .search(&Board::startpos(), &req, &mut ctx)
            .expect("depth 1 must complete within 50 ms from startpos");
        assert!(out.depth >= 1);
        assert!(!out.ranked.is_empty());
    }

    #[test]
    fn baseline_past_deadline_returns_complete_ranking_and_cancel_returns_none() {
        let fen = "2bq2r1/1p6/r1kNp3/1R1Rn3/2p5/5BP1/pQ5P/6K1 w - - 0 40";
        let board = Board::from_fen(fen).unwrap();
        let legal = board.legal_moves().len();
        let req = SearchRequest {
            engine_id: "baseline",
            fen: fen.to_string(),
            request_id: 1,
            purpose: SearchPurpose::Match,
            multipv: 1,
            max_depth: 4,
            time_ms: 1,
            seed: 1,
        };
        let mut engine = baseline();
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext::new(
            Instant::now() - Duration::from_millis(5),
            &cancel,
        );
        let out = engine
            .search(&board, &req, &mut ctx)
            .expect("baseline must return a fallback ranking on an expired deadline");
        assert!(validate_ranked(&board, &out.ranked).is_ok());
        assert_eq!(out.ranked.len(), legal, "complete static fallback");

        let cancelled = AtomicBool::new(true);
        let mut ctx = SearchContext::new(Instant::now() + Duration::from_secs(10), &cancelled);
        assert!(
            engine.search(&board, &req, &mut ctx).is_none(),
            "baseline must still return None when cancelled"
        );
    }

    #[test]
    fn cancelled_queued_search_is_skipped_and_thread_moves_on() {
        use std::sync::mpsc;
        use std::thread;

        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCmd>();
        let (event_tx, event_rx) = mpsc::channel::<EngineEvent>();
        let latest_analysis = Arc::new(AtomicU64::new(4));
        let latest_opponent = Arc::new(AtomicU64::new(0));

        let req = |id: u64, max_depth: u32, time_ms: u64, multipv: u32| SearchRequest {
            engine_id: "qwen4basaltsc",
            fen: Board::startpos().to_fen(),
            request_id: id,
            purpose: SearchPurpose::Analysis,
            multipv,
            max_depth,
            time_ms,
            seed: 1,
        };

        // request_id 1 is stale (latest_analysis = 4); request_id 2 is
        // the current id but its own token is already set.
        let _ = cmd_tx.send(EngineCmd::Search(
            req(1, 64, 3_600_000, 3),
            Arc::new(AtomicBool::new(false)),
        ));
        let cancelled_cancel = Arc::new(AtomicBool::new(true));
        let _ = cmd_tx.send(EngineCmd::Search(
            req(2, 64, 3_600_000, 3),
            cancelled_cancel.clone(),
        ));
        let valid_cancel = Arc::new(AtomicBool::new(false));
        let _ = cmd_tx.send(EngineCmd::Search(
            req(4, 2, 5000, 1),
            valid_cancel.clone(),
        ));
        let _ = cmd_tx.send(EngineCmd::Quit);

        let (done_tx, done_rx) = mpsc::channel::<()>();
        let la = latest_analysis.clone();
        let lo = latest_opponent.clone();
        let handle = thread::spawn(move || {
            run_engine_thread(cmd_rx, event_tx, la, lo);
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("engine thread finished");
        handle.join().expect("engine thread joined");

        let events: Vec<EngineEvent> = event_rx.try_iter().collect();
        for ev in &events {
            match ev {
                EngineEvent::Info { request_id, .. }
                | EngineEvent::Done { request_id, .. }
                | EngineEvent::EngineFault { request_id, .. } => {
                    assert!(
                        *request_id != 1 && *request_id != 2,
                        "cancelled/stale request emitted an event: request_id={request_id}"
                    );
                }
                _ => {}
            }
        }
        let done_ids: Vec<u64> = events
            .iter()
            .filter_map(|ev| match ev {
                EngineEvent::Done { request_id, .. } => Some(*request_id),
                _ => None,
            })
            .collect();
        assert_eq!(done_ids, vec![4], "exactly the live request finishes");
        assert!(!valid_cancel.load(Ordering::Relaxed), "live token stays cleared");
        assert!(
            cancelled_cancel.load(Ordering::Relaxed),
            "engine thread never resets cancel tokens"
        );
    }

    #[test]
    fn pre_cancelled_match_does_not_run_or_block_following_search() {
        use std::sync::mpsc;
        use std::thread;

        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCmd>();
        let (event_tx, event_rx) = mpsc::channel::<EngineEvent>();
        let latest_analysis = Arc::new(AtomicU64::new(5));
        let latest_opponent = Arc::new(AtomicU64::new(0));

        let match_cancel = Arc::new(AtomicBool::new(true));
        let mreq = MatchRequest {
            match_id: 1,
            engine_a: "qwen4basaltsc",
            engine_b: "qwen4basaltsc",
            games: 4,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(
                crate::r#match::MatchBudget::FixedDepth(2),
            )),
            max_plies: 50,
            seed: 1,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: None,
        };
        let _ = cmd_tx.send(EngineCmd::StartMatch(mreq, match_cancel.clone()));
        let search_cancel = Arc::new(AtomicBool::new(false));
        let _ = cmd_tx.send(EngineCmd::Search(
            SearchRequest {
                engine_id: "qwen4basaltsc",
                fen: Board::startpos().to_fen(),
                request_id: 5,
                purpose: SearchPurpose::Analysis,
                multipv: 1,
                max_depth: 2,
                time_ms: 5000,
                seed: 1,
            },
            search_cancel.clone(),
        ));
        let _ = cmd_tx.send(EngineCmd::Quit);

        let (done_tx, done_rx) = mpsc::channel::<()>();
        let la = latest_analysis.clone();
        let lo = latest_opponent.clone();
        let handle = thread::spawn(move || {
            run_engine_thread(cmd_rx, event_tx, la, lo);
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("engine thread finished");
        handle.join().expect("engine thread joined");

        let events: Vec<EngineEvent> = event_rx.try_iter().collect();
        assert!(
            !events.iter().any(|ev| matches!(
                ev,
                EngineEvent::MatchGameStarted { match_id: 1, .. }
                    | EngineEvent::MatchMove { match_id: 1, .. }
                    | EngineEvent::MatchMoveEvaluated { match_id: 1, .. }
                    | EngineEvent::MatchSearchProgress { match_id: 1, .. }
                    | EngineEvent::MatchGameEnded { match_id: 1, .. }
                    | EngineEvent::MatchEnded { match_id: 1, .. }
            )),
            "a pre-cancelled match must not run or emit match events"
        );
        let done_ids: Vec<u64> = events
            .iter()
            .filter_map(|ev| match ev {
                EngineEvent::Done { request_id, .. } => Some(*request_id),
                _ => None,
            })
            .collect();
        assert_eq!(done_ids, vec![5], "following search still runs");
        assert!(
            match_cancel.load(Ordering::Relaxed),
            "pre-set match token stays set"
        );
    }

    #[test]
    fn search_failure_is_tagged_and_stale_failure_suppressed() {
        use std::sync::mpsc;
        use std::thread;

        let req = |id: u64, fen: &str, max_depth: u32| SearchRequest {
            engine_id: "qwen4basaltsc",
            fen: fen.to_string(),
            request_id: id,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth,
            time_ms: 5000,
            seed: 1,
        };

        // Case A: the current request with an invalid FEN reports
        // SearchFailed carrying its own request id; the thread survives.
        {
            let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCmd>();
            let (event_tx, event_rx) = mpsc::channel::<EngineEvent>();
            let latest_analysis = Arc::new(AtomicU64::new(7));
            let latest_opponent = Arc::new(AtomicU64::new(0));
            let _ = cmd_tx.send(EngineCmd::Search(
                req(7, "not a fen", 1),
                Arc::new(AtomicBool::new(false)),
            ));
            let _ = cmd_tx.send(EngineCmd::Quit);
            let (done_tx, done_rx) = mpsc::channel::<()>();
            let la = latest_analysis.clone();
            let lo = latest_opponent.clone();
            let handle = thread::spawn(move || {
                run_engine_thread(cmd_rx, event_tx, la, lo);
                let _ = done_tx.send(());
            });
            done_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("engine thread finished");
            handle.join().expect("engine thread joined");
            let events: Vec<EngineEvent> = event_rx.try_iter().collect();
            let failed: Vec<(u64, String)> = events
                .iter()
                .filter_map(|ev| match ev {
                    EngineEvent::SearchFailed { request_id, message } => {
                        Some((*request_id, message.clone()))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(failed.len(), 1, "exactly one SearchFailed");
            assert_eq!(failed[0].0, 7);
            assert!(!failed[0].1.is_empty(), "failure carries a message");
        }

        // Case B: a stale bad request (id 10 while latest is 11) reports
        // nothing; the live request 11 still runs and finishes.
        {
            let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCmd>();
            let (event_tx, event_rx) = mpsc::channel::<EngineEvent>();
            let latest_analysis = Arc::new(AtomicU64::new(11));
            let latest_opponent = Arc::new(AtomicU64::new(0));
            let _ = cmd_tx.send(EngineCmd::Search(
                req(10, "not a fen", 1),
                Arc::new(AtomicBool::new(false)),
            ));
            let _ = cmd_tx.send(EngineCmd::Search(
                req(11, &Board::startpos().to_fen(), 1),
                Arc::new(AtomicBool::new(false)),
            ));
            let _ = cmd_tx.send(EngineCmd::Quit);
            let (done_tx, done_rx) = mpsc::channel::<()>();
            let la = latest_analysis.clone();
            let lo = latest_opponent.clone();
            let handle = thread::spawn(move || {
                run_engine_thread(cmd_rx, event_tx, la, lo);
                let _ = done_tx.send(());
            });
            done_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("engine thread finished");
            handle.join().expect("engine thread joined");
            let events: Vec<EngineEvent> = event_rx.try_iter().collect();
            assert!(
                !events.iter().any(|ev| matches!(
                    ev,
                    EngineEvent::SearchFailed { request_id: 10, .. }
                )),
                "stale bad request must not report a failure"
            );
            let done_ids: Vec<u64> = events
                .iter()
                .filter_map(|ev| match ev {
                    EngineEvent::Done { request_id, .. } => Some(*request_id),
                    _ => None,
                })
                .collect();
            assert_eq!(done_ids, vec![11], "live search still finishes");
        }
    }
}
