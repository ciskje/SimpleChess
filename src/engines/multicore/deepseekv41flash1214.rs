//! DeepSeek V4.1 Flash 1214 (multi-core) — original chess engine module.
//!
//! Deterministic parallel root search: every root move is searched with a
//! full window by a fresh worker state, so scores and PVs do not depend on
//! the number of workers. Evaluation is a tapered hand-crafted evaluation
//! (material + PeSTO-style piece-square tables, mobility, pawn structure,
//! passed pawns, bishop pair, rooks on open files, outposts, pawn threats,
//! pawn shelter and king attack danger).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::board::{Board, Color, Move, PieceKind};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
};

const ENGINE_ID: &str = "deepseekv41flash1214";
const ENGINE_NAME: &str = "DeepSeek V4.1 Flash 1214";

const MAX_PLY: usize = 96;
const MATE_SCORE: i32 = 100_000;
const INF: i32 = 200_000;
const NO_MOVE: u16 = u16::MAX;
const MAX_WORKERS: usize = 16;
const TEMPO: i32 = 8;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: ENGINE_ID,
        name: ENGINE_NAME,
        author: ENGINE_NAME,
        version: "0.1.1",
        description_key: "engine.deepseekv41flash1214.desc",
        multicore: true,
    }
}

pub struct DeepSeekV41Flash1214Engine {}

pub fn create() -> DeepSeekV41Flash1214Engine {
    DeepSeekV41Flash1214Engine {}
}

impl ChessEngine for DeepSeekV41Flash1214Engine {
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
        let root_moves = board.legal_moves();
        if root_moves.is_empty() {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: Vec::new(),
            });
        }

        if root_moves.len() == 1 {
            let mv = &root_moves[0];
            let internal = static_root_score(board, mv);
            let candidate = make_candidate(
                board.turn(),
                1,
                internal,
                0,
                &mv.uci,
                Vec::new(),
            );
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: vec![candidate],
            });
        }

        let max_depth = req.max_depth.min(MAX_PLY as u32 - 4);
        if max_depth == 0 {
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked: static_ranking(board, &root_moves),
            });
        }

        let available = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let workers = available.min(root_moves.len()).min(MAX_WORKERS);

        let deadline = ctx.deadline;
        let cancel = ctx.cancel;
        let mut total_nodes = ctx.nodes;
        let mut last_depth = 0u32;
        let mut last_ranked: Vec<Candidate> = Vec::new();
        let mut completed = false;

        for depth in 1..=max_depth {
            if cancel.load(Ordering::Relaxed) {
                ctx.nodes = total_nodes;
                return None;
            }
            if Instant::now() >= deadline {
                ctx.nodes = total_nodes;
                if completed {
                    return Some(SearchOutput {
                        depth: last_depth,
                        nodes: total_nodes,
                        ranked: last_ranked,
                    });
                }
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                return Some(SearchOutput {
                    depth: 0,
                    nodes: total_nodes,
                    ranked: static_ranking(board, &root_moves),
                });
            }

            let partitions: Vec<(Vec<(usize, Result<RootSearchResult, ()>)>, u64)> = if workers > 1
            {
                let shared_abort = AtomicBool::new(false);
                std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(workers);
                    for worker in 0..workers {
                        let shared = &shared_abort;
                        let root = board;
                        let moves = &root_moves;
                        handles.push(scope.spawn(move || {
                            search_partition(
                                root,
                                moves,
                                depth,
                                worker,
                                workers,
                                deadline,
                                cancel,
                                shared,
                            )
                        }));
                    }
                    handles
                        .into_iter()
                        .map(|handle| handle.join().expect("engine worker panicked"))
                        .collect()
                })
            } else {
                let shared_abort = AtomicBool::new(false);
                vec![search_partition(
                    board,
                    &root_moves,
                    depth,
                    0,
                    1,
                    deadline,
                    cancel,
                    &shared_abort,
                )]
            };

            let mut aborted = false;
            let mut slots: Vec<Option<RootSearchResult>> =
                (0..root_moves.len()).map(|_| None).collect();
            for (entries, nodes) in partitions {
                total_nodes = total_nodes.saturating_add(nodes);
                for (index, result) in entries {
                    match result {
                        Ok(value) => slots[index] = Some(value),
                        Err(()) => aborted = true,
                    }
                }
            }
            ctx.nodes = total_nodes;

            if aborted || slots.iter().any(|slot| slot.is_none()) {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                if completed {
                    return Some(SearchOutput {
                        depth: last_depth,
                        nodes: total_nodes,
                        ranked: last_ranked,
                    });
                }
                return Some(SearchOutput {
                    depth: 0,
                    nodes: total_nodes,
                    ranked: static_ranking(board, &root_moves),
                });
            }

            let results: Vec<RootSearchResult> = slots.into_iter().map(|slot| slot.unwrap()).collect();
            let ranked = build_ranked(board.turn(), depth, &root_moves, results);
            last_depth = depth;
            last_ranked = ranked;
            completed = true;

            let nodes = total_nodes;
            if let Some(progress) = ctx.progress {
                progress(depth, &last_ranked, nodes);
            }
        }

        ctx.nodes = total_nodes;
        Some(SearchOutput {
            depth: last_depth,
            nodes: total_nodes,
            ranked: last_ranked,
        })
    }
}

#[derive(Clone)]
struct RootSearchResult {
    index: usize,
    score: i32,
    pv: Vec<u16>,
}

struct WorkerControl<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    shared_abort: &'a AtomicBool,
    nodes: u64,
}

impl Control for WorkerControl<'_> {
    fn tick(&mut self) -> bool {
        self.nodes = self.nodes.saturating_add(1);
        if self.shared_abort.load(Ordering::Relaxed)
            || self.cancel.load(Ordering::Relaxed)
            || Instant::now() >= self.deadline
        {
            self.shared_abort.store(true, Ordering::Relaxed);
            return true;
        }
        false
    }
}

