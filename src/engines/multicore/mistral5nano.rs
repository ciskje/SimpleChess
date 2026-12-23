use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    to_white_score, Candidate, ChessEngine, EngineInfo, SearchContext, SearchOutput, SearchRequest,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

const MATE: i32 = 100_000;
const INF: i32 = 1_000_000;
const MAX_QPLY: u32 = 8;
// Resource guard for malformed caller requests; normal UI depths are small.
const MAX_SEARCH_DEPTH: u32 = 64;
const MAX_WORKERS: usize = 8;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "mistral5nano",
        name: "Mistral 5 Nano",
        author: "Mistral 5 Nano",
        version: "0.1.1",
        description_key: "engine.mistral5nano.desc",
        multicore: true,
    }
}

pub struct Mistral5NanoEngine;

pub fn create() -> Mistral5NanoEngine {
    Mistral5NanoEngine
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
        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut root_moves = board.legal_moves();
        if root_moves.is_empty() {
            ctx.nodes = 0;
            return Some(SearchOutput {
                depth: 0,
                nodes: 0,
                ranked: Vec::new(),
            });
        }

        if root_moves.len() == 1 {
            // A lone legal move needs no tree search. A static result also
            // preserves an immediate mate or draw score.
            let root_move = root_moves[0].clone();
            let result = match static_move_result(board, &root_move) {
                Some(result) => result,
                None => return None,
            };
            let ranked = make_candidates(
                std::slice::from_ref(&root_move),
                vec![result],
                0,
                board.turn(),
            );
            ctx.nodes = 0;
            return Some(SearchOutput {
                depth: 0,
                nodes: 0,
                ranked,
            });
        }

        // The seed is intentionally unused: all ordering and tie-breaking is
        // deterministic. The deadline is the sole time-based abort source.
        let control = Control::new(ctx.deadline, ctx.cancel);
        let root_turn = board.turn();
        let max_depth = req.max_depth.min(MAX_SEARCH_DEPTH);
        let workers = worker_count(root_moves.len());
        root_moves.sort_by(|a, b| a.uci.cmp(&b.uci));

        if max_depth == 0 {
            let results = match static_root_search(board, &root_moves) {
                Some(results) => results,
                None => {
                    ctx.nodes = control.nodes.load(Ordering::Relaxed);
                    return None;
                }
            };
            ctx.nodes = control.nodes.load(Ordering::Relaxed);
            if ctx.cancel.load(Ordering::Relaxed) {
                return None;
            }
            let ranked = make_candidates(&root_moves, results, 0, root_turn);
            return Some(SearchOutput {
                depth: 0,
                nodes: ctx.nodes,
                ranked,
            });
        }

        let mut last_completed: Option<(u32, Vec<Candidate>)> = None;
        for depth in 1..=max_depth {
            if control.aborted() {
                break;
            }
            match root_iteration(board, &root_moves, depth, &control, workers) {
                Ok(results) => {
                    let ranked = make_candidates(&root_moves, results, depth, root_turn);
                    ctx.nodes = control.nodes.load(Ordering::Relaxed);
                    if let Some(progress) = ctx.progress {
                        progress(depth, &ranked, ctx.nodes);
                    }
                    last_completed = Some((depth, ranked));
                }
                Err(()) => break,
            }
        }

        ctx.nodes = control.nodes.load(Ordering::Relaxed);
        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }
        match last_completed {
            Some((depth, ranked)) => Some(SearchOutput {
                depth,
                nodes: ctx.nodes,
                ranked,
            }),
            None => {
                let results = static_root_search(board, &root_moves)?;
                let ranked = make_candidates(&root_moves, results, 0, root_turn);
                Some(SearchOutput {
                    depth: 0,
                    nodes: ctx.nodes,
                    ranked,
                })
            }
        }
    }
}

struct Control<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    nodes: AtomicU64,
}

impl<'a> Control<'a> {
    fn new(deadline: Instant, cancel: &'a AtomicBool) -> Self {
        Self {
            deadline,
            cancel,
            nodes: AtomicU64::new(0),
        }
    }

    fn aborted(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || Instant::now() >= self.deadline
    }

    fn tick(&self) -> bool {
        self.nodes.fetch_add(1, Ordering::Relaxed);
        self.aborted()
    }
}

