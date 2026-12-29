use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    to_white_score, Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput,
    SearchRequest,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

const MATE: i32 = 100_000;
const INF: i32 = 1_000_000;
const MAX_QDEPTH: u32 = 6;
const MAX_WORKERS: usize = 8;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "mistral5nanopyroclast",
        name: "Mistral 5 Nano Pyroclast",
        author: "Mistral 5 Nano Pyroclast",
        version: "0.3.0",
        description_key: "engine.mistral5nanopyroclast.desc",
        multicore: true,
    }
}

pub struct Mistral5NanoPyroclastEngine;

pub fn create() -> Mistral5NanoPyroclastEngine {
    Mistral5NanoPyroclastEngine
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Abort {
    Cancel,
    Deadline,
}

struct SearchControl<'a> {
    deadline: Instant,
    cancel: &'a AtomicBool,
    nodes: AtomicU64,
}

impl SearchControl<'_> {
    fn tick(&self) -> Result<(), Abort> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Abort::Cancel);
        }
        self.nodes.fetch_add(1, Ordering::Relaxed);
        if Instant::now() >= self.deadline {
            Err(Abort::Deadline)
        } else {
            Ok(())
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

#[derive(Clone)]
struct RootResult {
    move_uci: String,
    score: i32,
    pv: Vec<String>,
}

impl ChessEngine for Mistral5NanoPyroclastEngine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        run_search(board, req, ctx, std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(MAX_WORKERS))
    }
}

fn run_search(
    board: &Board,
    req: &SearchRequest,
    ctx: &mut SearchContext<'_>,
    workers: usize,
) -> Option<SearchOutput> {
    let control = SearchControl {
        deadline: ctx.deadline,
        cancel: ctx.cancel,
        nodes: AtomicU64::new(ctx.nodes),
    };
    if control.cancelled() {
        return None;
    }

    let mut moves = board.legal_moves();
    if moves.is_empty() {
        ctx.nodes = control.nodes.load(Ordering::Relaxed);
        return Some(SearchOutput {
            depth: 0,
            nodes: ctx.nodes,
            ranked: Vec::new(),
        });
    }
    moves.sort_by(|a, b| a.uci.cmp(&b.uci));
    let workers = workers.min(moves.len()).max(1);

    // A forced move needs no iterative search. Its static result still
    // recognizes an immediate mate and uses the same score conversion.
    if moves.len() == 1 || req.max_depth == 0 {
        if control.cancelled() {
            return None;
        }
        let results = static_roots(board, &moves);
        if control.cancelled() {
            return None;
        }
        ctx.nodes = control.nodes.load(Ordering::Relaxed);
        return Some(make_output(board, results, 0, ctx.nodes));
    }

    match control.tick() {
        Ok(()) => {}
        Err(Abort::Cancel) => return None,
        Err(Abort::Deadline) => {
            if control.cancelled() {
                return None;
            }
            let results = static_roots(board, &moves);
            if control.cancelled() {
                return None;
            }
            ctx.nodes = control.nodes.load(Ordering::Relaxed);
            return Some(make_output(board, results, 0, ctx.nodes));
        }
    }

    let mut last_completed: Option<Vec<RootResult>> = None;
    let mut completed_depth = 0;
    for depth in 1..=req.max_depth {
        if control.cancelled() {
            return None;
        }
        if control.expired() {
            break;
        }
        match search_roots(board, &moves, depth, &control, workers) {
            Ok(results) => {
                let results = rank_results(results);
                ctx.nodes = control.nodes.load(Ordering::Relaxed);
                let ranked = make_candidates(&results, board.turn(), depth);
                if let Some(progress) = ctx.progress {
                    let top = &ranked[..ranked.len().min(req.multipv.max(1) as usize)];
                    progress(depth, top, ctx.nodes);
                }
                last_completed = Some(results);
                completed_depth = depth;
            }
            Err(Abort::Cancel) => return None,
            Err(Abort::Deadline) => break,
        }
    }

    let results = match last_completed {
        Some(results) => results,
        None => {
            if control.cancelled() {
                return None;
            }
            rank_results(static_roots(board, &moves))
        }
    };
    if control.cancelled() {
        return None;
    }
    ctx.nodes = control.nodes.load(Ordering::Relaxed);
    Some(make_output(board, results, completed_depth, ctx.nodes))
}

