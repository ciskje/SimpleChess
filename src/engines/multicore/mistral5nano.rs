use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const MATE: i32 = 100_000;
const MATE_FLOOR: i32 = 90_000;
const INF: i32 = 1_000_000;
const MAX_QDEPTH: u32 = 6;
const MAX_WORKERS: usize = 8;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "mistral5nano",
        name: "Mistral 5 Nano",
        author: "Mistral 5 Nano",
        version: "0.1.2",
        description_key: "engine.mistral5nano.desc",
        multicore: true,
    }
}

pub struct Mistral5NanoEngine;

pub fn create() -> Mistral5NanoEngine {
    Mistral5NanoEngine
}

struct SearchResult {
    score: i32,
    pv: Vec<String>,
}

struct RootResult {
    uci: String,
    score: i32,
    pv: Vec<String>,
}

trait Poll {
    fn tick(&mut self) -> bool;
}

struct ContextPoll<'ctx, 'search> {
    ctx: &'ctx mut SearchContext<'search>,
}

impl Poll for ContextPoll<'_, '_> {
    fn tick(&mut self) -> bool {
        self.ctx.tick()
    }
}

struct WorkerPoll<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    nodes: u64,
}

impl Poll for WorkerPoll<'_> {
    fn tick(&mut self) -> bool {
        self.nodes = self.nodes.saturating_add(1);
        self.cancel.load(Ordering::SeqCst) || Instant::now() >= self.deadline
    }
}

fn checkmate_value(ply: u32) -> i32 {
    // At ply p the side to move has been mated by ceil(p / 2) moves.
    let distance = ((ply + 1) / 2).max(1).min(100) as i32;
    -(MATE - distance * 100)
}

fn terminal_result(board: &Board, ply: u32) -> SearchResult {
    if board.is_checkmate() {
        SearchResult {
            score: checkmate_value(ply),
            pv: Vec::new(),
        }
    } else {
        SearchResult {
            score: 0,
            pv: Vec::new(),
        }
    }
}

fn public_score(side_score: i32, turn: Color) -> Score {
    let white_score = if turn == Color::White {
        side_score
    } else {
        -side_score
    };
    if white_score.abs() >= MATE_FLOOR {
        let distance = ((MATE - white_score.abs()) / 100).max(1).min(100);
        Score::Mate(if white_score > 0 { distance } else { -distance })
    } else {
        Score::Cp(white_score)
    }
}

fn positional_piece(kind: PieceKind, color: Color, sq: Square) -> (i32, i32) {
    // Reflect Black's squares so rank zero is always the owner's home rank.
    let file = sq.file() as i32;
    let rank = match color {
        Color::White => sq.rank() as i32,
        Color::Black => 7 - sq.rank() as i32,
    };
    let center_distance = (file - 3).abs() + (rank - 3).abs();
    let center = 6 - center_distance;
    match kind {
        PieceKind::Pawn => (rank * 3 + center / 2, rank * 7 + center / 3),
        PieceKind::Knight => (center * 4, center * 3),
        PieceKind::Bishop => (center * 2 + rank / 2, center * 3),
        PieceKind::Rook => ((if rank >= 5 { 4 } else { 0 }) + center / 4, center * 2),
        PieceKind::Queen => (center / 2, center),
        PieceKind::King => (if rank < 4 { -center * 2 } else { center * 3 }, center * 4),
    }
}

fn file_counts(pawns: &[i32; 64]) -> [i32; 8] {
    let mut counts = [0i32; 8];
    for index in 0usize..64 {
        let sq = Square::from_coords((index % 8) as u8, (index / 8) as u8);
        counts[sq.file() as usize] += pawns[index];
    }
    counts
}