fn search_partition(
    board: &Board,
    root_moves: &[Move],
    depth: u32,
    worker_index: usize,
    worker_count: usize,
    deadline: Instant,
    cancel: &AtomicBool,
    shared_abort: &AtomicBool,
) -> (Vec<(usize, Result<RootSearchResult, ()>)>, u64) {
    let mut entries = Vec::new();
    let mut total_nodes = 0u64;
    let mut index = worker_index;
    while index < root_moves.len() {
        if shared_abort.load(Ordering::Relaxed)
            || cancel.load(Ordering::Relaxed)
            || Instant::now() >= deadline
        {
            shared_abort.store(true, Ordering::Relaxed);
            entries.push((index, Err(())));
            break;
        }
        let mut control = WorkerControl {
            deadline,
            cancel,
            shared_abort,
            nodes: 0,
        };
        let result = search_root_move(board, &root_moves[index], index, depth, &mut control);
        total_nodes = total_nodes.saturating_add(control.nodes);
        let failed = result.is_err();
        entries.push((index, result));
        if failed {
            break;
        }
        index += worker_count;
    }
    (entries, total_nodes)
}

fn search_root_move<C: Control>(
    board: &Board,
    mv: &Move,
    index: usize,
    depth: u32,
    control: &mut C,
) -> Result<RootSearchResult, ()> {
    let mut child = board.clone();
    if !child.play_trusted(mv) {
        return Err(());
    }
    let mut searcher = Box::new(Searcher::new());
    let child_score = searcher.search(&child, depth as i32 - 1, 1, -INF, INF, 0, control)?;
    let pv = searcher.extract_pv(1);
    Ok(RootSearchResult {
        index,
        score: -child_score,
        pv,
    })
}

/// Complete deterministic depth-0 fallback: static evaluation of every
/// legal root move (used when the deadline aborts before any depth).
fn static_ranking(board: &Board, root_moves: &[Move]) -> Vec<Candidate> {
    let results = root_moves
        .iter()
        .enumerate()
        .map(|(index, mv)| RootSearchResult {
            index,
            score: static_root_score(board, mv),
            pv: Vec::new(),
        })
        .collect();
    build_ranked(board.turn(), 0, root_moves, results)
}

fn static_root_score(board: &Board, mv: &Move) -> i32 {
    let mut child = board.clone();
    if !child.play_trusted(mv) {
        return 0;
    }
    if child.legal_moves().is_empty() {
        if child.is_check() {
            return MATE_SCORE - 1;
        }
        return 0;
    }
    if child.is_terminal_draw() {
        return 0;
    }
    -evaluate_stm(&child)
}

fn build_ranked(
    turn: Color,
    depth: u32,
    root_moves: &[Move],
    mut results: Vec<RootSearchResult>,
) -> Vec<Candidate> {
    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| root_moves[a.index].uci.cmp(&root_moves[b.index].uci))
    });
    results
        .into_iter()
        .enumerate()
        .map(|(position, result)| {
            let mv = &root_moves[result.index];
            let mut pv = Vec::with_capacity(result.pv.len() + 1);
            pv.push(mv.uci.clone());
            for code in result.pv {
                pv.push(move_code_to_uci(code));
            }
            make_candidate(
                turn,
                (position + 1) as u32,
                result.score,
                depth,
                &mv.uci,
                pv,
            )
        })
        .collect()
}

fn make_candidate(
    turn: Color,
    rank: u32,
    internal_score: i32,
    depth: u32,
    move_uci: &str,
    mut pv: Vec<String>,
) -> Candidate {
    if pv.is_empty() {
        pv.push(move_uci.to_string());
    }
    Candidate {
        rank,
        score: public_score(internal_score, turn),
        depth,
        move_uci: move_uci.to_string(),
        pv,
    }
}

fn public_score(internal: i32, turn: Color) -> Score {
    if internal.abs() >= MATE_SCORE - 1_000 {
        let distance = MATE_SCORE - internal.abs();
        let moves = ((distance + 1) / 2).max(1);
        let root_wins = internal > 0;
        let white_wins = if turn == Color::White {
            root_wins
        } else {
            !root_wins
        };
        Score::Mate(if white_wins { moves } else { -moves })
    } else {
        let cp = if turn == Color::White {
            internal
        } else {
            -internal
        };
        Score::Cp(cp.clamp(-50_000, 50_000))
    }
}

trait Control {
    fn tick(&mut self) -> bool;
}

struct Searcher {
    history: [[[i32; 64]; 64]; 2],
    killers: [[u16; 2]; MAX_PLY],
    pv: [[u16; MAX_PLY]; MAX_PLY],
    pv_len: [usize; MAX_PLY],
}

impl Searcher {
    fn new() -> Searcher {
        Searcher {
            history: [[[0; 64]; 64]; 2],
            killers: [[NO_MOVE; 2]; MAX_PLY],
            pv: [[NO_MOVE; MAX_PLY]; MAX_PLY],
            pv_len: [0; MAX_PLY],
        }
    }

    fn extract_pv(&self, ply: usize) -> Vec<u16> {
        let end = self.pv_len[ply];
        if end <= ply {
            return Vec::new();
        }
        let mut line = Vec::with_capacity(end - ply);
        for index in ply..end {
            let code = self.pv[ply][index];
            if code == NO_MOVE {
                break;
            }
            line.push(code);
        }
        line
    }