fn static_roots(board: &Board, moves: &[Move]) -> Vec<RootResult> {
    moves.iter().map(|m| static_root(board, m)).collect()
}

fn static_root(board: &Board, m: &Move) -> RootResult {
    let mut child = board.clone();
    assert!(child.play_trusted(m), "a legal root move must be playable");
    let score = if child.is_checkmate() {
        MATE - 1
    } else if child.is_draw() || child.legal_moves().is_empty() {
        0
    } else {
        -evaluate_side(&child)
    };
    RootResult {
        move_uci: m.uci.clone(),
        score,
        pv: vec![m.uci.clone()],
    }
}

fn search_roots(
    board: &Board,
    moves: &[Move],
    depth: u32,
    control: &SearchControl<'_>,
    workers: usize,
) -> Result<Vec<RootResult>, Abort> {
    if workers <= 1 || moves.len() <= 1 {
        return search_roots_sequential(board, moves, depth, control);
    }

    let mut results: Vec<Option<RootResult>> =
        std::iter::repeat_with(|| None).take(moves.len()).collect();
    let mut first_error = None;
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for worker in 0..workers {
            handles.push(scope.spawn(move || {
                let mut local = Vec::new();
                let mut index = worker;
                while index < moves.len() {
                    let result = search_root(board, &moves[index], depth, control)?;
                    local.push((index, result));
                    index += workers;
                }
                Ok(local)
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok(Ok(local)) => {
                    for (index, result) in local {
                        results[index] = Some(result);
                    }
                }
                Ok(Err(error)) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Err(_) => {
                    // A worker panic is not allowed to escape the engine.
                    // Treat it like an aborted iteration and use the last
                    // complete ranking instead.
                    if first_error.is_none() {
                        first_error = Some(Abort::Deadline);
                    }
                }
            }
        }
    });
    if let Some(error) = first_error {
        Err(error)
    } else {
        Ok(results
            .into_iter()
            .map(|result| result.expect("every root move must have a result"))
            .collect())
    }
}

fn search_roots_sequential(
    board: &Board,
    moves: &[Move],
    depth: u32,
    control: &SearchControl<'_>,
) -> Result<Vec<RootResult>, Abort> {
    let mut results = Vec::with_capacity(moves.len());
    for m in moves {
        results.push(search_root(board, m, depth, control)?);
    }
    Ok(results)
}

fn search_root(
    board: &Board,
    m: &Move,
    depth: u32,
    control: &SearchControl<'_>,
) -> Result<RootResult, Abort> {
    control.tick()?;
    let mut child = board.clone();
    assert!(child.play_trusted(m), "a legal root move must be playable");
    // Every root move gets a fresh full window. Thus no root score depends
    // on another root move, worker scheduling, or a shared transposition table.
    let (child_score, child_pv) = negamax(&child, depth - 1, 1, -INF, INF, control)?;
    let mut pv = Vec::with_capacity(child_pv.len() + 1);
    pv.push(m.uci.clone());
    pv.extend(child_pv);
    Ok(RootResult {
        move_uci: m.uci.clone(),
        score: -child_score,
        pv,
    })
}