fn pawn_structure(pawns: &[i32; 64], enemy: &[i32; 64], color: Color) -> (i32, i32) {
    let files = file_counts(pawns);
    let mut mg = 0i32;
    let mut eg = 0i32;
    for index in 0usize..64 {
        if pawns[index] == 0 {
            continue;
        }
        let sq = Square::from_coords((index % 8) as u8, (index / 8) as u8);
        let file = sq.file() as i32;
        let rank = sq.rank() as i32;
        if files[file as usize] > 1 {
            mg -= 8;
            eg -= 8;
        }
        let mut adjacent_friendly = 0i32;
        for delta in -1i32..=1 {
            let other = file + delta;
            if other >= 0 && other < 8 && other != file {
                adjacent_friendly += files[other as usize];
            }
        }
        if adjacent_friendly == 0 {
            mg -= 15;
            eg -= 10;
        }
        let mut blocked = false;
        for enemy_index in 0usize..64 {
            if enemy[enemy_index] == 0 {
                continue;
            }
            let enemy_sq = Square::from_coords((enemy_index % 8) as u8, (enemy_index / 8) as u8);
            let ahead = match color {
                Color::White => enemy_sq.rank() > sq.rank(),
                Color::Black => enemy_sq.rank() < sq.rank(),
            };
            if ahead && (enemy_sq.file() as i32 - file).abs() <= 1 {
                blocked = true;
                break;
            }
        }
        if !blocked {
            let advance = match color {
                Color::White => rank,
                Color::Black => 7 - rank,
            };
            mg += 4 + advance * 5;
            eg += 8 + advance * 10;
        }
    }
    (mg, eg)
}

fn king_safety(
    board: &Board,
    king: Square,
    color: Color,
    attacks: &std::collections::HashSet<Square>,
    phase: i32,
) -> (i32, i32) {
    let file = king.file() as i32;
    let rank = king.rank() as i32;
    let shelter_rank = match color {
        Color::White => rank + 1,
        Color::Black => rank - 1,
    };
    let mut missing_shelter = 0i32;
    if shelter_rank >= 0 && shelter_rank < 8 {
        for delta in -1i32..=1 {
            let shelter_file = file + delta;
            if shelter_file < 0 || shelter_file >= 8 {
                continue;
            }
            let sq = Square::from_coords(shelter_file as u8, shelter_rank as u8);
            if board.piece_at(sq) != Some((color, PieceKind::Pawn)) {
                missing_shelter += 1;
            }
        }
    } else {
        missing_shelter = 3;
    }
    let mut attacked_neighbors = 0i32;
    for rank_delta in -1i32..=1 {
        for file_delta in -1i32..=1 {
            if rank_delta == 0 && file_delta == 0 {
                continue;
            }
            let other_file = file + file_delta;
            let other_rank = rank + rank_delta;
            if other_file < 0 || other_file >= 8 || other_rank < 0 || other_rank >= 8 {
                continue;
            }
            let sq = Square::from_coords(other_file as u8, other_rank as u8);
            if attacks.contains(&sq) {
                attacked_neighbors += 1;
            }
        }
    }
    let danger = missing_shelter * 8 + attacked_neighbors * 3;
    (-(danger * phase / 256), -(danger / 8))
}

fn rook_file_score(rooks: &[Square], own_pawns: &[i32; 64], enemy_pawns: &[i32; 64]) -> (i32, i32) {
    let own_files = file_counts(own_pawns);
    let enemy_files = file_counts(enemy_pawns);
    let mut mg = 0i32;
    let mut eg = 0i32;
    for sq in rooks {
        let file = sq.file() as usize;
        if own_files[file] == 0 {
            mg += 12;
            eg += 8;
        } else if enemy_files[file] == 0 {
            mg += 6;
            eg += 4;
        }
    }
    (mg, eg)
}