    fn order_moves(
        &self,
        board: &Board,
        moves: Vec<Move>,
        ply: usize,
        captures_only: bool,
        in_check: bool,
    ) -> Vec<(i32, u16, Move)> {
        let stm = color_index(board.turn());
        let mut scored = Vec::with_capacity(moves.len());
        for mv in moves {
            let is_capture = mv.captured.is_some();
            let is_promotion = mv.promotion.is_some();
            if captures_only && !in_check && !is_capture && !is_promotion {
                continue;
            }
            let code = move_to_code(&mv);
            let score = self.order_score(board, &mv, code, stm, ply);
            scored.push((score, code, mv));
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
    }

    fn order_score(
        &self,
        board: &Board,
        mv: &Move,
        code: u16,
        stm: usize,
        ply: usize,
    ) -> i32 {
        let promotion = mv
            .promotion
            .map(|kind| kind.material_value())
            .unwrap_or(0);
        let victim = mv.captured.map(|kind| kind.material_value()).unwrap_or(0);
        let attacker = board
            .piece_at(mv.from)
            .map(|(_, kind)| kind.material_value())
            .unwrap_or(0);
        if mv.promotion.is_some() && mv.captured.is_some() {
            return 3_000_000 + victim * 100 + promotion * 10;
        }
        if mv.promotion.is_some() {
            return 2_000_000 + promotion * 10;
        }
        if mv.captured.is_some() {
            return 1_000_000 + victim * 100 - attacker / 10;
        }
        if ply < MAX_PLY {
            if self.killers[ply][0] == code {
                return 900_000;
            }
            if self.killers[ply][1] == code {
                return 800_000;
            }
        }
        self.history[stm][mv.from.0 as usize][mv.to.0 as usize]
    }

    fn record_cutoff(&mut self, ply: usize, code: u16, depth: i32, turn: Color, mv: &Move) {
        if ply < MAX_PLY {
            if self.killers[ply][0] != code {
                self.killers[ply][1] = self.killers[ply][0];
                self.killers[ply][0] = code;
            }
        }
        let side = color_index(turn);
        let from = mv.from.0 as usize;
        let to = mv.to.0 as usize;
        let d = depth.clamp(1, 16);
        let bonus = d * d * 4;
        let slot = &mut self.history[side][from][to];
        *slot = (*slot + bonus).min(500_000);
    }

    fn search<C: Control>(
        &mut self,
        board: &Board,
        depth: i32,
        ply: usize,
        mut alpha: i32,
        beta: i32,
        mut extensions: u8,
        control: &mut C,
    ) -> Result<i32, ()> {
        if depth <= 0 {
            return self.quiescence(board, ply, alpha, beta, control);
        }
        if control.tick() {
            return Err(());
        }
        self.pv_len[ply] = ply;
        if ply >= MAX_PLY - 2 {
            return Ok(evaluate_stm(board));
        }
        if board.is_terminal_draw() {
            return Ok(0);
        }
        let in_check = board.is_check();
        let mut depth = depth;
        if in_check && extensions < 4 && depth >= 1 && ply < MAX_PLY / 2 {
            depth += 1;
            extensions += 1;
        }
        let moves = board.legal_moves();
        if moves.is_empty() {
            return Ok(if in_check {
                -(MATE_SCORE - ply as i32)
            } else {
                0
            });
        }
        let scored = self.order_moves(board, moves, ply, false, in_check);
        let mut best_score = -INF;
        let mut legal_count = 0usize;
        for (_, code, mv) in scored {
            let mut child = board.clone();
            if !child.play_trusted(&mv) {
                continue;
            }
            let is_quiet = mv.captured.is_none() && mv.promotion.is_none();
            let score = if legal_count == 0 {
                -self.search(
                    &child,
                    depth - 1,
                    ply + 1,
                    -beta,
                    -alpha,
                    extensions,
                    control,
                )?
            } else {
                let mut reduction = 0i32;
                if depth >= 3 && is_quiet && !in_check && legal_count >= 3 {
                    reduction = 1;
                    if legal_count >= 8 && depth >= 4 {
                        reduction = 2;
                    }
                    if reduction >= depth - 1 {
                        reduction = (depth - 2).max(0);
                    }
                }
                let reduced_depth = (depth - 1 - reduction).max(0);
                let mut value = -self.search(
                    &child,
                    reduced_depth,
                    ply + 1,
                    -alpha - 1,
                    -alpha,
                    extensions,
                    control,
                )?;
                if value > alpha && reduction > 0 {
                    value = -self.search(
                        &child,
                        depth - 1,
                        ply + 1,
                        -alpha - 1,
                        -alpha,
                        extensions,
                        control,
                    )?;
                }
                if value > alpha && value < beta {
                    value = -self.search(
                        &child,
                        depth - 1,
                        ply + 1,
                        -beta,
                        -alpha,
                        extensions,
                        control,
                    )?;
                }
                value
            };
            legal_count += 1;
            if score > best_score {
                best_score = score;
                if score > alpha {
                    alpha = score;
                    self.pv[ply][ply] = code;
                    let child_end = self.pv_len[ply + 1].max(ply + 1);
                    let mut index = ply + 1;
                    while index < child_end {
                        self.pv[ply][index] = self.pv[ply + 1][index];
                        index += 1;
                    }
                    self.pv_len[ply] = child_end;
                }
            }
            if alpha >= beta {
                if is_quiet {
                    self.record_cutoff(ply, code, depth, board.turn(), &mv);
                }
                break;
            }
        }
        if legal_count == 0 {
            return Ok(if in_check {
                -(MATE_SCORE - ply as i32)
            } else {
                0
            });
        }
        Ok(best_score)
    }

    fn quiescence<C: Control>(
        &mut self,
        board: &Board,
        ply: usize,
        mut alpha: i32,
        beta: i32,
        control: &mut C,
    ) -> Result<i32, ()> {
        if control.tick() {
            return Err(());
        }
        self.pv_len[ply] = ply;
        if ply >= MAX_PLY - 1 {
            return Ok(evaluate_stm(board));
        }
        if board.is_terminal_draw() {
            return Ok(0);
        }
        let in_check = board.is_check();
        let moves = board.legal_moves();
        if moves.is_empty() {
            return Ok(if in_check {
                -(MATE_SCORE - ply as i32)
            } else {
                0
            });
        }
        let mut best = if in_check {
            -(MATE_SCORE - ply as i32)
        } else {
            let stand_pat = evaluate_stm(board);
            if stand_pat >= beta {
                return Ok(stand_pat);
            }
            if stand_pat > alpha {
                alpha = stand_pat;
            }
            stand_pat
        };
        let scored = self.order_moves(board, moves, ply, true, in_check);
        if scored.is_empty() {
            return Ok(best);
        }
        for (_, code, mv) in scored {
            let mut child = board.clone();
            if !child.play_trusted(&mv) {
                continue;
            }
            let score = -self.quiescence(&child, ply + 1, -beta, -alpha, control)?;
            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    self.pv[ply][ply] = code;
                    let child_end = self.pv_len[ply + 1].max(ply + 1);
                    let mut index = ply + 1;
                    while index < child_end {
                        self.pv[ply][index] = self.pv[ply + 1][index];
                        index += 1;
                    }
                    self.pv_len[ply] = child_end;
                }
            }
            if alpha >= beta {
                break;
            }
        }
        Ok(best)
    }
}

fn move_to_code(mv: &Move) -> u16 {
    let promotion = match mv.promotion {
        None => 0u16,
        Some(PieceKind::Knight) => 1,
        Some(PieceKind::Bishop) => 2,
        Some(PieceKind::Rook) => 3,
        Some(PieceKind::Queen) => 4,
        Some(PieceKind::King) => 0,
        Some(PieceKind::Pawn) => 0,
    };
    (mv.from.0 as u16 & 63) | ((mv.to.0 as u16 & 63) << 6) | (promotion << 12)
}