fn negamax(
    board: &Board,
    depth: u32,
    ply: u32,
    mut alpha: i32,
    beta: i32,
    control: &SearchControl<'_>,
) -> Result<(i32, Vec<String>), Abort> {
    control.tick()?;
    if board.is_checkmate() {
        return Ok((-MATE + ply.min(10_000) as i32, Vec::new()));
    }
    if board.is_draw() {
        return Ok((0, Vec::new()));
    }
    if depth == 0 {
        return quiescence(board, ply, MAX_QDEPTH, alpha, beta, control);
    }

    let mut moves = board.legal_moves();
    if moves.is_empty() {
        return Ok((0, Vec::new()));
    }
    order_moves(board, &mut moves);
    let mut best = -INF;
    let mut best_pv = Vec::new();
    let mut best_uci: Option<String> = None;
    for m in moves {
        let mut child = board.clone();
        assert!(child.play_trusted(&m), "a legal move must be playable");
        let (score, pv) =
            negamax(&child, depth - 1, ply + 1, -beta, -alpha, control)?;
        let score = -score;
        let better = match &best_uci {
            None => true,
            Some(uci) => score > best || (score == best && m.uci < *uci),
        };
        if better {
            best = score;
            best_pv = pv;
            best_pv.insert(0, m.uci.clone());
            best_uci = Some(m.uci.clone());
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            break;
        }
    }
    Ok((best, best_pv))
}

fn quiescence(
    board: &Board,
    ply: u32,
    qdepth: u32,
    mut alpha: i32,
    beta: i32,
    control: &SearchControl<'_>,
) -> Result<(i32, Vec<String>), Abort> {
    control.tick()?;
    if board.is_checkmate() {
        return Ok((-MATE + ply.min(10_000) as i32, Vec::new()));
    }
    if board.is_draw() {
        return Ok((0, Vec::new()));
    }
    let mut moves = board.legal_moves();
    if moves.is_empty() {
        return Ok((0, Vec::new()));
    }
    if qdepth == 0 {
        return Ok((evaluate_side(board), Vec::new()));
    }

    let in_check = board.is_check();
    let stand = if in_check { -INF } else { evaluate_side(board) };
    if !in_check {
        if stand >= beta {
            return Ok((stand, Vec::new()));
        }
        if stand > alpha {
            alpha = stand;
        }
        // Captures and promotions are the tactical quiescence moves. Checks
        // are already handled by the main search and by check evasions.
        moves.retain(|m| m.captured.is_some() || m.promotion.is_some());
    }
    order_moves(board, &mut moves);

    let mut best = stand;
    let mut best_pv = Vec::new();
    let mut best_uci: Option<String> = None;
    for m in moves {
        let mut child = board.clone();
        assert!(child.play_trusted(&m), "a legal move must be playable");
        let (score, pv) =
            quiescence(&child, ply + 1, qdepth - 1, -beta, -alpha, control)?;
        let score = -score;
        let better = match &best_uci {
            None => score > best || in_check,
            Some(uci) => score > best || (score == best && m.uci < *uci),
        };
        if better {
            best = score;
            best_pv = pv;
            best_pv.insert(0, m.uci.clone());
            best_uci = Some(m.uci.clone());
        }
        if score > alpha {
            alpha = score;
        }
        if alpha >= beta {
            break;
        }
    }
    Ok((best, best_pv))
}

fn order_moves(board: &Board, moves: &mut [Move]) {
    moves.sort_by(|a, b| {
        let key_a = move_order_key(board, a);
        let key_b = move_order_key(board, b);
        key_b.cmp(&key_a).then_with(|| a.uci.cmp(&b.uci))
    });
}

fn move_order_key(board: &Board, m: &Move) -> i32 {
    let attacker = board
        .piece_at(m.from)
        .map(|(_, kind)| kind.material_value())
        .unwrap_or(0);
    let victim = m
        .captured
        .map(|kind| kind.material_value())
        .unwrap_or(0);
    let promotion = m
        .promotion
        .map(|kind| kind.material_value())
        .unwrap_or(0);
    // MVV-LVA first, then promotion value; UCI is the deterministic tie-break.
    victim * 16 - attacker + promotion
}

fn rank_results(mut results: Vec<RootResult>) -> Vec<RootResult> {
    results.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.move_uci.cmp(&b.move_uci)));
    results
}

fn make_candidates(results: &[RootResult], turn: Color, depth: u32) -> Vec<Candidate> {
    results
        .iter()
        .enumerate()
        .map(|(index, result)| Candidate {
            rank: index as u32 + 1,
            score: public_score(result.score, turn),
            depth,
            move_uci: result.move_uci.clone(),
            pv: result.pv.clone(),
        })
        .collect()
}