fn evaluate_white(board: &Board) -> i32 {
    let mut white_pawns = [0i32; 64];
    let mut black_pawns = [0i32; 64];
    let mut white_bishops = 0i32;
    let mut black_bishops = 0i32;
    let mut white_king = None;
    let mut black_king = None;
    let mut white_rooks = Vec::new();
    let mut black_rooks = Vec::new();
    let mut phase_material = 0i32;
    let mut mg = 0i32;
    let mut eg = 0i32;

    for index in 0usize..64 {
        let sq = Square::from_coords((index % 8) as u8, (index / 8) as u8);
        let Some((color, kind)) = board.piece_at(sq) else {
            continue;
        };
        let sign = if color == Color::White { 1 } else { -1 };
        let material = if kind == PieceKind::King {
            0
        } else {
            kind.material_value()
        };
        let (piece_mg, piece_eg) = positional_piece(kind, color, sq);
        mg += sign * (material + piece_mg);
        eg += sign * (material + piece_eg);
        match (color, kind) {
            (Color::White, PieceKind::Pawn) => white_pawns[index] += 1,
            (Color::Black, PieceKind::Pawn) => black_pawns[index] += 1,
            (Color::White, PieceKind::Bishop) => white_bishops += 1,
            (Color::Black, PieceKind::Bishop) => black_bishops += 1,
            (Color::White, PieceKind::King) => white_king = Some(sq),
            (Color::Black, PieceKind::King) => black_king = Some(sq),
            (Color::White, PieceKind::Rook) => white_rooks.push(sq),
            (Color::Black, PieceKind::Rook) => black_rooks.push(sq),
            _ => {}
        }
        if kind != PieceKind::Pawn && kind != PieceKind::King {
            phase_material += kind.material_value();
        }
    }

    // Count attacks for both colors so mobility does not depend on which
    // side happens to be to move.
    let mobility =
        board.attacked_count(Color::White) as i32 - board.attacked_count(Color::Black) as i32;
    mg += 2 * mobility;
    eg += mobility;

    if white_bishops >= 2 {
        mg += 25;
        eg += 35;
    }
    if black_bishops >= 2 {
        mg -= 25;
        eg -= 35;
    }

    let (white_pawn_mg, white_pawn_eg) = pawn_structure(&white_pawns, &black_pawns, Color::White);
    let (black_pawn_mg, black_pawn_eg) = pawn_structure(&black_pawns, &white_pawns, Color::Black);
    mg += white_pawn_mg - black_pawn_mg;
    eg += white_pawn_eg - black_pawn_eg;

    let (white_rook_mg, white_rook_eg) = rook_file_score(&white_rooks, &white_pawns, &black_pawns);
    let (black_rook_mg, black_rook_eg) = rook_file_score(&black_rooks, &black_pawns, &white_pawns);
    mg += white_rook_mg - black_rook_mg;
    eg += white_rook_eg - black_rook_eg;

    let phase = ((phase_material * 256) / 4100).clamp(0, 256);
    if let Some(king) = white_king {
        let (king_mg, king_eg) = king_safety(
            board,
            king,
            Color::White,
            &board.attacked_by(Color::Black),
            phase,
        );
        mg += king_mg;
        eg += king_eg;
    }
    if let Some(king) = black_king {
        let (king_mg, king_eg) = king_safety(
            board,
            king,
            Color::Black,
            &board.attacked_by(Color::White),
            phase,
        );
        mg -= king_mg;
        eg -= king_eg;
    }

    // A small tempo term keeps the evaluation side-to-move aware.
    if board.turn() == Color::White {
        mg += 10;
        eg += 4;
    } else {
        mg -= 10;
        eg -= 4;
    }
    (mg * phase + eg * (256 - phase)) / 256
}

fn side_eval(board: &Board) -> i32 {
    let white = evaluate_white(board);
    if board.turn() == Color::White {
        white
    } else {
        -white
    }
}

fn move_order_value(m: &Move) -> i32 {
    let capture = m.captured.map(|p| p.material_value()).unwrap_or(0);
    let promotion = m.promotion.map(|p| p.material_value()).unwrap_or(0);
    capture * 10 + promotion
}

fn order_moves(moves: &mut [Move]) {
    moves.sort_by(|a, b| {
        move_order_value(b)
            .cmp(&move_order_value(a))
            .then_with(|| a.uci.cmp(&b.uci))
    });
}

fn order_noisy(moves: &mut [(Move, Board)]) {
    moves.sort_by(|a, b| {
        move_order_value(&b.0)
            .cmp(&move_order_value(&a.0))
            .then_with(|| a.0.uci.cmp(&b.0.uci))
    });
}