fn move_code_to_uci(code: u16) -> String {
    let from = code & 63;
    let to = (code >> 6) & 63;
    let promotion = (code >> 12) & 7;
    let mut text = square_to_uci(from);
    text.push_str(&square_to_uci(to));
    match promotion {
        1 => text.push('n'),
        2 => text.push('b'),
        3 => text.push('r'),
        4 => text.push('q'),
        _ => {}
    }
    text
}

fn square_to_uci(square: u16) -> String {
    let file = (square & 7) as u8;
    let rank = (square >> 3) as u8;
    let mut text = String::with_capacity(2);
    text.push((b'a' + file) as char);
    text.push((b'1' + rank) as char);
    text
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

const PAWN: usize = 0;
const KNIGHT: usize = 1;
const BISHOP: usize = 2;
const ROOK: usize = 3;
const QUEEN: usize = 4;
const KING: usize = 5;

fn color_index(color: Color) -> usize {
    match color {
        Color::White => 0,
        Color::Black => 1,
    }
}

fn kind_index(kind: PieceKind) -> usize {
    match kind {
        PieceKind::Pawn => PAWN,
        PieceKind::Knight => KNIGHT,
        PieceKind::Bishop => BISHOP,
        PieceKind::Rook => ROOK,
        PieceKind::Queen => QUEEN,
        PieceKind::King => KING,
    }
}

const MG_MATERIAL: [i32; 6] = [82, 337, 365, 477, 1025, 0];
const EG_MATERIAL: [i32; 6] = [94, 281, 297, 512, 936, 0];
const PHASE_WEIGHT: [i32; 6] = [0, 1, 1, 2, 4, 0];

// PeSTO-style piece-square tables, printed from rank 8 (row 0) to rank 1.
const MG_PST: [[i32; 64]; 6] = [
    // Pawn
    [
        0, 0, 0, 0, 0, 0, 0, 0,
        98, 134, 61, 95, 68, 126, 34, -11,
        -6, 7, 26, 31, 65, 56, 25, -20,
        -14, 13, 6, 21, 23, 12, 17, -23,
        -27, -2, -5, 12, 17, 6, 10, -25,
        -26, -4, -4, -10, 3, 3, 33, -12,
        -35, -1, -20, -23, -15, 24, 38, -22,
        0, 0, 0, 0, 0, 0, 0, 0,
    ],
    // Knight
    [
        -167, -89, -34, -49, 61, -97, -15, -107,
        -73, -41, 72, 36, 23, 62, 7, -17,
        -47, 60, 37, 65, 84, 129, 73, 44,
        -9, 17, 19, 53, 37, 69, 18, 22,
        -13, 4, 16, 13, 28, 19, 21, -8,
        -23, -9, 12, 10, 19, 17, 25, -16,
        -29, -53, -12, -3, -1, 18, -14, -19,
        -105, -21, -58, -33, -17, -28, -19, -23,
    ],
    // Bishop
    [
        -29, 4, -82, -37, -25, -42, 7, -8,
        -26, 16, -18, -13, 30, 59, 18, -47,
        -16, 37, 43, 40, 35, 50, 37, -2,
        -4, 5, 19, 50, 37, 37, 7, -2,
        -6, 13, 13, 26, 34, 12, 10, 4,
        0, 15, 15, 15, 14, 27, 18, 10,
        4, 15, 16, 0, 7, 21, 33, 1,
        -33, -3, -14, -21, -13, -12, -39, -21,
    ],
    // Rook
    [
        32, 42, 32, 51, 63, 9, 31, 43,
        27, 32, 58, 62, 80, 67, 26, 44,
        -5, 19, 26, 36, 17, 45, 61, 16,
        -24, -11, 7, 26, 24, 35, -8, -20,
        -36, -26, -12, -1, 9, -7, 6, -23,
        -45, -25, -16, -17, 3, 0, -5, -33,
        -44, -16, -20, -9, -1, 11, -6, -71,
        -19, -13, 1, 17, 16, 7, -37, -26,
    ],
    // Queen
    [
        -28, 0, 29, 12, 59, 44, 43, 45,
        -24, -39, -5, 1, -16, 57, 28, 54,
        -13, -17, 7, 8, 29, 56, 47, 57,
        -27, -27, -16, -16, -1, 17, -2, 1,
        -9, -26, -9, -10, -2, -4, 3, -3,
        -14, 2, -11, -2, -5, 2, 14, 5,
        -35, -8, 11, 2, 8, 15, -3, 1,
        -1, -18, -9, 10, -15, -25, -31, -50,
    ],
    // King
    [
        -65, 23, 16, -15, -56, -34, 2, 13,
        29, -1, -20, -7, -8, -4, -38, -29,
        -9, 24, 2, -16, -20, 6, 22, -22,
        -17, -20, -12, -27, -30, -25, -14, -36,
        -49, -1, -27, -39, -46, -44, -33, -51,
        -14, -14, -22, -46, -44, -30, -15, -27,
        1, 7, -8, -64, -43, -16, 9, 8,
        -15, 36, 12, -54, 8, -28, 24, 14,
    ],
];

const EG_PST: [[i32; 64]; 6] = [
    // Pawn
    [
        0, 0, 0, 0, 0, 0, 0, 0,
        178, 173, 158, 134, 147, 132, 165, 187,
        94, 100, 85, 67, 56, 53, 82, 84,
        32, 24, 13, 5, -2, 4, 17, 17,
        13, 9, -3, -7, -7, -8, 3, -1,
        4, 7, -6, 1, 0, -5, -1, -8,
        13, 8, 8, 10, 13, 0, 2, -7,
        0, 0, 0, 0, 0, 0, 0, 0,
    ],
    // Knight
    [
        -58, -38, -13, -28, -31, -27, -63, -99,
        -25, -8, -25, -2, -9, -25, -24, -52,
        -24, -20, 10, 9, -1, -9, -19, -41,
        -17, 3, 22, 22, 22, 11, 8, -18,
        -18, -6, 16, 25, 16, 17, 4, -18,
        -23, -3, -1, 15, 10, -3, -20, -22,
        -42, -20, -10, -5, -2, -20, -23, -44,
        -29, -51, -23, -15, -22, -18, -50, -64,
    ],
    // Bishop
    [
        -14, -21, -11, -8, -7, -9, -17, -24,
        -8, -4, 7, -12, -3, -13, -4, -14,
        2, -8, 0, -1, -2, 6, 0, 4,
        -3, 9, 12, 9, 14, 10, 3, 2,
        -6, 3, 13, 19, 7, 10, -3, -9,
        -12, -3, 8, 10, 13, 3, -7, -15,
        -14, -18, -7, -1, 4, -9, -15, -27,
        -23, -9, -23, -5, -9, -16, -5, -17,
    ],
    // Rook
    [
        13, 10, 18, 15, 12, 12, 8, 5,
        11, 13, 13, 11, -3, 3, 8, 3,
        7, 7, 7, 5, 4, -3, -5, -3,
        4, 3, 13, 1, 2, 1, -1, 2,
        3, 5, 8, 4, -5, -6, -8, -11,
        -4, 0, -5, -1, -7, -12, -8, -16,
        -6, -6, 0, 2, -9, -9, -11, -3,
        -9, 2, 3, -1, -5, -13, 4, -20,
    ],
    // Queen
    [
        -9, 22, 22, 27, 27, 19, 10, 20,
        -17, 20, 32, 41, 58, 25, 30, 0,
        -20, 6, 9, 49, 47, 35, 19, 9,
        3, 22, 24, 45, 57, 40, 57, 36,
        -18, 28, 19, 47, 31, 34, 39, 23,
        -16, -27, 15, 6, 9, 17, 10, 5,
        -22, -23, -30, -16, -16, -23, -36, -32,
        -33, -28, -22, -43, -5, -32, -20, -41,
    ],
    // King
    [
        -74, -35, -18, -18, -11, 15, 4, -17,
        -12, 17, 14, 17, 17, 38, 23, 11,
        10, 17, 23, 15, 20, 45, 44, 13,
        -8, 22, 24, 27, 26, 33, 26, 3,
        -18, -4, 21, 24, 27, 23, 9, -11,
        -19, -3, 11, 21, 23, 16, 7, -9,
        -27, -11, 4, 13, 14, 4, -5, -17,
        -53, -34, -21, -11, -28, -14, -24, -43,
    ],
];

const PASSED_MG: [i32; 8] = [0, 5, 10, 20, 40, 75, 140, 0];
const PASSED_EG: [i32; 8] = [0, 10, 20, 35, 65, 115, 210, 0];

const SAFETY_TABLE: [i32; 100] = [
    0, 0, 1, 2, 3, 5, 7, 9, 12, 15,
    18, 22, 26, 30, 35, 39, 44, 50, 56, 62,
    68, 75, 82, 85, 89, 97, 105, 113, 122, 131,
    140, 150, 169, 180, 191, 202, 213, 225, 237, 248,
    260, 272, 283, 295, 307, 319, 330, 342, 354, 366,
    377, 389, 401, 412, 424, 436, 448, 459, 471, 483,
    494, 500, 500, 500, 500, 500, 500, 500, 500, 500,
    500, 500, 500, 500, 500, 500, 500, 500, 500, 500,
    500, 500, 500, 500, 500, 500, 500, 500, 500, 500,
    500, 500, 500, 500, 500, 500, 500, 500, 500, 500,
];

const FILE_MASKS: [u64; 8] = build_file_masks();
const KNIGHT_ATTACKS: [u64; 64] = build_knight_attacks();
const KING_ATTACKS: [u64; 64] = build_king_attacks();
const PAWN_ATTACK_TABLE: [[u64; 64]; 2] = build_pawn_attack_table();

const fn build_file_masks() -> [u64; 8] {
    let mut masks = [0u64; 8];
    let mut file = 0usize;
    while file < 8 {
        let mut rank = 0usize;
        while rank < 8 {
            masks[file] |= 1u64 << (rank * 8 + file) as u32;
            rank += 1;
        }
        file += 1;
    }
    masks
}

const fn build_knight_attacks() -> [u64; 64] {
    let mut table = [0u64; 64];
    let offsets = [
        (1i32, 2i32),
        (2, 1),
        (2, -1),
        (1, -2),
        (-1, -2),
        (-2, -1),
        (-2, 1),
        (-1, 2),
    ];
    let mut square = 0usize;
    while square < 64 {
        let file = (square % 8) as i32;
        let rank = (square / 8) as i32;
        let mut bits = 0u64;
        let mut i = 0usize;
        while i < 8 {
            let nf = file + offsets[i].0;
            let nr = rank + offsets[i].1;
            if nf >= 0 && nf < 8 && nr >= 0 && nr < 8 {
                bits |= 1u64 << (nr * 8 + nf) as u32;
            }
            i += 1;
        }
        table[square] = bits;
        square += 1;
    }
    table
}

const fn build_king_attacks() -> [u64; 64] {
    let mut table = [0u64; 64];
    let mut square = 0usize;
    while square < 64 {
        let file = (square % 8) as i32;
        let rank = (square / 8) as i32;
        let mut bits = 0u64;
        let mut df = -1i32;
        while df <= 1 {
            let mut dr = -1i32;
            while dr <= 1 {
                if df != 0 || dr != 0 {
                    let nf = file + df;
                    let nr = rank + dr;
                    if nf >= 0 && nf < 8 && nr >= 0 && nr < 8 {
                        bits |= 1u64 << (nr * 8 + nf) as u32;
                    }
                }
                dr += 1;
            }
            df += 1;
        }
        table[square] = bits;
        square += 1;
    }
    table
}

const fn build_pawn_attack_table() -> [[u64; 64]; 2] {
    let mut table = [[0u64; 64]; 2];
    let mut square = 0usize;
    while square < 64 {
        let file = (square % 8) as i32;
        let rank = (square / 8) as i32;
        let mut white = 0u64;
        let mut black = 0u64;
        if rank < 7 {
            if file > 0 {
                white |= 1u64 << ((rank + 1) * 8 + file - 1) as u32;
            }
            if file < 7 {
                white |= 1u64 << ((rank + 1) * 8 + file + 1) as u32;
            }
        }
        if rank > 0 {
            if file > 0 {
                black |= 1u64 << ((rank - 1) * 8 + file - 1) as u32;
            }
            if file < 7 {
                black |= 1u64 << ((rank - 1) * 8 + file + 1) as u32;
            }
        }
        table[0][square] = white;
        table[1][square] = black;
        square += 1;
    }
    table
}

struct EvalPos {
    bb: [[u64; 6]; 2],
    occ: [u64; 2],
    all_occ: u64,
    king: [u8; 2],
}

impl EvalPos {
    fn from_board(board: &Board) -> EvalPos {
        let mut pos = EvalPos {
            bb: [[0; 6]; 2],
            occ: [0; 2],
            all_occ: 0,
            king: [0; 2],
        };
        for (square, color, kind) in board.pieces_iter() {
            let c = color_index(color);
            let k = kind_index(kind);
            let bit = 1u64 << square.0 as u32;
            pos.bb[c][k] |= bit;
            pos.occ[c] |= bit;
            pos.all_occ |= bit;
            if k == KING {
                pos.king[c] = square.0;
            }
        }
        pos
    }
}

fn pawn_attacks_bb(color: usize, pawns: u64) -> u64 {
    const FILE_A: u64 = 0x0101_0101_0101_0101;
    const FILE_H: u64 = 0x8080_8080_8080_8080;
    if color == 0 {
        ((pawns & !FILE_H) << 9) | ((pawns & !FILE_A) << 7)
    } else {
        ((pawns & !FILE_A) >> 9) | ((pawns & !FILE_H) >> 7)
    }
}

fn bishop_attacks(square: u8, occupancy: u64) -> u64 {
    let file = (square & 7) as i32;
    let rank = (square >> 3) as i32;
    let directions = [(1i32, 1i32), (1, -1), (-1, 1), (-1, -1)];
    let mut attacks = 0u64;
    for (df, dr) in directions {
        let mut f = file + df;
        let mut r = rank + dr;
        while f >= 0 && f < 8 && r >= 0 && r < 8 {
            let bit = 1u64 << (r * 8 + f) as u32;
            attacks |= bit;
            if occupancy & bit != 0 {
                break;
            }
            f += df;
            r += dr;
        }
    }
    attacks
}

fn rook_attacks(square: u8, occupancy: u64) -> u64 {
    let file = (square & 7) as i32;
    let rank = (square >> 3) as i32;
    let directions = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)];
    let mut attacks = 0u64;
    for (df, dr) in directions {
        let mut f = file + df;
        let mut r = rank + dr;
        while f >= 0 && f < 8 && r >= 0 && r < 8 {
            let bit = 1u64 << (r * 8 + f) as u32;
            attacks |= bit;
            if occupancy & bit != 0 {
                break;
            }
            f += df;
            r += dr;
        }
    }
    attacks
}