fn make_output(
    board: &Board,
    results: Vec<RootResult>,
    depth: u32,
    nodes: u64,
) -> SearchOutput {
    let ranked = make_candidates(&results, board.turn(), depth);
    SearchOutput {
        depth,
        nodes,
        ranked,
    }
}

fn public_score(internal: i32, turn: Color) -> Score {
    // Shared conversion: mate distances are in moves, not plies
    // (mate at ply 3 is Mate(2), not Mate(3)).
    to_white_score(internal, turn)
}

// Evaluation is White-perspective. The side-to-move wrapper negates it for
// Black and adds a small tempo bonus to the side to move.
fn evaluate_side(board: &Board) -> i32 {
    let white = evaluate_white(board);
    if board.turn() == Color::White {
        white + 10
    } else {
        -white + 10
    }
}

fn evaluate_white(board: &Board) -> i32 {
    let phase = game_phase(board);
    let mut white = 0;
    let mut black = 0;
    let mut white_bishops = 0;
    let mut black_bishops = 0;
    for (sq, color, kind) in board.pieces_iter() {
        let value = kind.material_value() + piece_square_value(kind, sq, color, phase);
        match color {
            Color::White => {
                white += value;
                if kind == PieceKind::Bishop {
                    white_bishops += 1;
                }
            }
            Color::Black => {
                black += value;
                if kind == PieceKind::Bishop {
                    black_bishops += 1;
                }
            }
        }
    }
    let mut score = white - black;
    if white_bishops >= 2 {
        score += 25;
    }
    if black_bishops >= 2 {
        score -= 25;
    }
    score += pawn_structure(board, Color::White) - pawn_structure(board, Color::Black);
    score += (mobility(board, Color::White) - mobility(board, Color::Black)) * 2;
    let white_king_penalty = king_safety(board, Color::White, phase);
    let black_king_penalty = king_safety(board, Color::Black, phase);
    score += black_king_penalty - white_king_penalty;
    score
}

fn game_phase(board: &Board) -> i32 {
    let mut non_pawn_material = 0;
    for (_, _, kind) in board.pieces_iter() {
        if kind != PieceKind::Pawn && kind != PieceKind::King {
            non_pawn_material += kind.material_value();
        }
    }
    // The initial non-pawn material is 5760; 24 is the middlegame phase.
    (non_pawn_material / 240).clamp(0, 24)
}

fn piece_square_value(kind: PieceKind, sq: Square, color: Color, phase: i32) -> i32 {
    let file = sq.file() as usize;
    let rank = if color == Color::White {
        sq.rank() as usize
    } else {
        7 - sq.rank() as usize
    };
    let index = rank * 8 + file;
    match kind {
        PieceKind::Pawn => PAWN_PST[index],
        PieceKind::Knight => KNIGHT_PST[index],
        PieceKind::Bishop => BISHOP_PST[index],
        PieceKind::Rook => ROOK_PST[index],
        PieceKind::Queen => QUEEN_PST[index],
        PieceKind::King => {
            let mg = KING_MG_PST[index];
            let eg = KING_EG_PST[index];
            eg + (mg - eg) * phase / 24
        }
    }
}