struct SearchResult {
    // Side-to-move perspective; mate is encoded as MATE - distance_in_plies.
    score: i32,
    // The line after the move which produced this result.
    pv: Vec<String>,
}

fn worker_count(root_len: usize) -> usize {
    let available = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    available.min(root_len).min(MAX_WORKERS).max(1)
}

fn root_iteration(
    board: &Board,
    root_moves: &[Move],
    depth: u32,
    control: &Control<'_>,
    workers: usize,
) -> Result<Vec<SearchResult>, ()> {
    let workers = workers.max(1).min(root_moves.len());
    if workers == 1 {
        let mut indexed = root_chunk(board, root_moves, depth, control, 0, 1)?;
        indexed.sort_by_key(|(index, _)| *index);
        return Ok(indexed.into_iter().map(|(_, result)| result).collect());
    }

    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            handles.push(
                scope.spawn(move || root_chunk(board, root_moves, depth, control, worker, workers)),
            );
        }

        let mut chunks = Vec::with_capacity(workers);
        let mut failed = false;
        for handle in handles {
            match handle.join() {
                Ok(Ok(chunk)) => chunks.push(chunk),
                Ok(Err(())) | Err(_) => failed = true,
            }
        }
        if failed {
            return Err(());
        }

        let mut indexed: Vec<(usize, SearchResult)> = chunks.into_iter().flatten().collect();
        indexed.sort_by_key(|(index, _)| *index);
        Ok(indexed.into_iter().map(|(_, result)| result).collect())
    })
}

fn root_chunk(
    board: &Board,
    root_moves: &[Move],
    depth: u32,
    control: &Control<'_>,
    worker: usize,
    stride: usize,
) -> Result<Vec<(usize, SearchResult)>, ()> {
    let mut output = Vec::new();
    let mut index = worker;
    while index < root_moves.len() {
        if control.aborted() {
            return Err(());
        }
        let root_move = &root_moves[index];
        let mut child = board.clone();
        if child.play(root_move).is_err() {
            return Err(());
        }
        let child_result = match negamax(&child, depth - 1, 1, -INF, INF, control) {
            Some(result) => result,
            None => return Err(()),
        };
        output.push((
            index,
            SearchResult {
                score: -child_result.score,
                pv: child_result.pv,
            },
        ));
        index += stride;
    }
    Ok(output)
}

fn static_move_result(board: &Board, root_move: &Move) -> Option<SearchResult> {
    let mut child = board.clone();
    if child.play(root_move).is_err() {
        return None;
    }
    let child_moves = child.legal_moves();
    let child_score = if child_moves.is_empty() {
        if child.is_check() {
            -MATE + 1
        } else {
            0
        }
    } else if child.is_draw() {
        0
    } else {
        evaluate_side(&child)
    };
    Some(SearchResult {
        score: -child_score,
        pv: Vec::new(),
    })
}

fn static_root_search(
    board: &Board,
    root_moves: &[Move],
) -> Option<Vec<SearchResult>> {
    let mut output = Vec::with_capacity(root_moves.len());
    for root_move in root_moves {
        output.push(static_move_result(board, root_move)?);
    }
    Some(output)
}

fn make_candidates(
    root_moves: &[Move],
    results: Vec<SearchResult>,
    depth: u32,
    root_turn: Color,
) -> Vec<Candidate> {
    let mut rows: Vec<(String, SearchResult)> = root_moves
        .iter()
        .map(|m| m.uci.clone())
        .zip(results)
        .collect();
    rows.sort_by(|a, b| b.1.score.cmp(&a.1.score).then_with(|| a.0.cmp(&b.0)));

    rows.into_iter()
        .enumerate()
        .map(|(index, (uci, result))| {
            let SearchResult { score, pv: tail } = result;
            let mut pv = Vec::with_capacity(tail.len() + 1);
            pv.push(uci.clone());
            pv.extend(tail);
            Candidate {
                rank: index as u32 + 1,
                score: to_white_score(score, root_turn),
                depth,
                move_uci: uci,
                pv,
            }
        })
        .collect()
}