fn relative_rank(color: usize, square: u8) -> i32 {
    if color == 0 {
        (square >> 3) as i32
    } else {
        (7 - (square >> 3)) as i32
    }
}

fn chebyshev(a: u8, b: u8) -> i32 {
    let af = (a & 7) as i32;
    let ar = (a >> 3) as i32;
    let bf = (b & 7) as i32;
    let br = (b >> 3) as i32;
    (af - bf).abs().max((ar - br).abs())
}

fn passed_pawn_mask(color: usize, square: u8) -> u64 {
    let file = (square & 7) as i32;
    let rank = (square >> 3) as i32;
    let mut mask = 0u64;
    let r_start = if color == 0 { rank + 1 } else { 0 };
    let r_end = if color == 0 { 8 } else { rank };
    let mut r = r_start;
    while r < r_end {
        let mut df = -1i32;
        while df <= 1 {
            let f = file + df;
            if f >= 0 && f < 8 {
                mask |= 1u64 << (r * 8 + f) as u32;
            }
            df += 1;
        }
        r += 1;
    }
    mask
}

fn eval_white(board: &Board) -> i32 {
    let pos = EvalPos::from_board(board);
    let mut mg = [0i32; 2];
    let mut eg = [0i32; 2];
    let mut phase = 0i32;

    for color in 0..2 {
        for kind in 0..6 {
            let mut pieces = pos.bb[color][kind];
            while pieces != 0 {
                let square = pieces.trailing_zeros() as u8;
                pieces &= pieces - 1;
                let table_index = if color == 0 {
                    (square ^ 56) as usize
                } else {
                    square as usize
                };
                mg[color] += MG_MATERIAL[kind] + MG_PST[kind][table_index];
                eg[color] += EG_MATERIAL[kind] + EG_PST[kind][table_index];
                phase += PHASE_WEIGHT[kind];
            }
        }
    }
    let phase = phase.clamp(0, 24);

    let pawn_attacks = [
        pawn_attacks_bb(0, pos.bb[0][PAWN]),
        pawn_attacks_bb(1, pos.bb[1][PAWN]),
    ];
    let king_zone = [
        KING_ATTACKS[pos.king[0] as usize] | (1u64 << pos.king[0] as u32),
        KING_ATTACKS[pos.king[1] as usize] | (1u64 << pos.king[1] as u32),
    ];
    let mut all_attacks = [pawn_attacks[0], pawn_attacks[1]];
    let mut zone_count = [0i32; 2];
    let mut zone_weight = [0i32; 2];
    let mut zone_squares = [0u64; 2];

    for color in 0..2 {
        let them = 1 - color;
        let enemy_pawn_attacks = pawn_attacks[them];

        let king_attacks = KING_ATTACKS[pos.king[color] as usize];
        all_attacks[color] |= king_attacks;

        let mut pawns = pos.bb[color][PAWN];
        while pawns != 0 {
            let square = pawns.trailing_zeros() as u8;
            pawns &= pawns - 1;
            let attacks = PAWN_ATTACK_TABLE[color][square as usize];
            let hit = attacks & king_zone[them];
            if hit != 0 {
                zone_count[color] += 1;
                zone_weight[color] += 1;
                zone_squares[color] |= hit;
            }
        }

        let mut knights = pos.bb[color][KNIGHT];
        while knights != 0 {
            let square = knights.trailing_zeros() as u8;
            knights &= knights - 1;
            let attacks = KNIGHT_ATTACKS[square as usize];
            all_attacks[color] |= attacks;
            let hit = attacks & king_zone[them];
            if hit != 0 {
                zone_count[color] += 1;
                zone_weight[color] += 2;
                zone_squares[color] |= hit;
            }
            let mobility = (attacks & !pos.occ[color] & !enemy_pawn_attacks).count_ones() as i32;
            mg[color] += (mobility - 4) * 5;
            eg[color] += (mobility - 4) * 4;
            let rel = relative_rank(color, square);
            let bit = 1u64 << square as u32;
            if (3..=5).contains(&rel)
                && (pawn_attacks[them] & bit) == 0
                && (pawn_attacks[color] & bit) != 0
            {
                mg[color] += 18;
                eg[color] += 10;
            }
        }

        let mut bishops = pos.bb[color][BISHOP];
        while bishops != 0 {
            let square = bishops.trailing_zeros() as u8;
            bishops &= bishops - 1;
            let attacks = bishop_attacks(square, pos.all_occ);
            all_attacks[color] |= attacks;
            let hit = attacks & king_zone[them];
            if hit != 0 {
                zone_count[color] += 1;
                zone_weight[color] += 2;
                zone_squares[color] |= hit;
            }
            let mobility = (attacks & !pos.occ[color] & !enemy_pawn_attacks).count_ones() as i32;
            mg[color] += (mobility - 6) * 4;
            eg[color] += (mobility - 6) * 4;
            let rel = relative_rank(color, square);
            let bit = 1u64 << square as u32;
            if (3..=5).contains(&rel)
                && (pawn_attacks[them] & bit) == 0
                && (pawn_attacks[color] & bit) != 0
            {
                mg[color] += 10;
                eg[color] += 8;
            }
        }

        let mut rooks = pos.bb[color][ROOK];
        while rooks != 0 {
            let square = rooks.trailing_zeros() as u8;
            rooks &= rooks - 1;
            let attacks = rook_attacks(square, pos.all_occ);
            all_attacks[color] |= attacks;
            let hit = attacks & king_zone[them];
            if hit != 0 {
                zone_count[color] += 1;
                zone_weight[color] += 3;
                zone_squares[color] |= hit;
            }
            let mobility = (attacks & !pos.occ[color] & !enemy_pawn_attacks).count_ones() as i32;
            mg[color] += (mobility - 7) * 2;
            eg[color] += (mobility - 7) * 4;
            let file = (square & 7) as usize;
            let file_mask = FILE_MASKS[file];
            let own_pawn = pos.bb[color][PAWN] & file_mask;
            let enemy_pawn = pos.bb[them][PAWN] & file_mask;
            if own_pawn == 0 {
                if enemy_pawn == 0 {
                    mg[color] += 25;
                    eg[color] += 15;
                } else {
                    mg[color] += 12;
                    eg[color] += 8;
                }
            }
            if relative_rank(color, square) == 6 {
                mg[color] += 20;
                eg[color] += 25;
            }
        }

        let mut queens = pos.bb[color][QUEEN];
        while queens != 0 {
            let square = queens.trailing_zeros() as u8;
            queens &= queens - 1;
            let attacks =
                bishop_attacks(square, pos.all_occ) | rook_attacks(square, pos.all_occ);
            all_attacks[color] |= attacks;
            let hit = attacks & king_zone[them];
            if hit != 0 {
                zone_count[color] += 1;
                zone_weight[color] += 5;
                zone_squares[color] |= hit;
            }
            let mobility = (attacks & !pos.occ[color] & !enemy_pawn_attacks).count_ones() as i32;
            mg[color] += mobility - 13;
            eg[color] += (mobility - 13) * 2;
        }
    }

    for color in 0..2 {
        let them = 1 - color;
        let attacked = pawn_attacks[them] & pos.occ[color];
        for kind in [KNIGHT, BISHOP, ROOK, QUEEN] {
            let mut pieces = attacked & pos.bb[color][kind];
            while pieces != 0 {
                let square = pieces.trailing_zeros() as u8;
                pieces &= pieces - 1;
                let defended = all_attacks[color] & (1u64 << square as u32) != 0;
                let (mg_penalty, eg_penalty) = match kind {
                    KNIGHT | BISHOP => (25, 20),
                    ROOK => (30, 25),
                    _ => (35, 30),
                };
                let scale = if defended { 1 } else { 2 };
                mg[color] -= mg_penalty * scale / 2;
                eg[color] -= eg_penalty * scale / 2;
            }
        }
    }

    for color in 0..2 {
        let own = pos.bb[color][PAWN];
        let opponent = pos.bb[1 - color][PAWN];
        for file in 0..8 {
            let count = (own & FILE_MASKS[file]).count_ones() as i32;
            if count > 1 {
                mg[color] -= 12 * (count - 1);
                eg[color] -= 20 * (count - 1);
            }
        }
        let mut pawns = own;
        while pawns != 0 {
            let square = pawns.trailing_zeros() as u8;
            pawns &= pawns - 1;
            let file = (square & 7) as usize;
            let bit = 1u64 << square as u32;
            let mut adjacent = 0u64;
            if file > 0 {
                adjacent |= FILE_MASKS[file - 1];
            }
            if file < 7 {
                adjacent |= FILE_MASKS[file + 1];
            }
            if own & adjacent == 0 {
                mg[color] -= 15;
                eg[color] -= 12;
            }
            if pawn_attacks[color] & bit != 0 {
                mg[color] += 6;
                eg[color] += 4;
            }
            if opponent & passed_pawn_mask(color, square) == 0 {
                let rel = relative_rank(color, square) as usize;
                mg[color] += PASSED_MG[rel];
                eg[color] += PASSED_EG[rel];
                if pawn_attacks[color] & bit != 0 {
                    mg[color] += 10;
                    eg[color] += 12;
                }
                if rel >= 3 {
                    let push_sq = if color == 0 {
                        (square + 8).min(63)
                    } else {
                        square.saturating_sub(8)
                    };
                    let own_king_distance = chebyshev(pos.king[color], push_sq);
                    let enemy_king_distance = chebyshev(pos.king[1 - color], push_sq);
                    let weight = rel as i32 - 2;
                    eg[color] += (enemy_king_distance * 3 - own_king_distance * 2) * weight;
                }
            }
        }
    }

    for color in 0..2 {
        if pos.bb[color][BISHOP].count_ones() >= 2 {
            mg[color] += 30;
            eg[color] += 50;
        }
    }

    for color in 0..2 {
        let king_square = pos.king[color];
        let king_file = (king_square & 7) as i32;
        let king_rank = (king_square >> 3) as i32;
        let forward = if color == 0 { 1 } else { -1 };
        let mut shelter = 0i32;
        for offset in -1..=1 {
            let file = king_file + offset;
            if file < 0 || file >= 8 {
                continue;
            }
            let mut covered = false;
            let near_rank = king_rank + forward;
            if near_rank >= 0 && near_rank < 8 {
                let square = (near_rank * 8 + file) as u8;
                if pos.bb[color][PAWN] & (1u64 << square as u32) != 0 {
                    shelter += 12;
                    covered = true;
                }
            }
            if !covered {
                let far_rank = king_rank + 2 * forward;
                if far_rank >= 0 && far_rank < 8 {
                    let square = (far_rank * 8 + file) as u8;
                    if pos.bb[color][PAWN] & (1u64 << square as u32) != 0 {
                        shelter += 6;
                        covered = true;
                    }
                }
            }
            if !covered {
                shelter -= 12;
            }
        }
        mg[color] += shelter;

        let them = 1 - color;
        let attackers = zone_count[them];
        if attackers >= 2 {
            let attacked_squares =
                (zone_squares[them] & king_zone[color]).count_ones() as i32;
            let units =
                zone_weight[them] * 2 + attacked_squares * 2 + (attackers - 1) * 3;
            let danger = SAFETY_TABLE[units.clamp(0, 99) as usize];
            mg[color] -= danger;
        }
    }

    let mg_diff = mg[0] - mg[1];
    let eg_diff = eg[0] - eg[1];
    ((mg_diff * phase + eg_diff * (24 - phase)) / 24).clamp(-40_000, 40_000)
}