fn quiescence<P: Poll>(
    board: &Board,
    ply: u32,
    qdepth: u32,
    mut alpha: i32,
    beta: i32,
    poll: &mut P,
) -> Option<SearchResult> {
    if poll.tick() {
        return None;
    }
    let moves = board.legal_moves();
    if moves.is_empty() {
        return Some(terminal_result(board, ply));
    }
    if board.is_draw() {
        return Some(SearchResult {
            score: 0,
            pv: Vec::new(),
        });
    }

    let in_check = board.is_check();
    if qdepth == 0 {
        // The depth cap is the horizon fallback, including under check.
        return Some(SearchResult {
            score: side_eval(board),
            pv: Vec::new(),
        });
    }

    // A checked side cannot stand pat: every legal evasion is searched.
    let mut best = SearchResult {
        score: if in_check { -INF } else { side_eval(board) },
        pv: Vec::new(),
    };
    if !in_check && best.score >= beta {
        return Some(best);
    }
    if !in_check && best.score > alpha {
        alpha = best.score;
    }

    // Captures, promotions and checks are the noisy moves. Under check,
    // every legal move is an evasion and must be included. The child is
    // built once and reused when the move is searched.
    let mut noisy = Vec::new();
    for m in moves {
        let mut child = board.clone();
        if child.play(&m).is_err() {
            continue;
        }
        if in_check || m.captured.is_some() || m.promotion.is_some() || child.is_check() {
            noisy.push((m, child));
        }
    }
    order_noisy(&mut noisy);
    for (m, child) in noisy {
        if poll.tick() {
            return None;
        }
        let child_result = quiescence(
            &child,
            ply.saturating_add(1),
            qdepth - 1,
            -beta,
            -alpha,
            poll,
        )?;
        let score = -child_result.score;
        let replace = score > best.score
            || (score == best.score
                && best
                    .pv
                    .first()
                    .map(|uci| m.uci.as_str() < uci.as_str())
                    .unwrap_or(false));
        if replace {
            let mut pv = Vec::with_capacity(child_result.pv.len() + 1);
            pv.push(m.uci.clone());
            pv.extend(child_result.pv);
            best = SearchResult { score, pv };
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            break;
        }
    }
    Some(best)
}

fn negamax<P: Poll>(
    board: &Board,
    depth: u32,
    ply: u32,
    mut alpha: i32,
    beta: i32,
    poll: &mut P,
) -> Option<SearchResult> {
    if depth == 0 {
        return quiescence(board, ply, MAX_QDEPTH, alpha, beta, poll);
    }
    if poll.tick() {
        return None;
    }
    let mut moves = board.legal_moves();
    if moves.is_empty() {
        return Some(terminal_result(board, ply));
    }
    if board.is_draw() {
        return Some(SearchResult {
            score: 0,
            pv: Vec::new(),
        });
    }
    order_moves(&mut moves);
    let mut best: Option<SearchResult> = None;
    for m in moves {
        if poll.tick() {
            return None;
        }
        let mut child = board.clone();
        if child.play(&m).is_err() {
            continue;
        }
        let child_result = negamax(
            &child,
            depth - 1,
            ply.saturating_add(1),
            -beta,
            -alpha,
            poll,
        )?;
        let score = -child_result.score;
        let replace = match &best {
            None => true,
            Some(previous) => {
                score > previous.score
                    || (score == previous.score
                        && previous
                            .pv
                            .first()
                            .map(|uci| m.uci.as_str() < uci.as_str())
                            .unwrap_or(false))
            }
        };
        if replace {
            let mut pv = Vec::with_capacity(child_result.pv.len() + 1);
            pv.push(m.uci.clone());
            pv.extend(child_result.pv);
            best = Some(SearchResult { score, pv });
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            break;
        }
    }
    Some(best.unwrap_or(SearchResult {
        score: 0,
        pv: Vec::new(),
    }))
}

fn root_sequential(
    board: &Board,
    moves: &[Move],
    depth: u32,
    ctx: &mut SearchContext<'_>,
) -> Option<Vec<RootResult>> {
    let mut poll = ContextPoll { ctx };
    let mut results = Vec::with_capacity(moves.len());
    for m in moves {
        if poll.tick() {
            return None;
        }
        let mut child = board.clone();
        if child.play(m).is_err() {
            return None;
        }
        // Full-window root searches make every root score independent of
        // move order and of which worker computed it.
        let child_result = negamax(&child, depth - 1, 1, -INF, INF, &mut poll)?;
        let mut pv = Vec::with_capacity(child_result.pv.len() + 1);
        pv.push(m.uci.clone());
        pv.extend(child_result.pv);
        results.push(RootResult {
            uci: m.uci.clone(),
            score: -child_result.score,
            pv,
        });
    }
    Some(results)
}