fn pawn_structure(board: &Board, color: Color) -> i32 {
    let mut files = [0u8; 8];
    let mut pawns = Vec::new();
    for (sq, piece_color, kind) in board.pieces_iter() {
        if piece_color == color && kind == PieceKind::Pawn {
            files[sq.file() as usize] += 1;
            pawns.push((sq.file(), sq.rank()));
        }
    }
    let mut score = 0;
    for &(file, rank) in &pawns {
        let f = file as i32;
        if files[file as usize] > 1 {
            score -= 10;
        }
        let left = f > 0 && files[(f - 1) as usize] > 0;
        let right = f < 7 && files[(f + 1) as usize] > 0;
        if !left && !right {
            score -= 12;
        }
        let mut passed = true;
        for (sq, piece_color, kind) in board.pieces_iter() {
            if piece_color == color || kind != PieceKind::Pawn {
                continue;
            }
            let enemy_file = sq.file() as i32;
            let enemy_rank = sq.rank() as i32;
            let same_or_adjacent = (enemy_file - f).abs() <= 1;
            let ahead = if color == Color::White {
                enemy_rank > rank as i32
            } else {
                enemy_rank < rank as i32
            };
            if same_or_adjacent && ahead {
                passed = false;
                break;
            }
        }
        if passed {
            let advance = if color == Color::White {
                rank as i32
            } else {
                7 - rank as i32
            };
            score += 15 + 4 * advance;
        }
    }
    score
}

fn king_safety(board: &Board, color: Color, phase: i32) -> i32 {
    let king = board.pieces_iter().into_iter().find(|(_, c, kind)| {
        *c == color && *kind == PieceKind::King
    });
    let Some((sq, _, _)) = king else {
        return 0;
    };
    let attacks = board.attacked_by(color.opposite());
    let mut penalty = 0;
    if attacks.contains(&sq) {
        penalty += 20;
    }
    for df in -1i32..=1 {
        for dr in -1i32..=1 {
            if df == 0 && dr == 0 {
                continue;
            }
            let file = sq.file() as i32 + df;
            let rank = sq.rank() as i32 + dr;
            if (0..8).contains(&file) && (0..8).contains(&rank) {
                let target = Square::from_coords(file as u8, rank as u8);
                if attacks.contains(&target) {
                    penalty += 4;
                }
            }
        }
    }
    let shield_rank = if color == Color::White {
        sq.rank() as i32 + 1
    } else {
        sq.rank() as i32 - 1
    };
    for df in -1i32..=1 {
        let file = sq.file() as i32 + df;
        if (0..8).contains(&file) && (0..8).contains(&shield_rank) {
            let shield = Square::from_coords(file as u8, shield_rank as u8);
            if board.piece_at(shield) != Some((color, PieceKind::Pawn)) {
                penalty += 6;
            }
        }
    }
    // King attacks matter most in the middlegame and fade in the endgame.
    if phase < 12 {
        penalty * phase / 12
    } else {
        penalty
    }
}

// Pseudo-legal mobility is deliberately computed through Board's public
// square/piece API, without using shakmaty or changing the turn.
fn mobility(board: &Board, color: Color) -> i32 {
    let mut total = 0;
    for (sq, piece_color, kind) in board.pieces_iter() {
        if piece_color != color {
            continue;
        }
        let f = sq.file() as i32;
        let r = sq.rank() as i32;
        let occupant = |file: i32, rank: i32| -> Option<(Color, PieceKind)> {
            if (0..8).contains(&file) && (0..8).contains(&rank) {
                board.piece_at(Square::from_coords(file as u8, rank as u8))
            } else {
                None
            }
        };
        let can_enter = |file: i32, rank: i32| -> bool {
            match occupant(file, rank) {
                Some((c, _)) => c != color,
                None => (0..8).contains(&file) && (0..8).contains(&rank),
            }
        };
        match kind {
            PieceKind::Knight => {
                const OFFSETS: [(i32, i32); 8] = [
                    (1, 2), (2, 1), (2, -1), (1, -2),
                    (-1, -2), (-2, -1), (-2, 1), (-1, 2),
                ];
                for (df, dr) in OFFSETS {
                    if can_enter(f + df, r + dr) {
                        total += 1;
                    }
                }
            }
            PieceKind::King => {
                for df in -1i32..=1 {
                    for dr in -1i32..=1 {
                        if (df != 0 || dr != 0) && can_enter(f + df, r + dr) {
                            total += 1;
                        }
                    }
                }
            }
            PieceKind::Pawn => {
                let direction = if color == Color::White { 1 } else { -1 };
                let one_rank = r + direction;
                if (0..8).contains(&one_rank) && occupant(f, one_rank).is_none() {
                    total += 1;
                    let start_rank = if color == Color::White { 1 } else { 6 };
                    let two_rank = r + 2 * direction;
                    if r == start_rank
                        && (0..8).contains(&two_rank)
                        && occupant(f, two_rank).is_none()
                    {
                        total += 1;
                    }
                }
                for df in [-1, 1] {
                    let file = f + df;
                    if (0..8).contains(&file) && (0..8).contains(&one_rank) {
                        total += 1;
                    }
                }
            }
            PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
                let mut directions = Vec::new();
                if kind != PieceKind::Bishop {
                    directions.extend([(1, 0), (-1, 0), (0, 1), (0, -1)]);
                }
                if kind != PieceKind::Rook {
                    directions.extend([(1, 1), (1, -1), (-1, 1), (-1, -1)]);
                }
                for (df, dr) in directions {
                    for distance in 1..8 {
                        let file = f + df * distance;
                        let rank = r + dr * distance;
                        if !(0..8).contains(&file) || !(0..8).contains(&rank) {
                            break;
                        }
                        match occupant(file, rank) {
                            Some((c, _)) => {
                                if c != color {
                                    total += 1;
                                }
                                break;
                            }
                            None => total += 1,
                        }
                    }
                }
            }
        }
    }
    total
}