fn evaluate_stm(board: &Board) -> i32 {
    let white = eval_white(board);
    let score = match board.turn() {
        Color::White => white,
        Color::Black => -white,
    };
    (score + TEMPO).clamp(-40_000, 40_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn make_request(engine_id: &'static str, max_depth: u32, time_ms: u64) -> SearchRequest {
        SearchRequest {
            engine_id,
            fen: String::new(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 7,
        }
    }

    fn run_search(board: &Board, max_depth: u32, time_ms: u64) -> Option<SearchOutput> {
        let mut engine = create();
        let request = make_request(ENGINE_ID, max_depth, time_ms);
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        engine.search(board, &request, &mut ctx)
    }

    fn validate_output(board: &Board, output: &SearchOutput) {
        let legal = board.legal_moves();
        assert_eq!(output.ranked.len(), legal.len());
        let mut seen = std::collections::HashSet::new();
        for (index, candidate) in output.ranked.iter().enumerate() {
            assert_eq!(candidate.rank, (index + 1) as u32);
            assert!(seen.insert(candidate.move_uci.clone()), "duplicate move");
            assert!(legal.iter().any(|m| m.uci == candidate.move_uci));
            assert!(!candidate.pv.is_empty());
            assert_eq!(candidate.pv[0], candidate.move_uci);
            let mut check = board.clone();
            for uci in &candidate.pv {
                check.play_uci(uci).expect("PV must be legal");
            }
        }
    }

    #[test]
    fn metadata_follows_engine_naming() {
        let info = info();
        assert_eq!(info.id, "deepseekv41flash1214");
        assert_eq!(info.name, "DeepSeek V4.1 Flash 1214");
        assert_eq!(info.author, "DeepSeek V4.1 Flash 1214");
        assert_eq!(info.description_key, "engine.deepseekv41flash1214.desc");
        assert!(info.multicore);
    }

    #[test]
    fn mate_in_one_white() {
        let board = Board::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
        let output = run_search(&board, 3, 2000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "e1e8");
        assert!(matches!(output.ranked[0].score, Score::Mate(1)));
        validate_output(&board, &output);
    }

    #[test]
    fn free_queen_capture() {
        let board = Board::from_fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1").unwrap();
        let output = run_search(&board, 2, 2000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "d1d5");
        assert!(matches!(output.ranked[0].score, Score::Cp(v) if v > 200));
        validate_output(&board, &output);
    }

    #[test]
    fn promotion_prefers_queen() {
        let board = Board::from_fen("8/P7/8/8/8/8/k6K/8 w - - 0 1").unwrap();
        let output = run_search(&board, 2, 2000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "a7a8q");
        validate_output(&board, &output);
    }

    #[test]
    fn free_queen_black_to_move() {
        let board = Board::from_fen("3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1").unwrap();
        let output = run_search(&board, 2, 2000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "d8d4");
        let value = output.ranked[0].score.white_value();
        assert!(value < -200, "expected Black advantage, got {value}");
        validate_output(&board, &output);
    }

    #[test]
    fn mate_in_one_black() {
        let board = Board::from_fen("4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1").unwrap();
        let output = run_search(&board, 3, 2000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "e8e1");
        assert!(matches!(output.ranked[0].score, Score::Mate(-1)));
        validate_output(&board, &output);
    }

    #[test]
    fn stalemate_has_no_ranked_moves() {
        let board = Board::from_fen("k7/8/1Q6/8/8/8/8/K7 b - - 0 1").unwrap();
        let output = run_search(&board, 4, 1000).expect("search result");
        assert!(output.ranked.is_empty());
        assert_eq!(output.depth, 0);
    }

    #[test]
    fn start_position_budget_returns_completed_depth() {
        let board = Board::startpos();
        let output = run_search(&board, 4, 50).expect("search result");
        assert!(output.depth >= 1);
        validate_output(&board, &output);
    }

    #[test]
    fn start_position_tiny_budget_returns_promptly() {
        let board = Board::startpos();
        let start = Instant::now();
        if let Some(output) = run_search(&board, 4, 1) {
            if !output.ranked.is_empty() {
                validate_output(&board, &output);
            }
        }
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn single_legal_move_is_returned_without_search() {
        let board = Board::from_fen("7k/8/8/8/8/8/6q1/6K1 w - - 0 1").unwrap();
        assert_eq!(board.legal_moves().len(), 1);
        let output = run_search(&board, 5, 1000).expect("search result");
        assert_eq!(output.ranked.len(), 1);
        assert_eq!(output.ranked[0].move_uci, "g1g2");
        validate_output(&board, &output);
    }

    #[test]
    fn zero_depth_still_returns_complete_ranking() {
        let board = Board::startpos();
        let output = run_search(&board, 0, 1000).expect("search result");
        assert_eq!(output.depth, 0);
        validate_output(&board, &output);
    }

    #[test]
    fn evaluation_is_balanced_at_start() {
        assert_eq!(eval_white(&Board::startpos()), 0);
    }

    #[test]
    fn passed_pawn_advancement_scores_higher() {
        let back = Board::from_fen("4k3/8/8/8/4P3/8/8/4K3 w - - 0 1").unwrap();
        let forward = Board::from_fen("4k3/8/8/4P3/8/8/8/4K3 w - - 0 1").unwrap();
        assert!(eval_white(&forward) > eval_white(&back));
    }

    #[test]
    fn rook_on_open_file_is_rewarded() {
        let open = Board::from_fen("4k3/8/8/8/8/8/2P5/3RK3 w - - 0 1").unwrap();
        let blocked = Board::from_fen("4k3/8/8/8/8/8/3P4/3RK3 w - - 0 1").unwrap();
        assert!(eval_white(&open) > eval_white(&blocked));
    }
}