fn worker_root(
    board: &Board,
    moves: Vec<Move>,
    depth: u32,
    deadline: Instant,
    cancel: &AtomicBool,
) -> (Option<Vec<RootResult>>, u64) {
    let mut poll = WorkerPoll {
        deadline,
        cancel,
        nodes: 0,
    };
    let mut results = Vec::with_capacity(moves.len());
    for m in moves {
        if poll.tick() {
            return (None, poll.nodes);
        }
        let mut child = board.clone();
        if child.play(&m).is_err() {
            return (None, poll.nodes);
        }
        let child_result = match negamax(&child, depth - 1, 1, -INF, INF, &mut poll) {
            Some(result) => result,
            None => return (None, poll.nodes),
        };
        let mut pv = Vec::with_capacity(child_result.pv.len() + 1);
        pv.push(m.uci.clone());
        pv.extend(child_result.pv);
        results.push(RootResult {
            uci: m.uci.clone(),
            score: -child_result.score,
            pv,
        });
    }
    (Some(results), poll.nodes)
}

fn root_parallel(
    board: &Board,
    moves: &[Move],
    depth: u32,
    ctx: &mut SearchContext<'_>,
    workers: usize,
) -> Option<Vec<RootResult>> {
    let workers = workers.min(moves.len()).max(1);
    if workers == 1 {
        return root_sequential(board, moves, depth, ctx);
    }
    let mut all = Vec::with_capacity(moves.len());
    let mut total_nodes = 0u64;
    let mut aborted = false;
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            let worker_board = board.clone();
            let worker_moves: Vec<Move> = moves
                .iter()
                .skip(worker)
                .step_by(workers)
                .cloned()
                .collect();
            let deadline = ctx.deadline;
            let cancel = ctx.cancel;
            handles.push(
                scope.spawn(move || {
                    worker_root(&worker_board, worker_moves, depth, deadline, cancel)
                }),
            );
        }
        for handle in handles {
            match handle.join() {
                Ok((result, nodes)) => {
                    total_nodes = total_nodes.saturating_add(nodes);
                    match result {
                        Some(mut result) => all.append(&mut result),
                        None => aborted = true,
                    }
                }
                Err(_) => aborted = true,
            }
        }
    });
    ctx.nodes = ctx.nodes.saturating_add(total_nodes);
    if aborted || all.len() != moves.len() {
        None
    } else {
        Some(all)
    }
}

fn make_candidates(mut results: Vec<RootResult>, turn: Color, depth: u32) -> Vec<Candidate> {
    results.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.uci.cmp(&b.uci)));
    results
        .into_iter()
        .enumerate()
        .map(|(index, result)| Candidate {
            rank: (index + 1) as u32,
            score: public_score(result.score, turn),
            depth,
            move_uci: result.uci,
            pv: result.pv,
        })
        .collect()
}

fn static_output(
    board: &Board,
    moves: &[Move],
    ctx: &mut SearchContext<'_>,
) -> Option<SearchOutput> {
    let mut results = Vec::with_capacity(moves.len());
    for m in moves {
        if ctx.cancel.load(Ordering::SeqCst) {
            return None;
        }
        let mut child = board.clone();
        let score = if child.play(m).is_ok() {
            if child.is_checkmate() {
                MATE - 100
            } else if child.is_draw() {
                0
            } else {
                -side_eval(&child)
            }
        } else {
            // Legal moves returned by Board should always play. Keep the
            // ranking complete even if an adapter error occurs.
            -side_eval(board)
        };
        results.push(RootResult {
            uci: m.uci.clone(),
            score,
            pv: vec![m.uci.clone()],
        });
    }
    Some(SearchOutput {
        depth: 0,
        nodes: ctx.nodes,
        ranked: make_candidates(results, board.turn(), 0),
    })
}

fn finish_output(
    board: &Board,
    moves: &[Move],
    ctx: &mut SearchContext<'_>,
    last: Option<(u32, Vec<Candidate>)>,
) -> Option<SearchOutput> {
    match last {
        Some((depth, ranked)) => Some(SearchOutput {
            depth,
            nodes: ctx.nodes,
            ranked,
        }),
        None => static_output(board, moves, ctx),
    }
}