const PAWN_PST: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    5, 10, 10, -20, -20, 10, 10, 5,
    5, -5, -10, 0, 0, -10, -5, 5,
    0, 0, 0, 20, 20, 0, 0, 0,
    5, 5, 10, 25, 25, 10, 5, 5,
    10, 10, 20, 30, 30, 20, 10, 10,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
];
const KNIGHT_PST: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50,
    -40, -20, 0, 0, 0, 0, -20, -40,
    -30, 0, 10, 15, 15, 10, 0, -30,
    -30, 5, 15, 20, 20, 15, 5, -30,
    -30, 0, 15, 20, 20, 15, 0, -30,
    -30, 5, 10, 15, 15, 10, 5, -30,
    -40, -20, 0, 5, 5, 0, -20, -40,
    -50, -40, -30, -30, -30, -30, -40, -50,
];
const BISHOP_PST: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -10, 0, 5, 10, 10, 5, 0, -10,
    -10, 5, 5, 10, 10, 5, 5, -10,
    -10, 0, 10, 10, 10, 10, 0, -10,
    -10, 10, 10, 10, 10, 10, 10, -10,
    -10, 5, 0, 0, 0, 0, 5, -10,
    -20, -10, -10, -10, -10, -10, -10, -20,
];
const ROOK_PST: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0,
    5, 10, 10, 10, 10, 10, 10, 5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    -5, 0, 0, 0, 0, 0, 0, -5,
    0, 0, 0, 5, 5, 0, 0, 0,
];
const QUEEN_PST: [i32; 64] = [
    -20, -10, -10, -5, -5, -10, -10, -20,
    -10, 0, 0, 0, 0, 0, 0, -10,
    -10, 0, 5, 5, 5, 5, 0, -10,
    -5, 0, 5, 5, 5, 5, 0, -5,
    0, 0, 5, 5, 5, 5, 0, -5,
    -10, 5, 5, 5, 5, 5, 0, -10,
    -10, 0, 5, 0, 0, 0, 0, -10,
    -20, -10, -10, -5, -5, -10, -10, -20,
];
const KING_MG_PST: [i32; 64] = [
    20, 30, 10, 0, 0, 10, 30, 20,
    20, 20, 0, 0, 0, 0, 20, 20,
    -10, -20, -20, -20, -20, -20, -20, -10,
    -20, -30, -30, -30, -30, -30, -30, -20,
    -30, -40, -40, -40, -40, -40, -40, -30,
    -30, -40, -40, -40, -40, -40, -40, -30,
    -30, -40, -40, -40, -40, -40, -40, -30,
    -30, -40, -40, -40, -40, -40, -40, -30,
];
const KING_EG_PST: [i32; 64] = [
    -50, -40, -30, -20, -20, -30, -40, -50,
    -40, -30, -20, -10, -10, -20, -30, -40,
    -30, -20, -10, 0, 0, -10, -20, -30,
    -30, -20, -10, 0, 0, -10, -20, -30,
    -30, -20, -10, 0, 0, -10, -20, -30,
    -30, -20, -10, 0, 0, -10, -20, -30,
    -40, -30, -20, -10, -10, -20, -30, -40,
    -50, -40, -30, -20, -20, -30, -40, -50,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::SearchPurpose;
    use std::time::Duration;

    fn search_position(fen: &str, max_depth: u32, time_ms: u64) -> SearchOutput {
        let board = Board::from_fen(fen).expect("valid conformance FEN");
        let req = SearchRequest {
            engine_id: info().id,
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Match,
            multipv: 1,
            max_depth,
            time_ms,
            seed: 7,
        };
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + Duration::from_millis(time_ms);
        let mut ctx = SearchContext {
            deadline,
            cancel: &cancel,
            nodes: 0,
            progress: None,
        };
        create()
            .search(&board, &req, &mut ctx)
            .expect("deadline expiry must return a complete ranking")
    }

    fn assert_legal_pvs(fen: &str, output: &SearchOutput) {
        let board = Board::from_fen(fen).unwrap();
        let legal: Vec<String> = board.legal_moves().iter().map(|m| m.uci.clone()).collect();
        assert_eq!(output.ranked.len(), legal.len(), "incomplete root ranking");
        let mut seen = Vec::new();
        for candidate in &output.ranked {
            assert!(legal.contains(&candidate.move_uci), "illegal root move");
            assert!(!seen.contains(&candidate.move_uci), "duplicate root move");
            seen.push(candidate.move_uci.clone());
            assert_eq!(candidate.pv.first(), Some(&candidate.move_uci));
            let mut replay = board.clone();
            for uci in &candidate.pv {
                replay.play_uci(uci).expect("PV must be legal");
            }
        }
    }

    fn assert_best(fen: &str, expected: &str) -> SearchOutput {
        let output = search_position(fen, 2, 1_000);
        assert_eq!(output.ranked[0].move_uci, expected);
        assert_legal_pvs(fen, &output);
        output
    }

    #[test]
    fn white_mate_in_one() {
        let output = assert_best("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1", "e1e8");
        assert!(matches!(output.ranked[0].score, Score::Mate(1)));
    }

    #[test]
    fn black_mate_in_one() {
        let output = assert_best("4r1k1/8/8/8/8/8/5PPP/6K1 b - - 0 1", "e8e1");
        assert!(matches!(output.ranked[0].score, Score::Mate(-1)));
    }

    #[test]
    fn free_queen_captures_for_both_colors() {
        assert_best("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", "d1d5");
        let output = assert_best("3rk3/8/8/8/3Q4/8/8/4K3 b - - 0 1", "d8d4");
        assert!(matches!(output.ranked[0].score, Score::Cp(score) if score < 0));
    }

    #[test]
    fn queen_promotion_is_preferred() {
        assert_best("8/P7/8/8/8/8/k6K/8 w - - 0 1", "a7a8q");
    }

    #[test]
    fn stalemate_has_empty_ranking() {
        let fen = "k7/8/1Q6/8/8/8/8/K7 b - - 0 1";
        let output = search_position(fen, 4, 1_000);
        assert!(output.ranked.is_empty());
        assert_eq!(output.depth, 0);
    }

    #[test]
    fn fifty_ms_start_position_completes_depth_one() {
        let output = search_position(&Board::startpos().to_fen(), 4, 50);
        assert!(output.depth >= 1, "depth 1 did not complete: {}", output.depth);
        assert_legal_pvs(&Board::startpos().to_fen(), &output);
    }

    #[test]
    fn one_ms_returns_complete_ranking_promptly() {
        let fen = Board::startpos().to_fen();
        let start = Instant::now();
        let output = search_position(&fen, 4, 1);
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_legal_pvs(&fen, &output);
    }
}