fn negamax(
    board: &Board,
    depth: u32,
    ply: u32,
    mut alpha: i32,
    beta: i32,
    control: &Control<'_>,
) -> Option<SearchResult> {
    if depth == 0 {
        return qsearch(board, ply, 0, alpha, beta, control);
    }
    if control.tick() {
        return None;
    }

    let moves = board.legal_moves();
    if moves.is_empty() {
        return Some(terminal_result(board, ply));
    }
    // The board adapter does not expose repetition history, so only its
    // terminal draw rules are considered here.
    if board.is_draw() {
        return Some(draw_result());
    }

    let ordered = order_moves(board, moves);
    let mut best: Option<SearchResult> = None;
    for m in ordered {
        if control.aborted() {
            return None;
        }
        let mut child = board.clone();
        if child.play(&m).is_err() {
            return None;
        }
        let child_result = negamax(&child, depth - 1, ply + 1, -beta, -alpha, control)?;
        let score = -child_result.score;
        let replace = match best.as_ref() {
            None => true,
            Some(previous) => {
                score > previous.score
                    || (score == previous.score
                        && previous
                            .pv
                            .first()
                            .map(|first| m.uci.as_str() < first.as_str())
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
    best
}

fn qsearch(
    board: &Board,
    ply: u32,
    qply: u32,
    mut alpha: i32,
    beta: i32,
    control: &Control<'_>,
) -> Option<SearchResult> {
    if control.tick() {
        return None;
    }

    let moves = board.legal_moves();
    if moves.is_empty() {
        return Some(terminal_result(board, ply));
    }
    if board.is_draw() {
        return Some(draw_result());
    }

    let in_check = board.is_check();
    let stand_score = evaluate_side(board);
    let mut best: Option<SearchResult> = None;
    if !in_check {
        best = Some(SearchResult {
            score: stand_score,
            pv: Vec::new(),
        });
        if stand_score >= beta {
            return best;
        }
        if stand_score > alpha {
            alpha = stand_score;
        }
        if qply >= MAX_QPLY {
            return best;
        }
    } else if qply >= MAX_QPLY {
        // At the selective-search cap a static value is only a heuristic;
        // terminal positions were already handled above.
        return Some(SearchResult {
            score: stand_score,
            pv: Vec::new(),
        });
    }

    let mut ordered = order_moves(board, moves);
    if !in_check {
        ordered.retain(|m| m.captured.is_some() || m.promotion.is_some());
    }

    for m in ordered {
        if control.aborted() {
            return None;
        }
        let mut child = board.clone();
        if child.play(&m).is_err() {
            return None;
        }
        let child_result = qsearch(&child, ply + 1, qply + 1, -beta, -alpha, control)?;
        let score = -child_result.score;
        let replace = match best.as_ref() {
            None => true,
            Some(previous) => {
                score > previous.score
                    || (score == previous.score
                        && !previous.pv.is_empty()
                        && m.uci < previous.pv[0])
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
    best
}

fn terminal_result(board: &Board, ply: u32) -> SearchResult {
    let score = if board.is_check() {
        -MATE + ply as i32
    } else {
        0
    };
    SearchResult {
        score,
        pv: Vec::new(),
    }
}

fn draw_result() -> SearchResult {
    SearchResult {
        score: 0,
        pv: Vec::new(),
    }
}

fn order_moves(board: &Board, mut moves: Vec<Move>) -> Vec<Move> {
    moves.sort_by(|a, b| {
        move_order_score(board, b)
            .cmp(&move_order_score(board, a))
            .then_with(|| a.uci.cmp(&b.uci))
    });
    moves
}

fn move_order_score(board: &Board, m: &Move) -> i32 {
    let attacker = board
        .piece_at(m.from)
        .map(|(_, kind)| kind.material_value())
        .unwrap_or(0);
    let victim = m.captured.map(|kind| kind.material_value()).unwrap_or(0);
    let promotion = m.promotion.map(|kind| kind.material_value()).unwrap_or(0);
    victim * 10 - attacker / 10 + promotion * 2
}

fn evaluate_side(board: &Board) -> i32 {
    let white = evaluate_white(board);
    if board.turn() == Color::White {
        white
    } else {
        -white
    }
}

fn color_index(color: Color) -> usize {
    match color {
        Color::White => 0,
        Color::Black => 1,
    }
}

fn square_index(sq: Square) -> usize {
    (sq.rank() * 8 + sq.file()) as usize
}

fn evaluate_white(board: &Board) -> i32 {
    let pieces: Vec<_> = board.pieces_iter().collect();
    let mut mg = 0i32;
    let mut eg = 0i32;
    let mut pawn_files = [[0u8; 8]; 2];
    let mut bishops = [0u8; 2];
    let mut phase = 0i32;

    for (sq, color, kind) in pieces.iter().copied() {
        let sign = if color == Color::White { 1 } else { -1 };
        let material = kind.material_value();
        mg += sign * material;
        eg += sign * material;

        let (piece_mg, piece_eg) = pst_value(kind, sq, color);
        mg += sign * piece_mg;
        eg += sign * piece_eg;

        let ci = color_index(color);
        if kind == PieceKind::Pawn {
            pawn_files[ci][sq.file() as usize] += 1;
        }
        if kind == PieceKind::Bishop {
            bishops[ci] += 1;
        }
        match kind {
            PieceKind::Knight | PieceKind::Bishop => phase += 1,
            PieceKind::Rook => phase += 2,
            PieceKind::Queen => phase += 4,
            _ => {}
        }
    }
    phase = phase.min(24);

    // Attack mobility is a cheap positional proxy which does not generate
    // legal moves for every piece at every leaf.
    let white_attacks = board.attacked_by(Color::White);
    let black_attacks = board.attacked_by(Color::Black);
    let attack_difference = white_attacks.len() as i32 - black_attacks.len() as i32;
    mg += attack_difference * 2;
    eg += attack_difference;

    // Pawn structure: doubled, isolated and passed pawns.
    const PASSED_MG: [i32; 8] = [0, 0, 8, 16, 28, 45, 70, 100];
    const PASSED_EG: [i32; 8] = [0, 0, 15, 30, 55, 90, 140, 220];
    for (sq, color, kind) in pieces.iter().copied() {
        if kind != PieceKind::Pawn {
            continue;
        }
        let ci = color_index(color);
        let file = sq.file();
        let rank = sq.rank();
        let relative_rank = if color == Color::White {
            rank
        } else {
            7 - rank
        };
        let mut adjacent_friendly = 0;
        if file > 0 && pawn_files[ci][(file - 1) as usize] > 0 {
            adjacent_friendly += 1;
        }
        if file < 7 && pawn_files[ci][(file + 1) as usize] > 0 {
            adjacent_friendly += 1;
        }
        if pawn_files[ci][file as usize] > 1 {
            mg -= 10;
            eg -= 16;
        }
        if adjacent_friendly == 0 {
            mg -= 14;
            eg -= 18;
        } else {
            mg += 3;
            eg += 4;
        }

        let mut passed = true;
        for (enemy_sq, enemy_color, enemy_kind) in pieces.iter().copied() {
            if enemy_kind != PieceKind::Pawn || enemy_color == color {
                continue;
            }
            let enemy_file = enemy_sq.file();
            let enemy_rank = enemy_sq.rank();
            let ahead = if color == Color::White {
                enemy_rank > rank
            } else {
                enemy_rank < rank
            };
            if enemy_file.abs_diff(file) <= 1 && ahead {
                passed = false;
                break;
            }
        }
        if passed {
            mg += PASSED_MG[relative_rank as usize];
            eg += PASSED_EG[relative_rank as usize];
        }
    }

    // Rooks benefit from open and semi-open files.
    for (sq, color, kind) in pieces.iter().copied() {
        if kind != PieceKind::Rook {
            continue;
        }
        let ci = color_index(color);
        let file = sq.file() as usize;
        if pawn_files[ci][file] == 0 {
            mg += 8;
            eg += 12;
            if pawn_files[1 - ci][file] == 0 {
                mg += 10;
                eg += 18;
            }
        }
    }

    for color in [Color::White, Color::Black] {
        let ci = color_index(color);
        let sign = if color == Color::White { 1 } else { -1 };
        if bishops[ci] >= 2 {
            mg += sign * 25;
            eg += sign * 45;
        }
    }

    // King shelter and attacks around the king are middlegame terms; the
    // endgame king table instead rewards centralization.
    for color in [Color::White, Color::Black] {
        let Some(king) = board.king_square(color) else {
            continue;
        };
        let sign = if color == Color::White { 1 } else { -1 };
        let enemy_attacks = if color == Color::White {
            &black_attacks
        } else {
            &white_attacks
        };
        let mut shelter = 0i32;
        for file_delta in -1i8..=1 {
            for rank_delta in 1..=2i8 {
                let file = king.file() as i8 + file_delta;
                let rank = if color == Color::White {
                    king.rank() as i8 + rank_delta
                } else {
                    king.rank() as i8 - rank_delta
                };
                if (0..8).contains(&file) && (0..8).contains(&rank) {
                    let sq = Square::from_coords(file as u8, rank as u8);
                    if board.piece_at(sq) == Some((color, PieceKind::Pawn)) {
                        shelter += 1;
                    }
                }
            }
        }
        mg += sign * shelter * 3;

        let mut attacked_neighbors = 0i32;
        for file_delta in -1i8..=1 {
            for rank_delta in -1i8..=1 {
                if file_delta == 0 && rank_delta == 0 {
                    continue;
                }
                let file = king.file() as i8 + file_delta;
                let rank = king.rank() as i8 + rank_delta;
                if (0..8).contains(&file) && (0..8).contains(&rank) {
                    let sq = Square::from_coords(file as u8, rank as u8);
                    if enemy_attacks.contains(&sq) {
                        attacked_neighbors += 1;
                    }
                }
            }
        }
        mg -= sign * attacked_neighbors * 3;
        eg -= sign * attacked_neighbors;
    }

    let mut score = (mg * phase + eg * (24 - phase)) / 24;
    // A small tempo term makes the side to move prefer active play without
    // changing the White-perspective convention of the public output.
    if board.turn() == Color::White {
        score += 8;
    } else {
        score -= 8;
    }
    score
}

fn pst_value(kind: PieceKind, sq: Square, color: Color) -> (i32, i32) {
    let index = if color == Color::White {
        square_index(sq)
    } else {
        square_index(Square::from_coords(sq.file(), 7 - sq.rank()))
    };
    let (mg, eg) = match kind {
        PieceKind::Pawn => (PAWN_MG, PAWN_EG),
        PieceKind::Knight => (KNIGHT_PST, KNIGHT_PST),
        PieceKind::Bishop => (BISHOP_PST, BISHOP_PST),
        PieceKind::Rook => (ROOK_MG, ROOK_EG),
        PieceKind::Queen => (QUEEN_PST, QUEEN_PST),
        PieceKind::King => (KING_MG, KING_EG),
    };
    (mg[index], eg[index])
}

// Tables are written from White's point of view, rank 1 first. Black uses
// the rank-mirrored square, so both colors share the same tables.
const PAWN_MG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, // rank 1
    0, 0, 0, 0, 0, 0, 0, 0, // rank 2
    4, 4, 4, 4, 4, 4, 4, 4, // rank 3
    8, 8, 12, 16, 16, 12, 8, 8, // rank 4
    12, 12, 20, 24, 24, 20, 12, 12, // rank 5
    16, 16, 24, 32, 32, 24, 16, 16, // rank 6
    24, 24, 36, 48, 48, 36, 24, 24, // rank 7
    0, 0, 0, 0, 0, 0, 0, 0, // rank 8
];
const PAWN_EG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, // rank 1
    0, 0, 0, 0, 0, 0, 0, 0, // rank 2
    8, 8, 8, 8, 8, 8, 8, 8, // rank 3
    16, 16, 16, 16, 16, 16, 16, 16, // rank 4
    28, 28, 28, 28, 28, 28, 28, 28, // rank 5
    45, 45, 45, 45, 45, 45, 45, 45, // rank 6
    70, 70, 70, 70, 70, 70, 70, 70, // rank 7
    0, 0, 0, 0, 0, 0, 0, 0, // rank 8
];
const KNIGHT_PST: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50, // rank 1
    -40, -20, 0, 0, 0, 0, -20, -40, // rank 2
    -30, 0, 10, 15, 15, 10, 0, -30, // rank 3
    -30, 5, 15, 20, 20, 15, 5, -30, // rank 4
    -30, 5, 15, 20, 20, 15, 5, -30, // rank 5
    -30, 0, 10, 15, 15, 10, 0, -30, // rank 6
    -40, -20, 0, 5, 5, 0, -20, -40, // rank 7
    -50, -40, -30, -30, -30, -30, -40, -50, // rank 8
];
const BISHOP_PST: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20, // rank 1
    -10, 0, 0, 0, 0, 0, 0, -10, // rank 2
    -10, 0, 5, 10, 10, 5, 0, -10, // rank 3
    -10, 5, 5, 10, 10, 5, 5, -10, // rank 4
    -10, 5, 5, 10, 10, 5, 5, -10, // rank 5
    -10, 0, 5, 10, 10, 5, 0, -10, // rank 6
    -10, 0, 0, 0, 0, 0, 0, -10, // rank 7
    -20, -10, -10, -10, -10, -10, -10, -20, // rank 8
];
const ROOK_MG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, // rank 1
    4, 4, 4, 4, 4, 4, 4, 4, // rank 2
    4, 4, 4, 4, 4, 4, 4, 4, // rank 3
    8, 8, 8, 8, 8, 8, 8, 8, // rank 4
    8, 8, 8, 8, 8, 8, 8, 8, // rank 5
    12, 12, 12, 12, 12, 12, 12, 12, // rank 6
    16, 16, 16, 16, 16, 16, 16, 16, // rank 7
    16, 16, 16, 16, 16, 16, 16, 16, // rank 8
];
const ROOK_EG: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, // rank 1
    6, 6, 6, 6, 6, 6, 6, 6, // rank 2
    6, 6, 6, 6, 6, 6, 6, 6, // rank 3
    10, 10, 10, 10, 10, 10, 10, 10, // rank 4
    10, 10, 10, 10, 10, 10, 10, 10, // rank 5
    14, 14, 14, 14, 14, 14, 14, 14, // rank 6
    18, 18, 18, 18, 18, 18, 18, 18, // rank 7
    18, 18, 18, 18, 18, 18, 18, 18, // rank 8
];
const QUEEN_PST: [i32; 64] = [
    -10, -10, -10, -10, -10, -10, -10, -10, // rank 1
    -5, -5, -5, -5, -5, -5, -5, -5, // rank 2
    0, 0, 5, 5, 5, 5, 0, 0, // rank 3
    0, 0, 5, 10, 10, 5, 0, 0, // rank 4
    0, 0, 5, 10, 10, 5, 0, 0, // rank 5
    0, 0, 5, 5, 5, 5, 0, 0, // rank 6
    -5, -5, -5, -5, -5, -5, -5, -5, // rank 7
    -10, -10, -10, -10, -10, -10, -10, -10, // rank 8
];
const KING_MG: [i32; 64] = [
    20, 30, 10, 0, 0, 10, 30, 20, // rank 1
    20, 20, 0, 0, 0, 0, 20, 20, // rank 2
    -10, -10, -20, -20, -20, -20, -10, -10, // rank 3
    -20, -20, -30, -30, -30, -30, -20, -20, // rank 4
    -20, -20, -30, -30, -30, -30, -20, -20, // rank 5
    -20, -20, -30, -30, -30, -30, -20, -20, // rank 6
    -20, -20, -30, -30, -30, -30, -20, -20, // rank 7
    -30, -30, -30, -30, -30, -30, -30, -30, // rank 8
];
const KING_EG: [i32; 64] = [
    -20, -10, 0, 0, 0, 0, -10, -20, // rank 1
    -10, 0, 10, 10, 10, 10, 0, -10, // rank 2
    0, 10, 20, 20, 20, 20, 10, 0, // rank 3
    0, 10, 20, 30, 30, 20, 10, 0, // rank 4
    0, 10, 20, 30, 30, 20, 10, 0, // rank 5
    0, 10, 20, 20, 20, 20, 10, 0, // rank 6
    -10, 0, 10, 10, 10, 10, 0, -10, // rank 7
    -20, -10, 0, 0, 0, 0, -10, -20, // rank 8
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Score, SearchPurpose};
    use std::time::Duration;

    fn run(fen: &str, max_depth: u32, time_ms: u64) -> Option<SearchOutput> {
        let board = Board::from_fen(fen).expect("valid test FEN");
        let request = SearchRequest {
            engine_id: "mistral5nano",
            fen: board.to_fen(),
            request_id: 0,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 0,
        };
        let cancel = AtomicBool::new(false);
        let mut ctx = SearchContext {
            deadline: Instant::now() + Duration::from_millis(time_ms),
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        create().search(&board, &request, &mut ctx)
    }

    fn assert_legal_pvs(fen: &str, output: &SearchOutput) {
        let original = Board::from_fen(fen).expect("valid test FEN");
        let mut expected: Vec<String> = original.legal_moves().into_iter().map(|m| m.uci).collect();
        let mut actual: Vec<String> = output
            .ranked
            .iter()
            .map(|candidate| candidate.move_uci.clone())
            .collect();
        expected.sort();
        actual.sort();
        assert_eq!(
            actual, expected,
            "ranking must contain every legal move once"
        );

        for (index, candidate) in output.ranked.iter().enumerate() {
            assert_eq!(candidate.rank, index as u32 + 1);
            assert!(!candidate.pv.is_empty());
            assert_eq!(candidate.pv[0].as_str(), candidate.move_uci.as_str());
            let mut replay = original.clone();
            for uci in &candidate.pv {
                replay
                    .play_uci(uci)
                    .unwrap_or_else(|error| panic!("illegal PV {uci}: {error}"));
            }
        }
    }

    #[test]
    fn finds_white_mate_in_one() {
        let fen = "6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1";
        let output = run(fen, 1, 1000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "e1e8");
        match &output.ranked[0].score {
            Score::Mate(n) => assert_eq!(*n, 1),
            _ => panic!("expected mate score"),
        }
        assert_legal_pvs(fen, &output);
    }

    #[test]
    fn captures_free_white_queen() {
        let fen = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1";
        let output = run(fen, 1, 1000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "d1d5");
        assert_legal_pvs(fen, &output);
    }

    #[test]
    fn promotes_to_queen() {
        let fen = "8/P7/8/8/8/8/k6K/8 w - - 0 1";
        let output = run(fen, 1, 1000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "a7a8q");
        assert_legal_pvs(fen, &output);
    }

    #[test]
    fn captures_free_black_queen() {
        let fen = "3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1";
        let output = run(fen, 1, 1000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "d8d4");
        match &output.ranked[0].score {
            Score::Cp(cp) => assert!(*cp < 0),
            Score::Mate(n) => assert!(*n < 0),
        }
        assert_legal_pvs(fen, &output);
    }

    #[test]
    fn finds_black_mate_in_one() {
        let fen = "4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1";
        let output = run(fen, 1, 1000).expect("search result");
        assert_eq!(output.ranked[0].move_uci, "e8e1");
        match &output.ranked[0].score {
            Score::Mate(n) => assert_eq!(*n, -1),
            _ => panic!("expected mate score"),
        }
        assert_legal_pvs(fen, &output);
    }

    #[test]
    fn returns_empty_ranking_for_stalemate() {
        let output = run("k7/8/1Q6/8/8/8/8/K7 b - - 0 1", 3, 1000).expect("terminal search result");
        assert_eq!(output.depth, 0);
        assert!(output.ranked.is_empty());
    }

    #[test]
    fn root_results_are_independent_of_worker_count() {
        let board = Board::startpos();
        let mut moves = board.legal_moves();
        moves.sort_by(|a, b| a.uci.cmp(&b.uci));
        let cancel = AtomicBool::new(false);
        let single_control = Control::new(Instant::now() + Duration::from_secs(30), &cancel);
        let single =
            root_iteration(&board, &moves, 2, &single_control, 1).expect("single-worker iteration");
        let multi_control = Control::new(Instant::now() + Duration::from_secs(30), &cancel);
        let multi =
            root_iteration(&board, &moves, 2, &multi_control, 4).expect("multi-worker iteration");
        assert_eq!(single.len(), multi.len());
        for (single, multi) in single.iter().zip(multi.iter()) {
            assert_eq!(single.score, multi.score);
            assert_eq!(single.pv, multi.pv);
        }
    }

    #[test]
    fn start_position_completes_depth_one_within_fifty_ms() {
        let output = run(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            4,
            50,
        )
        .expect("depth one should complete");
        assert!(output.depth >= 1);
        assert_legal_pvs(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            &output,
        );
    }

    #[test]
    fn one_ms_budget_returns_promptly() {
        let start = Instant::now();
        let _ = run(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            4,
            1,
        );
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