fn search_impl(
    board: &Board,
    req: &SearchRequest,
    ctx: &mut SearchContext<'_>,
    parallel: bool,
) -> Option<SearchOutput> {
    if ctx.cancel.load(Ordering::SeqCst) {
        return None;
    }
    let mut moves = board.legal_moves();
    if moves.is_empty() {
        return Some(SearchOutput {
            depth: 0,
            nodes: ctx.nodes,
            ranked: Vec::new(),
        });
    }
    moves.sort_by(|a, b| a.uci.cmp(&b.uci));
    if req.max_depth == 0 || Instant::now() >= ctx.deadline {
        return static_output(board, &moves, ctx);
    }

    let workers = if parallel {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(MAX_WORKERS)
            .min(moves.len())
            .max(1)
    } else {
        1
    };
    let mut last: Option<(u32, Vec<Candidate>)> = None;
    for depth in 1..=req.max_depth {
        if ctx.cancel.load(Ordering::SeqCst) {
            return None;
        }
        if Instant::now() >= ctx.deadline {
            break;
        }
        let results = if parallel {
            root_parallel(board, &moves, depth, ctx, workers)
        } else {
            root_sequential(board, &moves, depth, ctx)
        };
        let Some(results) = results else {
            if ctx.cancel.load(Ordering::SeqCst) {
                return None;
            }
            break;
        };
        if results.len() != moves.len() {
            break;
        }
        let ranked = make_candidates(results, board.turn(), depth);
        if let Some(progress) = ctx.progress.as_ref() {
            progress(depth, &ranked, ctx.nodes);
        }
        last = Some((depth, ranked));
    }
    if ctx.cancel.load(Ordering::SeqCst) {
        return None;
    }
    finish_output(board, &moves, ctx, last)
}

impl ChessEngine for Mistral5NanoEngine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        search_impl(board, req, ctx, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::time::Duration;

    fn run<E: ChessEngine>(
        engine: &mut E,
        board: &Board,
        max_depth: u32,
        time_ms: u64,
    ) -> SearchOutput {
        let cancel = AtomicBool::new(false);
        let req = SearchRequest {
            engine_id: engine.info().id,
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Match,
            multipv: 0,
            max_depth,
            time_ms,
            seed: 7,
        };
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        engine
            .search(board, &req, &mut ctx)
            .expect("engine returned None without cancellation")
    }

    fn assert_legal(board: &Board, output: &SearchOutput) {
        assert_eq!(output.ranked.len(), board.legal_moves().len());
        for candidate in &output.ranked {
            assert_eq!(
                candidate.pv.first().map(String::as_str),
                Some(candidate.move_uci.as_str())
            );
            let mut position = board.clone();
            for uci in &candidate.pv {
                let m = position
                    .legal_moves()
                    .into_iter()
                    .find(|m| m.uci == *uci)
                    .unwrap_or_else(|| panic!("illegal PV move {uci}"));
                position.play(&m).expect("legal PV move failed");
            }
        }
        for m in board.legal_moves() {
            assert!(output.ranked.iter().any(|c| c.move_uci == m.uci));
        }
    }

    fn assert_best(board: &Board, output: &SearchOutput, uci: &str) {
        assert_eq!(
            output.ranked.first().map(|c| c.move_uci.as_str()),
            Some(uci)
        );
        assert_legal(board, output);
    }

    #[test]
    fn conformance_positions() {
        let cases = [
            ("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1", "e1e8"),
            ("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", "d1d5"),
            ("8/P7/8/8/8/8/k6K/8 w - - 0 1", "a7a8q"),
            ("3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1", "d8d4"),
            ("4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1", "e8e1"),
        ];
        for (fen, best) in cases {
            let board = Board::from_fen(fen).expect("valid conformance FEN");
            let output = run(&mut create(), &board, 2, 500);
            assert_best(&board, &output, best);
        }
        let stalemate =
            Board::from_fen("k7/8/1Q6/8/8/8/8/K7 b - - 0 1").expect("valid stalemate FEN");
        let output = run(&mut create(), &stalemate, 2, 500);
        assert!(output.ranked.is_empty());
        assert_eq!(output.depth, 0);
    }

    #[test]
    fn mate_scores_have_white_perspective() {
        let white = Board::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").expect("valid mate FEN");
        let output = run(&mut create(), &white, 1, 500);
        match &output.ranked[0].score {
            Score::Mate(n) => assert_eq!(*n, 1),
            _ => panic!("expected White Mate(1)"),
        }
        let black = Board::from_fen("4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1").expect("valid mate FEN");
        let output = run(&mut create(), &black, 1, 500);
        match &output.ranked[0].score {
            Score::Mate(n) => assert_eq!(*n, -1),
            _ => panic!("expected Black Mate(-1)"),
        }
    }

    #[test]
    fn turn_only_change_has_only_tempo_difference() {
        let white = Board::startpos();
        let black = Board::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1")
            .expect("valid turn-flipped FEN");
        // Startpos is full middlegame phase: tempo contributes +10/-10.
        assert_eq!(evaluate_white(&white) - evaluate_white(&black), 20);
    }

    #[test]
    fn tiny_budgets_return_complete_rankings() {
        let board = Board::startpos();
        let output = run(&mut create(), &board, 4, 50);
        assert!(output.depth >= 1);
        assert_legal(&board, &output);
        let start = Instant::now();
        let output = run(&mut create(), &board, 4, 1);
        assert!(start.elapsed() <= Duration::from_secs(2));
        assert_legal(&board, &output);
    }

    struct NoAbort;

    impl Poll for NoAbort {
        fn tick(&mut self) -> bool {
            false
        }
    }

    #[test]
    fn quiescence_resolves_checks_and_honors_cap() {
        let checked = Board::from_fen("r7/8/8/8/8/2k5/8/K7 w - - 0 1").expect("valid checked FEN");
        assert!(checked.is_check());
        let evasions = checked.legal_moves();
        assert_eq!(evasions.len(), 1);
        assert_eq!(evasions[0].uci, "a1b1");

        let mut poll = NoAbort;
        let result = quiescence(&checked, 0, MAX_QDEPTH, -INF, INF, &mut poll)
            .expect("checked quiescence completed");
        assert_eq!(result.pv.first().map(String::as_str), Some("a1b1"));
        assert!(result.score > -INF);

        let capped =
            quiescence(&checked, 0, 0, -INF, INF, &mut poll).expect("capped quiescence completed");
        assert_eq!(capped.score, side_eval(&checked));
        assert!(capped.pv.is_empty());

        let mate = Board::from_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1").expect("valid mate FEN");
        assert!(mate.is_checkmate());
        let result = quiescence(&mate, 0, MAX_QDEPTH, -INF, INF, &mut poll)
            .expect("mate quiescence completed");
        assert_eq!(result.score, checkmate_value(0));
        assert!(result.pv.is_empty());
    }

    #[test]
    fn sequential_and_parallel_rankings_agree() {
        let board = Board::startpos();
        let cancel = AtomicBool::new(false);
        let req = SearchRequest {
            engine_id: "mistral5nano",
            fen: board.to_fen(),
            request_id: 2,
            purpose: SearchPurpose::Match,
            multipv: 0,
            max_depth: 2,
            time_ms: 1000,
            seed: 7,
        };
        let mut sequential_ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(1000),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let sequential =
            search_impl(&board, &req, &mut sequential_ctx, false).expect("sequential search");
        let mut parallel_ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(1000),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        let parallel = search_impl(&board, &req, &mut parallel_ctx, true).expect("parallel search");
        assert_eq!(sequential.depth, parallel.depth);
        assert_eq!(sequential.ranked.len(), parallel.ranked.len());
        for (a, b) in sequential.ranked.iter().zip(parallel.ranked.iter()) {
            assert_eq!(a.move_uci, b.move_uci);
            assert_eq!(a.pv, b.pv);
            match (&a.score, &b.score) {
                (Score::Cp(x), Score::Cp(y)) => assert_eq!(x, y),
                (Score::Mate(x), Score::Mate(y)) => assert_eq!(x, y),
                _ => panic!("score variant mismatch"),
            }
        }
    }
}
